//! GPIF shares note and beat IDs. Apply per-note annotations before deduplicating.
use crate::{pitch, stroke};
use cecilia_core::{BeamMode, GracePlacement, Score, StemDir, TrackKind};
use roxmltree::Document;
use std::{collections::HashMap, ops::Range};

type Node<'a> = roxmltree::Node<'a, 'a>;
type Table<'a> = HashMap<&'a str, Node<'a>>;
// GPIF names both hands with the same letters. GP5 uses zero-based finger indices.
const FINGERS: [&str; 5] = ["P", "I", "M", "A", "C"];
const LETTERS: [&str; 7] = ["C", "D", "E", "F", "G", "A", "B"];
const SIGNS: [&str; 5] = ["bb", "b", "", "#", "x"];

fn child<'a>(node: Node<'a>, tag: &str) -> Option<Node<'a>> {
    node.children().find(|n| n.has_tag_name(tag))
}
fn ids<'a>(node: Node<'a>, tag: &str) -> impl Iterator<Item = &'a str> + Clone {
    child(node, tag)
        .and_then(|n| n.text())
        .unwrap_or_default()
        .split_whitespace()
}
fn table<'a>(root: Node<'a>, tag: &str) -> Table<'a> {
    child(root, tag)
        .into_iter()
        .flat_map(|n| n.children())
        .filter_map(|n| Some((n.attribute("id")?, n)))
        .collect()
}

fn voices(root: Node<'_>) -> Vec<(usize, usize, usize, Node<'_>)> {
    let bars = table(root, "Bars");
    let voices = table(root, "Voices");
    let mut out = vec![];
    for (i, m) in child(root, "MasterBars")
        .into_iter()
        .flat_map(|m| m.children())
        .filter(|m| m.has_tag_name("MasterBar"))
        .enumerate()
    {
        for (t, id) in ids(m, "Bars").enumerate() {
            let Some(bar) = bars.get(id) else { continue };
            for (v, id) in ids(*bar, "Voices").enumerate() {
                if let Some(voice) = voices.get(id) {
                    out.push((i, t, v, *voice));
                }
            }
        }
    }
    out
}

fn alteration(node: Node, midi: u8, key: i8) -> Option<i8> {
    let prop = child(node, "Properties")?
        .children()
        .find(|n| n.attribute("name") == Some("ConcertPitch"))?;
    let p = child(prop, "Pitch")?;
    let sign = child(p, "Accidental")?.text().unwrap_or("").trim();
    let a = SIGNS.iter().position(|&s| s == sign)? as i8 - 2;
    let (step, actual, _) = pitch::spelling(midi, key, Some(a));
    // Frets remain authoritative if an external file has stale pitch properties.
    (actual == a
        && LETTERS[step] == child(p, "Step")?.text()?.trim()
        && a != pitch::auto(midi, key))
    .then_some(a)
}

// GP8 gives brushes and arpeggios separate XProperty pairs for span and start.
fn timing_ids(arpeggio: bool) -> (&'static str, &'static str) {
    if arpeggio {
        ("687931393", "687931394")
    } else {
        ("687935489", "687935490")
    }
}

const INVERT: &str = "1124204545";
const BEAM: &str = "1124204546";
const SECONDARY: &str = "1124204552";

fn property<'a>(xml: Node<'a>, id: &str, tag: &str) -> Option<&'a str> {
    let prop = child(xml, "XProperties")?
        .children()
        .find(|n| n.attribute("id") == Some(id))?;
    child(prop, tag)?.text().map(str::trim)
}

fn read_timing(beat: &mut cecilia_core::Beat, xml: Node) {
    let Some((g, mut t)) = stroke::current(beat) else {
        return;
    };
    let (length, start) = timing_ids(g.arpeggio);
    if let Some(v) = property(xml, length, "Int")
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|&v| v > 0)
    {
        t.ticks = v;
    }
    if let Some(v) = property(xml, start, "Float")
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|v| (0.0..=1.0).contains(v))
    {
        t.start = (v * 100.).round() as u8;
    }
    stroke::set(beat, Some((g, t)));
}

