//! Tempo, chord, bend, harmonic, mixer and lyric metadata required by Guitar Pro 8 but omitted by Cecilia 0.51.
use super::stylesheet::{self, Sheet};
use crate::lyrics::Verses;
use crate::tempo::{self, Points, Styles};
use cecilia_core::{LyricLine, Score, lyrics};
use cecilia_formats::{self as formats, Format, gpx};
use std::io::{Cursor, Read, Write};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

pub(super) type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub(super) fn child_text<'a>(node: roxmltree::Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.children()
        .find(|n| n.has_tag_name(name))?
        .text()
        .map(str::trim)
}

// The GPIF reader rounds the first tempo and drops the display unit and transition.
fn read_tempos(xml: &roxmltree::Document, score: &mut Score) -> Styles {
    let mut styles = Styles::new();
    let Some(master) = xml
        .root_element()
        .children()
        .find(|n| n.has_tag_name("MasterTrack"))
    else {
        return styles;
    };
    // The underlying reader scales every automation by the nominal meter. Re-read
    // variable bars using the same actual duration as the editor and GPIF writer.
    for i in 0..score.master_bars.len() {
        if score.variable_length(i) {
            score.master_bars[i].tempo_changes.clear();
        }
    }
    for n in master
        .descendants()
        .filter(|n| n.has_tag_name("Automation") && child_text(*n, "Type") == Some("Tempo"))
    {
        let bar = child_text(n, "Bar")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0usize);
        if bar >= score.master_bars.len() {
            continue;
        }
        let ticks = score.played_ticks(bar);
        let flexible = score.variable_length(bar);
        let master = &mut score.master_bars[bar];
        let pos = child_text(n, "Position")
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(0.);
        let tick = (pos.clamp(0., 1.) * f64::from(ticks)).round() as u32;
        let mut value = child_text(n, "Value").unwrap_or("").split_whitespace();
        let Some(v) = value
            .next()
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v > 0.)
        else {
            continue;
        };
        let unit = value
            .next()
            .and_then(|s| s.parse().ok())
            .filter(|u| (1..=5).contains(u))
            .unwrap_or(2);
        let style = tempo::Style {
            label: n
                .children()
                .find(|c| c.has_tag_name("Text"))
                .into_iter()
                .flat_map(|t| t.children())
                .filter_map(|t| t.text())
                .collect(),
            unit,
            linear: child_text(n, "Linear") == Some("true"),
            hidden: child_text(n, "Visible") == Some("false"),
        };
        styles.remove(&(bar, tick));
        if style != tempo::Style::default() {
            styles.insert((bar, tick), style);
        }
        if (bar, tick) == (0, 0) {
            master.tempo_changes.retain(|p| p.tick != 0);
            let bpm = v * tempo::factor(unit);
            if bpm.is_finite() && (bpm != f64::from(score.tempo) || styles.contains_key(&(0, 0))) {
                master
                    .tempo_changes
                    .insert(0, cecilia_core::TempoChange { tick: 0, bpm });
            }
        } else if flexible {
            let bpm = v * tempo::factor(unit);
            if bpm.is_finite() {
                master.tempo_changes.retain(|c| c.tick != tick);
                master
                    .tempo_changes
                    .push(cecilia_core::TempoChange { tick, bpm });
                master.tempo_changes.sort_by_key(|c| c.tick);
            }
        }
    }
    styles
}

fn write_tempos(out: &mut String, points: &Points, score: &Score) {
    for (&(bar, tick), p) in points {
        let pos = f64::from(tick) / f64::from(score.played_ticks(bar).max(1));
        let s = &p.style;
        out.push_str(&format!("<Automation><Type>Tempo</Type><Linear>{}</Linear><Bar>{bar}</Bar><Position>{pos}</Position><Visible>{}</Visible>",s.linear,!s.hidden));
        if !s.label.is_empty() {
            // GP8 ignores a tempo label unless Text contains CDATA.
            let label = s.label.replace("]]>", "]]]]><![CDATA[>");
            out.push_str(&format!("<Text><![CDATA[{label}]]></Text>"));
        }
        out.push_str(&format!(
            "<Value>{} {}</Value></Automation>",
            p.value(),
            s.unit
        ));
    }
}

// Read the original GP lines before Cecilia converts them to a different lyric syntax.
// Its Score.lyrics holds only one track and compresses gaps between verses.
pub(super) fn read(data: &[u8], path: &std::path::Path) -> Result<(Score, Verses, Styles, Sheet)> {
    let format = formats::detect(data, Some(path));
    let mut score = match format {
        Some(Format::Gp7) => formats::gpif::read_gp7(data)?,
        Some(Format::Gpx) => formats::gpif::read_gpx(data)?,
        Some(Format::GuitarPro3To5) => formats::gp::read(data)?,
        Some(Format::MusicXml) => formats::musicxml::read_musicxml(data)?,
        Some(Format::Mxl) => formats::musicxml::read_mxl(data)?,
        _ => formats::read_bytes(data, Some(path))?,
    };
    if matches!(format, Some(Format::GuitarPro3To5)) {
        crate::grace::expand_legacy(&mut score);
    }
    let mut sheet = Sheet::default();
    let mut verses = Verses::new();
    let mut styles = Styles::new();
    if matches!(format, Some(Format::Gp7 | Format::Gpx)) {
        let (xml, parts, binary) =
            read_files(data, format == Some(Format::Gpx), score.tracks.len())?;
        let text = String::from_utf8_lossy(&xml);
        let doc = roxmltree::Document::parse(&text)?;
        if (text.contains("<GraceNotes")
            || super::fretted_notes(&score).any(|n| {
                n.effects.bend.is_some()
                    || matches!(
                        n.effects.harmonic,
                        Some(cecilia_core::Harmonic::Artificial { semitones: 2 | 31 })
                    )
            }))
            && let Some(fixed) = normalize_notes(&text, &doc)
        {
            let mut corrected = formats::gpif::read_gpif(&fixed)?;
            corrected.audio = score.audio.take();
            score = corrected;
        }
        if score.lyrics.take().is_some() {
            verses = read_lines(&doc)?;
        }
        // Cecilia strips leading and trailing line breaks, including intentional ones.
        if let Some(info) = doc
            .root_element()
            .children()
            .find(|n| n.has_tag_name("Score"))
        {
            let m = &mut score.meta;
            for (tag, value) in [
                ("Title", &mut m.title),
                ("SubTitle", &mut m.subtitle),
                ("Artist", &mut m.artist),
                ("Album", &mut m.album),
                ("Words", &mut m.words),
                ("Music", &mut m.music),
                ("Copyright", &mut m.copyright),
                ("Tabber", &mut m.tab_author),
                ("Instructions", &mut m.instructions),
            ] {
                if let Some(raw) = info
                    .children()
                    .find(|n| n.has_tag_name(tag))
                    .and_then(|n| n.text())
                    && raw != value
                {
                    *value = raw.into();
                }
            }
            if let Some(both) = child_text(info, "WordsAndMusic") {
                for credit in [&mut m.words, &mut m.music] {
                    if credit.is_empty() {
                        *credit = both.into();
                    }
                }
            }
        }
        (sheet, score.fingerings, score.page) = Sheet::read(binary);
        crate::notation::read_parts(&parts, &mut score);
        super::page_layout::read(&doc, &mut score);
        read_mixer(&doc, &mut score);
        read_automation(&doc, &mut score)?;
        styles = read_tempos(&doc, &mut score);
        super::spelling::read(&doc, &mut score);
    } else if let Some(raw) = score.lyrics.take()
        && let Some(track) = raw.track
        && track < score.tracks.len()
        && !raw.lines.is_empty()
    {
        verses.insert(track, raw.lines);
    }
    for (i, track) in score.tracks.iter_mut().enumerate() {
        // GP8 pads every sung beat to five slots. Only internal gaps affect the verse index.
        for beat in track
            .bars
            .iter_mut()
            .flat_map(|bar| bar.voices.first_mut())
            .flat_map(|v| &mut v.beats)
        {
            while beat.lyrics.last().is_some_and(String::is_empty) {
                beat.lyrics.pop();
            }
        }
        let count = lyrics::verse_count(track);
        if count > 0 || verses.contains_key(&i) {
            let lines = verses.entry(i).or_default();
            lines.resize(lines.len().max(count).max(5), LyricLine::default());
            for (v, line) in lines.iter_mut().enumerate().take(count) {
                if line.text.is_empty()
                    && let Some(derived) = lyrics::verse_line(track, v)
                {
                    *line = derived;
                }
            }
            if !lyrics::has_lyrics(track) {
                crate::lyrics::distribute(track, lines);
            }
        }
    }
    Ok((score, verses, styles, sheet))
}

type Files = (Vec<u8>, Vec<u8>, Vec<u8>);
fn read_files(data: &[u8], gpx_file: bool, tracks: usize) -> Result<Files> {
    if gpx_file {
        let mut files = gpx::read_container(data)?;
        let mut take = |key: &str| {
            files
                .iter_mut()
                .find(|(name, _)| name == key)
                .map(|(_, data)| std::mem::take(data))
        };
        return Ok((
            take("score.gpif").ok_or("Missing score.gpif")?,
            take("PartConfiguration").unwrap_or_default(),
            take("BinaryStylesheet").unwrap_or_default(),
        ));
    }
    let mut zip = ZipArchive::new(Cursor::new(data))?;
    let mut parts = Vec::new();
    if let Ok(file) = zip.by_name("Content/PartConfiguration") {
        file.take(9 + tracks as u64).read_to_end(&mut parts)?;
    }
    let mut binary = Vec::new();
    if let Ok(file) = zip.by_name("Content/BinaryStylesheet") {
        file.take(stylesheet::LIMIT as u64 + 1)
            .read_to_end(&mut binary)?;
    }
    let file = zip.by_name("Content/score.gpif")?;
    let mut xml = Vec::new();
    const LIMIT: u64 = 256 << 20;
    file.take(LIMIT + 1).read_to_end(&mut xml)?;
    if xml.len() as u64 > LIMIT {
        return Err("Score too large".into());
    }
    Ok((xml, parts, binary))
}