pub(super) fn read(doc: &Document, score: &mut Score) {
    let root = doc.root_element();
    let beats = table(root, "Beats");
    let notes = table(root, "Notes");
    for (i, t, v, node) in voices(root) {
        let Some(track) = score.tracks.get_mut(t) else {
            continue;
        };
        let Some(voice) = track.bars.get_mut(i).and_then(|b| b.voices.get_mut(v)) else {
            continue;
        };
        let key = score.master_bars[i].key_signature.accidentals;
        let main = ids(node, "Beats").filter_map(|id| beats.get(id));
        // GPIF stores the join to the next beat, Cecilia stores the join from the previous one.
        let mut incoming = BeamMode::Auto;
        for (beat, xml) in voice.beats.iter_mut().zip(main.clone()) {
            beat.beam = incoming;
            incoming = match property(*xml, BEAM, "Int") {
                Some("2") => BeamMode::Break,
                _ if property(*xml, SECONDARY, "Int") == Some("1") => BeamMode::BreakSecondary,
                Some("1") => BeamMode::Force,
                _ => BeamMode::Auto,
            };
            beat.invert_stem = property(*xml, INVERT, "Int") == Some("1");
            beat.stem = match child(*xml, "UserTransposedPitchStemOrientation")
                .and_then(|n| n.text())
                .map(str::trim)
            {
                Some("Upward") => StemDir::Up,
                Some("Downward") => StemDir::Down,
                _ => StemDir::Auto,
            };
            // The stored time may be stale after a tempo or repeat edit.
            beat.show_timer = child(*xml, "Timer").is_some();
            beat.effects.grace =
                child(*xml, "GraceNotes").map(|tag| match tag.text().map(str::trim) {
                    Some("OnBeat") => GracePlacement::On,
                    _ => GracePlacement::Before,
                });
            if beat.effects.vibrato {
                beat.effects.wide_vibrato = child(*xml, "Properties")
                    .and_then(|p| {
                        p.children()
                            .find(|n| n.attribute("name") == Some("VibratoWTremBar"))
                    })
                    .and_then(|p| child(p, "Strength"))
                    .and_then(|s| s.text())
                    .is_some_and(|v| v.trim() == "Wide");
            }
            for (n, id) in beat.notes.iter_mut().zip(ids(*xml, "Notes")) {
                let Some(&node) = notes.get(id) else { continue };
                if track.kind == TrackKind::Drums {
                    n.drum_row = child(node, "Properties")
                        .and_then(|p| p.children().find(|v| v.attribute("name") == Some("String")))
                        .and_then(|s| child(s, "String")?.text()?.trim().parse::<u8>().ok())
                        .and_then(|s| 5u8.checked_sub(s));
                }
                let finger = |tag| {
                    let value = child(node, tag)?.text()?.trim();
                    FINGERS
                        .iter()
                        .position(|f| f.eq_ignore_ascii_case(value))
                        .map(|i| i as u8)
                };
                n.effects.left_finger = finger("LeftFingering");
                n.effects.right_finger = finger("RightFingering");
                if n.effects.vibrato {
                    n.effects.wide_vibrato = child(node, "Vibrato")
                        .and_then(|v| v.text())
                        .is_some_and(|v| v.trim() == "Wide");
                }
            }
            read_timing(beat, *xml);
        }
        if track.kind != TrackKind::Fretted {
            continue;
        }
        let voice = &track.bars[i].voices[v];
        let mut changes = vec![];
        for (j, (beat, xml)) in voice.beats.iter().zip(main).enumerate() {
            let refs = ids(*xml, "Notes").collect::<Vec<_>>();
            if refs.len() != beat.notes.len() {
                continue;
            }
            for (k, (n, id)) in beat.notes.iter().zip(refs).enumerate() {
                if let Some(a) = notes
                    .get(id)
                    .and_then(|xml| alteration(*xml, track.pitch_of(n), key))
                {
                    changes.push((j, k, a));
                }
            }
        }
        for (j, k, a) in changes {
            track.bars[i].voices[v].beats[j].notes[k].alter = Some(a);
        }
    }
}