// Only rewrite the numeric child of an artificial harmonic, never user text or Tap positions.
fn artificial_fret(node: roxmltree::Node) -> Option<f32> {
    if !node.has_tag_name("HFret") {
        return None;
    }
    let property = node.parent_element()?;
    if property.attribute("name") != Some("HarmonicFret") || node.children().any(|n| n.is_element())
    {
        return None;
    }
    let props = property.parent_element()?;
    if !props.has_tag_name("Properties")
        || !props.children().any(|p| {
            p.attribute("name") == Some("HarmonicType")
                && p.children()
                    .any(|t| t.has_tag_name("HType") && t.text() == Some("Artificial"))
        })
    {
        return None;
    }
    node.text()?.trim().parse().ok()
}

fn number(props: roxmltree::Node, name: &str) -> Option<f32> {
    props
        .children()
        .find(|p| p.attribute("name") == Some(name))?
        .children()
        .find(|v| v.has_tag_name("Float"))?
        .text()?
        .trim()
        .parse()
        .ok()
}

fn bend_delay(props: roxmltree::Node) -> Option<f32> {
    let start = number(props, "BendMiddleOffset1")?;
    (start > 0.
        && start == number(props, "BendMiddleOffset2")?
        && number(props, "BendMiddleValue")? == number(props, "BendOriginValue")?
        && start < number(props, "BendDestinationOffset")?)
    .then_some(start)
}

// GP8 gives a simple bend an interpolated midpoint and an explicit start time.
// Cecilia ignores that start time, so retain it as the end of a flat segment.
fn simple_bend(props: roxmltree::Node) -> Option<(f32, f32)> {
    let delay = number(props, "BendOriginOffset")?;
    let from = number(props, "BendOriginValue")?;
    let to = number(props, "BendDestinationValue")?;
    let mid = number(props, "BendMiddleValue")?;
    if number(props, "BendMiddleOffset1")? != number(props, "BendMiddleOffset2")?
        || mid != (from + to) / 2.
        || !(0.0..=100.).contains(&delay)
    {
        return None;
    }
    Some((delay, from))
}

fn normalize_notes(xml: &str, doc: &roxmltree::Document) -> Option<String> {
    let mut out = String::new();
    let mut cursor = 0;
    for node in doc.descendants().filter(|n| n.is_element()) {
        if node.range().start < cursor {
            continue;
        }
        if node.has_tag_name("GraceNotes")
            && node
                .parent_element()
                .is_some_and(|p| p.has_tag_name("Beat"))
        {
            // Cecilia folds graces into one slot per main note. Keep all beat IDs instead
            // and restore placements from the original XML alongside pitch spelling.
            out.push_str(&xml[cursor..node.range().start]);
            cursor = node.range().end;
        } else if node.has_tag_name("Property")
            && let Some(name @ ("BendMiddleValue" | "BendMiddleOffset1" | "BendMiddleOffset2")) =
                node.attribute("name")
            && let Some((delay, from)) = node.parent_element().and_then(simple_bend)
        {
            out.push_str(&xml[cursor..node.range().start]);
            if delay > 0. {
                let value = if name == "BendMiddleValue" {
                    from
                } else {
                    delay
                };
                out.push_str(&format!(
                    r#"<Property name="{name}"><Float>{value}</Float></Property>"#
                ));
            }
            cursor = node.range().end;
        } else if let Some(fret) = artificial_fret(node) {
            // Cecilia rounds 2.7 and 2.4 to 3 and 2. It accepts semitone values directly.
            let value = match fret {
                2.7 => 34,
                2.4 => 36,
                _ => continue,
            };
            out.push_str(&xml[cursor..node.range().start]);
            out.push_str(&format!("<HFret>{value}</HFret>"));
            cursor = node.range().end;
        }
    }
    if cursor == 0 {
        return None;
    }
    out.push_str(&xml[cursor..]);
    Some(out)
}

// GP8 uses separate DSP parameter numbers for the master bus and each channel strip.
fn parameters(master: bool) -> [&'static str; 2] {
    if master {
        ["DSPParam_00", "DSPParam_01"]
    } else {
        ["DSPParam_12", "DSPParam_11"]
    }
}

pub(crate) fn read_automation(doc: &roxmltree::Document, score: &mut Score) -> Result<()> {
    use cecilia_core::MixPoint;
    let root = doc.root_element();
    let master = root.children().find(|n| n.has_tag_name("MasterTrack"));
    let tracks = root
        .children()
        .find(|n| n.has_tag_name("Tracks"))
        .into_iter()
        .flat_map(|n| n.children())
        .filter(|n| n.has_tag_name("Track"));
    for (parent, mix) in master
        .into_iter()
        .zip(std::iter::once(&mut score.automation))
        .chain(tracks.zip(score.tracks.iter_mut().map(|t| &mut t.automation)))
    {
        let [vol, pan] = parameters(parent.has_tag_name("MasterTrack"));
        let Some(strip) = parent.descendants().find(|n| {
            if parent.has_tag_name("MasterTrack") {
                n.has_tag_name("Effect") && n.attribute("id") == Some("I01_VolumeAndPan")
            } else {
                n.has_tag_name("ChannelStrip")
            }
        }) else {
            continue;
        };
        for node in strip
            .children()
            .filter(|n| n.has_tag_name("Automations"))
            .flat_map(|group| group.children())
            .filter(|n| n.has_tag_name("Automation"))
        {
            let (curve, is_pan) = match child_text(node, "Type") {
                Some(k) if k == vol => (&mut mix.volume, false),
                Some(k) if k == pan => (&mut mix.pan, true),
                _ => continue,
            };
            let fraction = |name| {
                child_text(node, name)
                    .and_then(|s| s.parse::<f64>().ok())
                    .filter(|n| (0.0..=1.0).contains(n))
                    .ok_or("Invalid mixer automation")
            };
            let bar = child_text(node, "Bar")
                .and_then(|s| s.parse::<usize>().ok())
                .filter(|b| *b < score.master_bars.len())
                .ok_or("Automation outside bar")?;
            let position = (fraction("Position")? * f64::from(MixPoint::UNIT)).round() as u32;
            let raw = fraction("Value")?;
            let value = if is_pan {
                raw * 200. - 100.
            } else {
                raw * 100.
            };
            curve.push(MixPoint {
                bar,
                position,
                value: value.round() as i16,
                linear: child_text(node, "Linear") == Some("true"),
            });
        }
        for curve in [&mut mix.volume, &mut mix.pan] {
            curve.sort_by_key(|p| (p.bar, p.position));
            // GP8 writes one static downbeat even on channels with no automation.
            if curve.len() == 1 && curve[0].at() == 0. {
                curve.clear();
            }
        }
    }
    Ok(())
}

fn write_automation(out: &mut String, mix: &cecilia_core::Automation, master: bool) {
    let [vol, pan] = parameters(master);
    for (kind, curve) in [(vol, &mix.volume), (pan, &mix.pan)] {
        for p in curve {
            let pos = f64::from(p.position) / f64::from(cecilia_core::MixPoint::UNIT);
            let v = if kind == pan {
                (f64::from(p.value) + 100.) / 200.
            } else {
                f64::from(p.value) / 100.
            };
            out.push_str(&format!("<Automation><Type>{kind}</Type><Linear>{}</Linear><Bar>{}</Bar><Position>{pos}</Position><Visible>true</Visible><Value>{v}</Value></Automation>",p.linear,p.bar));
        }
    }
}

fn read_mixer(doc: &roxmltree::Document, score: &mut Score) {
    let nodes = doc
        .root_element()
        .children()
        .find(|n| n.has_tag_name("Tracks"))
        .into_iter()
        .flat_map(|n| n.children())
        .filter(|n| n.has_tag_name("Track"));
    for (node, t) in nodes.zip(&mut score.tracks) {
        let params = node
            .children()
            .find(|n| n.has_tag_name("RSE"))
            .and_then(|n| n.children().find(|n| n.has_tag_name("ChannelStrip")))
            .and_then(|n| child_text(n, "Parameters"));
        let Some(text) = params else { continue };
        let mut values = text.split_whitespace();
        let mut eq = cecilia_core::Equalizer::default();
        for k in &mut eq.knobs {
            if let Some(v) = values
                .next()
                .and_then(|s| s.parse::<f32>().ok())
                .filter(|v| (0.0..=1.0).contains(v))
            {
                *k = ((v - 0.5) * 2000.).round() as i16;
            }
        }
        // GP8 reports this slot directly as the track EQ checkbox, 1 means on.
        if let Some(enabled) = values
            .next()
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|v| matches!(*v, 0.0 | 1.0))
        {
            eq.enabled = enabled == 1.;
            t.equalizer = eq;
        }
        // E56 positions 11 and 12 are normalized pan and volume. Keep malformed
        // entries in place so a bad pan never shifts volume into the wrong slot.
        for (field, value) in [&mut t.midi.pan, &mut t.midi.volume]
            .into_iter()
            .zip(text.split_whitespace().skip(11))
        {
            if let Ok(n) = value.parse::<f32>()
                && (0.0..=1.0).contains(&n)
            {
                *field = (n * 127.).round() as u8;
            }
        }
    }
}