pub(super) fn needed(score: &Score) -> bool {
    if crate::grace::present(score)
        || stroke::markings(score).next().is_some()
        || score
            .tracks
            .iter()
            .flat_map(|t| &t.bars)
            .flat_map(|b| &b.voices)
            .flat_map(|v| &v.beats)
            .any(|b| {
                b.show_timer
                    || crate::beaming::Style::read(b) != Default::default()
                    || b.effects.vibrato
                    || b.notes.iter().any(|n| {
                        n.drum_row.is_some()
                            || n.effects.wide_vibrato
                            || n.effects.left_finger.is_some()
                            || n.effects.right_finger.is_some()
                    })
            })
    {
        return true;
    }
    // Cecilia spells MIDI class 10 as B-flat on paper but writes A-sharp.
    if score
        .master_bars
        .iter()
        .any(|m| m.key_signature.accidentals != 0)
    {
        return true;
    }
    score
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Fretted)
        .any(|t| {
            t.bars
                .iter()
                .flat_map(|b| &b.voices)
                .flat_map(|v| &v.beats)
                .flat_map(|b| &b.notes)
                .any(|n| n.alter.is_some() || t.pitch_of(n) % 12 == 10)
        })
}

pub(super) fn preserved(score: &Score, saved: &Score) -> bool {
    if !score
        .master_bars
        .iter()
        .map(|b| b.key_signature)
        .eq(saved.master_bars.iter().map(|b| b.key_signature))
    {
        return false;
    }
    if !needed(score) {
        return true;
    }
    for (i, track) in score
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| t.kind == TrackKind::Fretted)
    {
        let Some(other) = saved.tracks.get(i) else {
            return false;
        };
        for (bar, b) in track.bars.iter().enumerate() {
            let Some(after) = other.bars.get(bar) else {
                return false;
            };
            let key = score.master_bars[bar].key_signature.accidentals;
            // GP5 orders a chord by string, regardless of entry order.
            let chord = |t: &cecilia_core::Track, beat: &cecilia_core::Beat| {
                let mut pitches = beat
                    .notes
                    .iter()
                    .map(|n| {
                        let midi = t.pitch_of(n);
                        (
                            n.string,
                            n.fret,
                            midi,
                            pitch::spelling(midi, key, n.alter).1,
                            n.effects.left_finger,
                            n.effects.right_finger,
                        )
                    })
                    .collect::<Vec<_>>();
                pitches.sort_unstable();
                pitches
            };
            for (v, voice) in b.voices.iter().enumerate() {
                let before = voice
                    .beats
                    .iter()
                    .filter(|b| !b.notes.is_empty())
                    .map(|b| chord(track, b));
                let reopened = after
                    .voices
                    .get(v)
                    .into_iter()
                    .flat_map(|v| &v.beats)
                    .filter(|b| !b.notes.is_empty())
                    .map(|b| chord(other, b));
                if !before.eq(reopened) {
                    return false;
                }
            }
        }
    }
    true
}

type Patch = (Range<usize>, String);

// Rebuild both tables after resolving spelling so repeated beats can still share IDs.
fn intern(pool: &mut HashMap<String, usize>, body: String) -> usize {
    let next = pool.len();
    *pool.entry(body).or_insert(next)
}

fn replace_table(root: Node, tag: &str, pool: HashMap<String, usize>, patches: &mut Vec<Patch>) {
    let Some(container) = child(root, &format!("{tag}s")) else {
        return;
    };
    let mut items = pool.into_iter().collect::<Vec<_>>();
    items.sort_by_key(|p| p.1);
    let text: String = items
        .into_iter()
        .map(|(body, id)| format!("<{tag} id=\"{id}\">{body}</{tag}>\n"))
        .collect();
    patches.push((container.range(), format!("<{tag}s>\n{text}</{tag}s>")));
}

fn note_body(xml: &str, node: Node, (step, alt, oct): (usize, i8, i32), shift: bool) -> String {
    let props = child(node, "Properties").unwrap();
    let mut body =
        xml[node.first_element_child().unwrap().range().start..props.range().start].to_owned();
    body.push_str("<Properties>");
    for prop in props.children().filter(|n| n.is_element()) {
        if !matches!(
            prop.attribute("name"),
            Some("ConcertPitch" | "TransposedPitch")
        ) {
            body.push_str(&xml[prop.range()]);
        }
    }
    // GP8 numbers C0 as octave 1. A standard guitar is written one octave higher.
    for (name, octave) in [
        ("ConcertPitch", oct + 1),
        ("TransposedPitch", oct + 1 + i32::from(shift)),
    ] {
        body.push_str(&format!(r#"<Property name="{name}"><Pitch><Step>{}</Step><Accidental>{}</Accidental><Octave>{octave}</Octave></Pitch></Property>"#,LETTERS[step],SIGNS[(alt+2) as usize]));
    }
    body.push_str(
        &xml[props.range().end - "</Properties>".len()..node.range().end - "</Note>".len()],
    );
    body
}

fn write_properties(body: &mut String, beat: &cecilia_core::Beat, outgoing: BeamMode) {
    if beat.stem != StemDir::Auto {
        let dir = if beat.stem == StemDir::Up {
            "Upward"
        } else {
            "Downward"
        };
        body.push_str(&format!("<TransposedPitchStemOrientation>{dir}</TransposedPitchStemOrientation><UserTransposedPitchStemOrientation>{dir}</UserTransposedPitchStemOrientation>"));
    }
    let mut props = String::new();
    let mut int = |id: &str, n: u32| {
        props.push_str(&format!(
            r#"<XProperty id="{id}"><Int>{n}</Int></XProperty>"#
        ))
    };
    if beat.invert_stem {
        int(INVERT, 1);
    }
    match outgoing {
        BeamMode::Auto => {}
        BeamMode::Force => int(BEAM, 1),
        BeamMode::Break => int(BEAM, 2),
        BeamMode::BreakSecondary => int(SECONDARY, 1),
    }
    if let Some((g, t)) = stroke::current(beat) {
        let (length, start) = timing_ids(g.arpeggio);
        int(length, t.ticks);
        props.push_str(&format!(
            r#"<XProperty id="{start}"><Float>{:.2}</Float></XProperty>"#,
            f64::from(t.start) / 100.
        ));
    }
    if !props.is_empty() {
        body.push_str(&format!("<XProperties>{props}</XProperties>"));
    }
}

pub(super) fn write(xml: &str, doc: &super::Document) -> super::gpif::Result<String> {
    let score = &doc.score;
    let parsed = Document::parse(xml)?;
    let root = parsed.root_element();
    let beats = table(root, "Beats");
    let notes = table(root, "Notes");
    let mut new_notes = HashMap::new();
    let mut new_beats = HashMap::new();
    let mut patches = vec![];
    for (i, t, v, node) in voices(root) {
        let track = &score.tracks[t];
        let key = score.master_bars[i].key_signature.accidentals;
        let mut source = track.bars[i].voices[v]
            .beats
            .iter()
            .enumerate()
            .filter(|(_, b)| !b.empty)
            .peekable();
        let mut refs = vec![];
        for id in ids(node, "Beats") {
            let b = beats[id];
            let main = child(b, "GraceNotes").is_none();
            let entry = if main {
                Some(source.next().ok_or("Beat count mismatch")?)
            } else {
                None
            };
            let beat = entry.map(|(_, b)| b);
            let range = b.first_element_child().ok_or("Missing beat")?.range().start
                ..b.range().end - "</Beat>".len();
            let mut body = xml[range.clone()].to_owned();
            if let Some(list) = child(b, "Notes") {
                let mut names = vec![];
                for (k, id) in ids(b, "Notes").enumerate() {
                    let node = notes[id];
                    let mut note_xml = if let Some(beat) =
                        beat.filter(|_| track.kind == TrackKind::Fretted)
                    {
                        let n = beat.notes.get(k).ok_or("Note count mismatch")?;
                        let spelling = pitch::spelling(track.pitch_of(n), key, n.alter);
                        note_body(xml, node, spelling, track.staff_clef().octave_down())
                    } else {
                        xml[node
                            .first_element_child()
                            .ok_or("Missing note")?
                            .range()
                            .start..node.range().end - "</Note>".len()]
                            .to_owned()
                    };
                    if let Some(n) = beat.and_then(|b| b.notes.get(k)) {
                        if track.is_percussion()
                            && let Some(row) = n.drum_row
                        {
                            let s = 5u8.checked_sub(row).ok_or("Invalid drum row")?;
                            let props = format!(
                                r#"<Property name="String"><String>{s}</String></Property><Property name="Fret"><Fret>{}</Fret></Property></Properties>"#,
                                n.fret
                            );
                            note_xml = note_xml.replacen("</Properties>", &props, 1);
                        }
                        let fx = &n.effects;
                        for (tag, index) in [
                            ("LeftFingering", fx.left_finger),
                            ("RightFingering", fx.right_finger),
                        ] {
                            if let Some(index) = index {
                                let f = FINGERS
                                    .get(index as usize)
                                    .ok_or("Unknown fingering number")?;
                                note_xml.push_str(&format!("<{tag}>{f}</{tag}>"));
                            }
                        }
                        if fx.wide_vibrato {
                            note_xml = note_xml.replacen(
                                "<Vibrato>Slight</Vibrato>",
                                "<Vibrato>Wide</Vibrato>",
                                1,
                            );
                        }
                    }
                    names.push(intern(&mut new_notes, note_xml).to_string());
                }
                body.replace_range(
                    list.range().start - range.start..list.range().end - range.start,
                    &format!("<Notes>{}</Notes>", names.join(" ")),
                );
            }
            if beat.is_some_and(|q| q.effects.vibrato && !q.effects.wide_vibrato) {
                body = body.replacen(
                    r#"<Property name="VibratoWTremBar"><Strength>Wide</Strength>"#,
                    r#"<Property name="VibratoWTremBar"><Strength>Slight</Strength>"#,
                    1,
                );
            }
            if let Some(placement) = beat.and_then(|q| q.effects.grace) {
                let tag = match placement {
                    GracePlacement::On => "OnBeat",
                    GracePlacement::Before => "BeforeBeat",
                };
                body.insert_str(0, &format!("<GraceNotes>{tag}</GraceNotes>"));
            }
            if let Some((index, _)) = entry.filter(|(_, b)| b.show_timer) {
                // Include elapsed time before interning otherwise identical beats.
                let id = super::BeatRef {
                    track: t,
                    bar: i,
                    voice: v,
                    beat: index,
                };
                let ms = doc.timer_ms(id).map_or(-1, |ms| ms as i64);
                body.push_str(&format!("<Timer>{ms}</Timer>"));
            }
            if let Some(beat) = beat {
                write_properties(
                    &mut body,
                    beat,
                    source.peek().map_or(BeamMode::Auto, |(_, b)| b.beam),
                );
            }
            refs.push(intern(&mut new_beats, body).to_string());
        }
        patches.push((
            child(node, "Beats").ok_or("Voice missing beats")?.range(),
            format!("<Beats>{}</Beats>", refs.join(" ")),
        ));
    }
    replace_table(root, "Note", new_notes, &mut patches);
    replace_table(root, "Beat", new_beats, &mut patches);
    patches.sort_by_key(|p| p.0.start);
    let mut out = String::with_capacity(xml.len());
    let mut offset = 0;
    for (range, text) in patches {
        out.push_str(&xml[offset..range.start]);
        out.push_str(&text);
        offset = range.end;
    }
    out.push_str(&xml[offset..]);
    Ok(out)
}