fn read_lines(doc: &roxmltree::Document) -> Result<Verses> {
    let mut verses = Verses::new();
    let tracks = doc
        .root_element()
        .children()
        .find(|n| n.has_tag_name("Tracks"))
        .ok_or("Missing track")?;
    for (index, track) in tracks
        .children()
        .filter(|n| n.has_tag_name("Track"))
        .enumerate()
    {
        let Some(node) = track.children().find(|n| n.has_tag_name("Lyrics")) else {
            continue;
        };
        let lines: Vec<_> = node
            .children()
            .filter(|n| n.has_tag_name("Line"))
            .map(|line| {
                let text = line
                    .children()
                    .find(|n| n.has_tag_name("Text"))
                    .into_iter()
                    .flat_map(|n| n.children())
                    .filter_map(|n| n.text())
                    .collect();
                let start_bar = line
                    .children()
                    .find(|n| n.has_tag_name("Offset"))
                    .and_then(|n| n.text())
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(0);
                LyricLine { text, start_bar }
            })
            .collect();
        if lines.iter().any(|l| !l.text.is_empty()) {
            verses.insert(index, lines);
        }
    }
    Ok(verses)
}

// Only process the archive just produced by our writer, never a user-supplied ZIP.
pub(super) fn annotate_archive(
    data: Vec<u8>,
    ext: &str,
    tempos: &Points,
    doc: &super::Document,
) -> Result<Vec<u8>> {
    let score = &doc.score;
    let sheet = doc.stylesheet.write(score.fingerings, &score.page)?;
    if ext == "gpx" {
        let mut files = gpx::read_container(&data)?;
        files
            .iter_mut()
            .find(|(name, _)| name == "BinaryStylesheet")
            .ok_or("Missing style sheet")?
            .1 = sheet;
        let (_, xml) = files
            .iter_mut()
            .find(|(name, _)| name == "score.gpif")
            .ok_or("Missing score.gpif")?;
        *xml = annotate(std::str::from_utf8(xml)?, tempos, doc)?.into_bytes();
        let (_, parts) = files
            .iter_mut()
            .find(|(name, _)| name == "PartConfiguration")
            .ok_or("Missing track layout")?;
        crate::notation::write_parts(parts, score)?;
        let entries = files
            .iter()
            .map(|(name, data)| (name.as_str(), data.as_slice()))
            .collect::<Vec<_>>();
        return Ok(gpx::write_container(&entries)?);
    }
    let mut archive = ZipArchive::new(Cursor::new(data))?;
    let mut out = ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        if file.name() == "Content/BinaryStylesheet" {
            out.start_file(
                file.name(),
                SimpleFileOptions::default().compression_method(file.compression()),
            )?;
            out.write_all(&sheet)?;
        } else if file.name() == "Content/PartConfiguration" {
            let mut parts = Vec::new();
            file.read_to_end(&mut parts)?;
            crate::notation::write_parts(&mut parts, score)?;
            out.start_file(
                file.name(),
                SimpleFileOptions::default().compression_method(file.compression()),
            )?;
            out.write_all(&parts)?;
        } else if file.name() == "Content/score.gpif" {
            let mut xml = String::new();
            file.read_to_string(&mut xml)?;
            out.start_file(
                file.name(),
                SimpleFileOptions::default().compression_method(file.compression()),
            )?;
            out.write_all(annotate(&xml, tempos, doc)?.as_bytes())?;
        } else {
            out.raw_copy_file(file)?;
        }
    }
    Ok(out.finish()?.into_inner())
}

// Cecilia emits one snare with plain noteheads per used MIDI key. Keep its
// articulation indices, but give GP the kit symbol and the same staff as the editor.
fn drum_element(node: roxmltree::Node, out: &mut String) -> Result<()> {
    let key: u8 = node
        .descendants()
        .find_map(|n| child_text(n, "OutputMidiNumber"))
        .ok_or("Missing drum ID")?
        .parse()?;
    let kind = match key {
        35 | 36 => "kickDrum",
        37 | 38 | 40 => "snare",
        41 | 43 | 45 | 47 | 48 | 50 => "tom",
        42 | 44 | 46 => "hiHat",
        49 | 57 => "crash",
        51 | 53 | 59 => "ride",
        52 => "china",
        55 => "splash",
        _ => child_text(node, "Type").unwrap_or("snare"),
    };
    let heads = if cecilia_core::drums::is_cymbal(key) {
        "noteheadXBlack noteheadXHalf noteheadXWhole"
    } else {
        "noteheadBlack noteheadHalf noteheadWhole"
    };
    let staff = 8 - cecilia_core::drums::position(key);
    let name = crate::drums::name(key);
    let xml = node.document().input_text();
    let mut at = node.range().start;
    for field in node.descendants() {
        let value = match field.tag_name().name() {
            "Type" => kind,
            "Noteheads" => heads,
            "StaffLine" => &staff.to_string(),
            "Name" => name,
            _ => continue,
        };
        let tag = field.tag_name().name();
        out.push_str(&xml[at..field.range().start]);
        out.push_str(&format!("<{tag}>{value}</{tag}>"));
        at = field.range().end;
    }
    out.push_str(&xml[at..node.range().end]);
    Ok(())
}

fn annotate(xml: &str, tempos: &Points, document: &super::Document) -> Result<String> {
    let score = &document.score;
    let verses = &document.verses;
    let doc = roxmltree::Document::parse(xml)?;
    let mut out = String::with_capacity(xml.len());
    let mut cursor = 0;
    let mut track_index = 0;
    let mut wrote_tempo = false;
    let counts = super::page_layout::counts(score);
    let mut bar = 0;
    // Use XML node boundaries so literal tags inside song titles and lyrics are untouched.
    for node in doc.descendants().filter(|n| n.is_element()) {
        if !score.design.is_empty()
            && (node.has_tag_name("ScoreSystemsLayout") || node.has_tag_name("SystemsLayout"))
        {
            out.push_str(&xml[cursor..node.range().start]);
            out.push_str(&super::page_layout::systems(
                score,
                node.tag_name().name(),
                &counts,
            )?);
            cursor = node.range().end;
        } else if node.has_tag_name("Bars")
            && node
                .parent_element()
                .is_some_and(|p| p.has_tag_name("MasterBar"))
        {
            if let Some(width) = super::page_layout::width(score, bar) {
                out.push_str(&xml[cursor..node.range().end]);
                out.push_str(&width);
                cursor = node.range().end;
            }
            bar += 1;
        } else if node.has_tag_name("WordsAndMusic")
            && node
                .parent_element()
                .is_some_and(|p| p.has_tag_name("Score"))
            && crate::song::shared_credit(&score.meta)
        {
            out.push_str(&xml[cursor..node.range().start]);
            let credit = score.meta.music.replace("]]>", "]]]]><![CDATA[>");
            out.push_str(&format!(
                "<WordsAndMusic><![CDATA[{credit}]]></WordsAndMusic>"
            ));
            cursor = node.range().end;
        } else if node.has_tag_name("Automations")
            && node
                .parent_element()
                .is_some_and(|p| p.has_tag_name("MasterTrack"))
            && !score.automation.is_empty()
        {
            out.push_str(&xml[cursor..node.range().start]);
            let volume = score
                .automation
                .volume
                .first()
                .map_or(1., |p| f64::from(p.value) / 100.);
            let pan = score
                .automation
                .pan
                .first()
                .map_or(0.5, |p| (f64::from(p.value) + 100.) / 200.);
            // GP8 reads master automation only in slot four. Keep the three effects bypassed.
            out.push_str(r#"<RSE><Master>
<Effect id="M06_DynamicAnalogDynamic"><ByPass/><Parameters>0 0 0.8 0 0.4 0.6 0.5 0.5</Parameters></Effect>
<Effect id="M03_StudioReverbRoomStudioA"><ByPass/><Parameters>0 0 0 0 0</Parameters></Effect>
<Effect id="M08_GraphicEQ10Band"><ByPass/><Parameters>0 0 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5</Parameters></Effect>"#);
            out.push_str(&format!(r#"<Effect id="I01_VolumeAndPan"><Parameters>{volume} {pan}</Parameters><Automations>"#));
            write_automation(&mut out, &score.automation, true);
            out.push_str("</Automations></Effect></Master></RSE>");
            cursor = node.range().start;
        } else if node.has_tag_name("Automation")
            && child_text(node, "Type") == Some("Tempo")
            && node.ancestors().any(|n| n.has_tag_name("MasterTrack"))
        {
            out.push_str(&xml[cursor..node.range().start]);
            if !wrote_tempo {
                write_tempos(&mut out, tempos, score);
                wrote_tempo = true;
            }
            cursor = node.range().end;
        } else if node.has_tag_name("InstrumentSet")
            && let Some(kind) = score
                .tracks
                .get(track_index)
                .and_then(super::Instrument::identify)
        {
            use super::Instrument::*;
            let id = match kind {
                Steel => 1,
                Nylon => 23,
                Electric => 4,
                Bass => 5,
                Drums => 18,
            };
            out.push_str(&xml[cursor..node.range().start]);
            out.push_str(&format!("<IconId>{id}</IconId>"));
            cursor = node.range().start;
        } else if node.has_tag_name("Element")
            && node.ancestors().any(|p| {
                p.has_tag_name("InstrumentSet") && child_text(p, "Type") == Some("drumKit")
            })
        {
            out.push_str(&xml[cursor..node.range().start]);
            drum_element(node, &mut out)?;
            cursor = node.range().end;
        } else if node.has_tag_name("Path")
            && node
                .parent_element()
                .is_some_and(|p| p.has_tag_name("Sound"))
            && score
                .tracks
                .get(track_index)
                .is_some_and(|t| t.is_percussion())
        {
            out.push_str(&xml[cursor..node.range().start]);
            out.push_str("<Path>Drums/Drums/Drumkit</Path>");
            cursor = node.range().end;
        } else if node.has_tag_name("PlaybackState")
            && node
                .parent_element()
                .is_some_and(|p| p.has_tag_name("Track"))
        {
            let t = score
                .tracks
                .get(track_index)
                .ok_or("Mixer track count mismatch")?;
            let pan = if t.midi.pan == 64 {
                0.5
            } else {
                f32::from(t.midi.pan) / 127.
            };
            let volume = f32::from(t.midi.volume) / 127.;
            let knobs = t
                .equalizer
                .knobs
                .map(|k| ((f32::from(k) + 1000.) / 2000.).to_string())
                .join(" ");
            let enabled = u8::from(t.equalizer.enabled);
            out.push_str(&xml[cursor..node.range().start]);
            out.push_str(&format!(r#"<RSE><ChannelStrip version="E56"><Parameters>{knobs} {enabled} 0.5 {pan} {volume} 0.5 0.5 0.5</Parameters>"#));
            if !t.automation.is_empty() {
                out.push_str("<Automations>");
                write_automation(&mut out, &t.automation, false);
                out.push_str("</Automations>");
            }
            out.push_str("</ChannelStrip></RSE>");
            cursor = node.range().start;
        } else if node.has_tag_name("Lyrics")
            && node
                .parent_element()
                .is_some_and(|p| p.has_tag_name("Track"))
        {
            if let Some(lines) = verses.get(&track_index) {
                out.push_str(&xml[cursor..node.range().start]);
                out.push_str("<Lyrics dispatched=\"true\">");
                for line in lines {
                    let text = line.text.replace("]]>", "]]]]><![CDATA[>");
                    out.push_str(&format!(
                        "<Line><Text><![CDATA[{text}]]></Text><Offset>{}</Offset></Line>",
                        line.start_bar
                    ));
                }
                out.push_str("</Lyrics>");
                cursor = node.range().end;
            }
            track_index += 1;
        } else if node.has_tag_name("Property")
            && node.attribute("name") == Some("Bended")
            && let Some(delay) = node.parent_element().and_then(bend_delay)
        {
            out.push_str(&xml[cursor..node.range().end]);
            out.push_str(&format!(
                r#"<Property name="BendOriginOffset"><Float>{delay}</Float></Property>"#
            ));
            cursor = node.range().end;
        } else if node.has_tag_name("Property") && node.attribute("name") == Some("HarmonicType") {
            out.push_str(&xml[cursor..node.range().start]);
            out.push_str(r#"<Property name="Harmonic"><Enable/></Property>"#);
            cursor = node.range().start;
        } else if let Some(fret) = artificial_fret(node) {
            // Cecilia encodes the fifth above two octaves as fret 3 and the two
            // higher intervals as semitone numbers. GP8 expects the precise node.
            let interval = if fret == 3. { 31. } else { fret };
            let Some((touch, _)) = crate::harmonics::NODES
                .iter()
                .find(|(touch, s)| touch.fract() != 0. && f32::from(*s) == interval)
            else {
                continue;
            };
            out.push_str(&xml[cursor..node.range().start]);
            out.push_str(&format!("<HFret>{touch}</HFret>"));
            cursor = node.range().end;
        }
    }
    out.push_str(&xml[cursor..]);
    if super::spelling::needed(score) {
        return super::spelling::write(&out, document);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automation_gp8_reads_the_fourth_master_effect() {
        let mut d = crate::Document::exercise();
        d.score.automation.volume = [(0, 90), (2, 15)]
            .map(|(bar, value)| cecilia_core::MixPoint {
                bar,
                position: 0,
                value,
                linear: false,
            })
            .to_vec();
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("master.gp");
        d.save_copy(&path).unwrap();
        let xml = String::from_utf8(
            read_files(&std::fs::read(path).unwrap(), false, 4)
                .unwrap()
                .0,
        )
        .unwrap();
        let doc = roxmltree::Document::parse(&xml).unwrap();
        let effects: Vec<_> = doc
            .descendants()
            .find(|n| n.has_tag_name("Master"))
            .unwrap()
            .children()
            .filter(|n| n.has_tag_name("Effect"))
            .collect();
        assert_eq!(effects.len(), 4);
        for slot in &effects[..3] {
            assert!(slot.children().any(|n| n.has_tag_name("ByPass")));
        }
        assert_eq!(effects[3].attribute("id"), Some("I01_VolumeAndPan"));
        assert_eq!(
            effects[3]
                .descendants()
                .filter(|n| n.has_tag_name("Automation"))
                .count(),
            2
        );
    }

    #[test]
    fn equalizer_e56_direct_enable_flag_handles_bad_numbers_without_shifting_pan() {
        let xml = r#"<GPIF><Tracks><Track><RSE><ChannelStrip version="E56"><Parameters>0.75 nan -2 0.25 0.5 0.5 0.5 0.5 0.875 1 0.5 0.25 0.75 0.5 0.5 0.5</Parameters></ChannelStrip></RSE></Track></Tracks></GPIF>"#;
        let mut d = crate::Document::exercise();
        read_mixer(&roxmltree::Document::parse(xml).unwrap(), &mut d.score);
        let t = &d.score.tracks[0];
        assert!(t.equalizer.enabled);
        assert_eq!(t.equalizer.knobs, [500, 0, 0, -500, 0, 0, 0, 0, 750]);
        assert_eq!((t.midi.pan, t.midi.volume), (32, 95));
    }

    #[test]
    fn equalizer_export_matches_gp8_track_buttons_and_icon_ids() {
        let mut d = crate::Document::exercise();
        d.score.tracks[1].equalizer.enabled = true;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("mix.gp");
        d.save_copy(&file).unwrap();
        let xml = String::from_utf8(
            read_files(&std::fs::read(file).unwrap(), false, 4)
                .unwrap()
                .0,
        )
        .unwrap();
        let doc = roxmltree::Document::parse(&xml).unwrap();
        let tracks: Vec<_> = doc
            .descendants()
            .filter(|n| n.has_tag_name("Track"))
            .collect();
        assert_eq!(tracks.len(), 4);
        for (i, t) in tracks.into_iter().enumerate() {
            let params = t
                .descendants()
                .find_map(|n| child_text(n, "Parameters"))
                .unwrap();
            assert_eq!(
                params.split_whitespace().nth(9),
                Some(if i == 1 { "1" } else { "0" })
            );
            assert_eq!(child_text(t, "IconId"), Some(["1", "4", "5", "4"][i]));
        }
    }

    #[test]
    fn drum_tab_gp8_uses_kit_icon_distinct_heads_and_standard_staff_positions() {
        use crate::{App, Document, Instrument, Msg, instruments::Action};
        let mut a = App::with_doc(Document::blank(Instrument::Drums.track()));
        for k in [36, 38, 42, 44, 51] {
            let _ = a.update(Msg::Instrument(Action::Drum(k)));
        }
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("kit.gp");
        a.doc.save_copy(&file).unwrap();
        let xml = String::from_utf8(
            read_files(&std::fs::read(file).unwrap(), false, 1)
                .unwrap()
                .0,
        )
        .unwrap();
        let doc = roxmltree::Document::parse(&xml).unwrap();
        let track = doc.descendants().find(|n| n.has_tag_name("Track")).unwrap();
        assert_eq!(child_text(track, "IconId"), Some("18"));
        for (k, kind, head, staff) in [
            ("36", "kickDrum", "noteheadBlack", "7"),
            ("38", "snare", "noteheadBlack", "3"),
            ("42", "hiHat", "noteheadXBlack", "-1"),
            ("44", "hiHat", "noteheadXBlack", "9"),
            ("51", "ride", "noteheadXBlack", "0"),
        ] {
            let art = track
                .descendants()
                .find(|n| child_text(*n, "OutputMidiNumber") == Some(k))
                .unwrap();
            let element = art.ancestors().find(|n| n.has_tag_name("Element")).unwrap();
            assert_eq!(child_text(element, "Type"), Some(kind));
            assert_eq!(child_text(art, "StaffLine"), Some(staff));
            assert_eq!(
                child_text(art, "Noteheads")
                    .unwrap()
                    .split_whitespace()
                    .next(),
                Some(head)
            );
        }
    }

    #[test]
    fn bend_delay_is_an_explicit_gpif_offset_and_survives_gp8_midpoints() {
        let mut s = crate::Studio::new();
        for m in [
            crate::Msg::Bend,
            crate::Msg::BendEdit(crate::bend::Action::Drag(0, 6, 0)),
            crate::Msg::Create,
        ] {
            let _ = s.update(m);
        }
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("offset.gp");
        s.current().doc.save_copy(&file).unwrap();
        let xml = String::from_utf8(
            read_files(&std::fs::read(file).unwrap(), false, 0)
                .unwrap()
                .0,
        )
        .unwrap();
        let doc = roxmltree::Document::parse(&xml).unwrap();
        let find = |name: &str| {
            doc.descendants()
                .find(|p| p.attribute("name") == Some(name))
                .unwrap()
                .first_element_child()
                .unwrap()
        };
        assert_eq!(find("BendOriginOffset").text(), Some("10"));
        let mut input = xml.clone();
        let mut changes = [
            (find("BendMiddleValue").range(), "50"),
            (find("BendMiddleOffset1").range(), "12"),
            (find("BendMiddleOffset2").range(), "12"),
        ];
        changes.sort_by_key(|(r, _)| r.start);
        for (range, v) in changes.into_iter().rev() {
            input.replace_range(range, &format!("<Float>{v}</Float>"));
        }
        let gp = gpx::write_container(&[("score.gpif", input.as_bytes())]).unwrap();
        let (score, _, _, _) = read(&gp, std::path::Path::new("offset.gpx")).unwrap();
        let bend = |score: &Score| {
            super::super::fretted_notes(score)
                .next()
                .unwrap()
                .effects
                .bend
                .clone()
        };
        assert_eq!(bend(&score), bend(&s.current().doc.score));
    }
}
