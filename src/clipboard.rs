//! Musical clipboard shared by score tabs. Iced keeps the system clipboard for text fields.
use crate::document::Columns;
use crate::{App, Change, Selection, voices::beat_range};
use cecilia_core::{Automation, Beat, MixPoint, Track, TrackKind, Voice};

// Bound repeated allocations before cloning bars or beats.
const PASTE_LIMIT: usize = 65_536;

pub enum Clip {
    Beats(Vec<Vec<Beat>>, TrackKind),
    Tracks(Columns, Vec<TrackKind>),
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub multi: bool,
    pub tempo: bool,
    pub mix: bool,
    pub sections: bool,
    pub times: u8,
    pub inline: bool,
    pub chords: bool,
    pub text: bool,
}

impl Options {
    pub const SPECIAL: Self = Self {
        multi: false,
        tempo: false,
        mix: false,
        sections: false,
        times: 1,
        inline: false,
        chords: false,
        text: false,
    };
    pub const NORMAL: Self = Self {
        chords: true,
        text: true,
        ..Self::SPECIAL
    };
}

enum Splice {
    InsertRest,
    Insert,
    Replace,
    Repeat,
}

type Result<T> = std::result::Result<T, &'static str>;

impl App {
    pub(crate) fn check_removal(&self, track: usize, beat: &Beat) -> Result<()> {
        if self.doc.manual_lyrics.contains(&track) && !beat.lyrics.is_empty() {
            return Err("Adjust aligned lyrics in the selection first");
        }
        if beat.id != 0
            && self
                .doc
                .score
                .audio
                .as_ref()
                .is_some_and(|a| a.beat_points.iter().any(|p| p.beat == beat.id))
        {
            return Err("Adjust audio sync points first");
        }
        Ok(())
    }
    fn clip_range(&self) -> Result<(Selection, Selection)> {
        let (first, last) = self.selected_span().ok_or("Select a beat to edit")?;
        if self.playing || !self.doc.editable(first) || !self.doc.editable(last) {
            return Err("Stop playback and select a beat");
        }
        if self.doc.score.tracks[first.beat.track].bars[first.beat.bar..=last.beat.bar]
            .iter()
            .any(|bar| bar.simile.is_some())
        {
            return Err("Expand repeats or edit in parts");
        }
        Ok((first, last))
    }

    pub fn copy_last_beat(&mut self) -> Result<()> {
        let (n, end) = self.clip_range()?;
        if n.beat != end.beat {
            return Err("Select one beat to copy the previous beat");
        }
        let mut copy = self
            .doc
            .previous_beat(n.beat)
            .filter(|b| !b.empty)
            .ok_or("No previous beat in this voice")?
            .clone();
        // Keep position-specific marks here, independent of the musical clipboard.
        let target = self.doc.beat(n);
        copy.id = target.id;
        copy.lyrics.clone_from(&target.lyrics);
        copy.text.clone_from(&target.text);
        copy.show_timer = target.show_timer;
        copy.beam = target.beam;
        self.splice_beats(vec![vec![copy]], Splice::Repeat)
    }

    pub fn copy_beats(&self) -> Result<Clip> {
        let (first, last) = self.clip_range()?;
        let b = first.beat;
        let track = &self.doc.score.tracks[b.track];
        let mut bars = Vec::new();
        for i in b.bar..=last.beat.bar {
            let beats = &track.bars[i].voices[b.voice].beats;
            let range = beat_range(first, last, i, beats.len());
            let mut part = Vec::new();
            for beat in beats[range].iter().filter(|q| !q.empty) {
                let mut copied = beat.clone();
                // Sync identities and lyric placement belong to the source track.
                copied.id = 0;
                copied.lyrics.clear();
                // The incoming beam belongs to an edge outside the copied range.
                if part.is_empty() {
                    copied.beam = Default::default();
                }
                part.push(copied);
            }
            bars.push(part);
        }
        if bars.iter().all(Vec::is_empty) {
            return Err("Nothing to copy here");
        }
        Ok(Clip::Beats(bars, track.kind))
    }

    pub fn paste_beats(&mut self, clip: &Clip, opt: Options) -> Result<()> {
        let (first, last) = self.clip_range()?;
        if !(1..=99).contains(&opt.times) {
            return Err("Enter 1–99 copies");
        }
        let bars = match clip {
            Clip::Tracks(columns, kinds) => {
                if !self
                    .doc
                    .score
                    .tracks
                    .iter()
                    .map(|t| t.kind)
                    .eq(kinds.iter().copied())
                {
                    return Err("Tracks must match in count and instrument order");
                }
                return self.paste_tracks(first, columns, opt);
            }
            Clip::Beats(bars, kind) => {
                if self.doc.score.tracks[first.beat.track].kind != *kind {
                    return Err("Cannot paste between drums and fretted instruments");
                }
                bars
            }
        };
        let track = &self.doc.score.tracks[first.beat.track];
        for beat in bars.iter().flatten() {
            check_beat(track, beat, opt)?;
        }
        let copies = usize::from(opt.times);
        let separated = bars.len() > 1 && !opt.inline;
        let insert = separated && self.range_anchor.is_none();
        let count = bars.len() * copies;
        if insert && count.saturating_mul(self.doc.score.tracks.len()) > PASTE_LIMIT
            || bars
                .iter()
                .map(Vec::len)
                .sum::<usize>()
                .saturating_mul(copies)
                > PASTE_LIMIT
        {
            return Err("Too much data. Paste fewer copies");
        }
        let mut parts = Vec::new();
        for bar in bars.iter().cycle().take(count) {
            let mut beats = bar.clone();
            for beat in &mut beats {
                filter_beat(beat, opt);
            }
            parts.push(beats);
        }
        if insert {
            let change = self.doc.paste_bars(first, first.beat.bar, parts)?;
            self.edit(Change::Bar(Box::new(change)));
            return Ok(());
        }
        if !separated {
            parts = vec![parts.into_iter().flatten().collect()];
        }
        if parts.len() > last.beat.bar - first.beat.bar + 1 {
            return Err("Select more bars or insert in this bar");
        }
        self.splice_beats(
            parts,
            if self.range_anchor.is_some() {
                Splice::Replace
            } else {
                Splice::Insert
            },
        )
    }

    pub fn insert_beat(&mut self) -> Result<()> {
        let (first, _) = self.selected_span().ok_or("Choose insertion point")?;
        let rest = Beat::rest(self.doc.beat(first).duration);
        self.splice_beats(vec![vec![rest]], Splice::InsertRest)
    }

    pub fn remove_beats(&mut self) -> Result<()> {
        self.splice_beats(vec![], Splice::Replace)
    }

    fn splice_beats(&mut self, parts: Vec<Vec<Beat>>, mode: Splice) -> Result<()> {
        let (first, last) = self.clip_range()?;
        // A new beat is entered at the left edge, without replacing the selection.
        let last = if matches!(mode, Splice::InsertRest) {
            first
        } else {
            last
        };
        let b = first.beat;
        let track = &self.doc.score.tracks[b.track];
        let mut changes: Vec<(usize, usize, Voice)> = vec![];
        let mut target = first;
        let original = &self.doc.score.design.beat_offsets;
        let mut offsets = original.clone();
        let mut parts = parts.into_iter();
        // Check every destination before recording a single undoable edit.
        for i in b.bar..=last.beat.bar {
            let old = &track.bars[i].voices[b.voice];
            let mut range = beat_range(first, last, i, old.beats.len());
            if matches!(mode, Splice::Insert | Splice::InsertRest) && !old.is_empty() {
                range.end = range.start;
            }
            let removed = &old.beats[range.clone()];
            for q in removed {
                self.check_removal(b.track, q)?;
            }
            let incoming = parts.next().unwrap_or_default();
            let start = range.start;
            let next = start + incoming.len();
            let mut voice = old.clone();
            voice.beats.splice(range.clone(), incoming);
            if voice.beats.is_empty() {
                voice.beats.push(Beat {
                    empty: true,
                    duration: self.doc.beat(first).duration,
                    ..Default::default()
                });
            }
            if i == b.bar || next > 0 {
                target.beat.bar = i;
                target.beat.beat = if matches!(mode, Splice::InsertRest) {
                    start
                } else {
                    caret(&voice, next)
                };
                if matches!(mode, Splice::Repeat)
                    && next == voice.beats.len()
                    && !crate::edit::can_append(&voice, &self.doc.score.master_bars[i])
                {
                    target.beat.beat -= 1;
                }
            }
            if !voice.is_empty() {
                let prev = if i == 0 {
                    None
                } else {
                    let prev_voice = changes
                        .last()
                        .filter(|(bar, _, _)| *bar == i - 1)
                        .map(|(_, _, v)| v)
                        .unwrap_or(&track.bars[i - 1].voices[b.voice]);
                    prev_voice.beats.last()
                };
                let (prefix, tail) = voice.beats.split_at_mut(start);
                let mut prev = prefix.last().or(prev);
                for beat in tail.iter_mut().take(next - start + 1) {
                    detach_ties(beat, prev);
                    prev = Some(beat);
                }
            }
            if &voice != old {
                // Manual spacing follows surviving beats. Repeat writes in place.
                if !matches!(mode, Splice::Repeat) {
                    offsets.retain_mut(|o| {
                        if (o.track, o.bar, o.voice) != (b.track, i, b.voice) || o.beat < start {
                            return true;
                        }
                        if o.beat < range.end {
                            return false;
                        }
                        o.beat = next + (o.beat - range.end);
                        true
                    });
                }
                changes.push((i, b.voice, voice));
            }
        }
        // A cut at the end of the bar can also detach the next downbeat.
        let end = last.beat.bar;
        if let Some((_, _, voice)) = changes.last().filter(|(i, _, _)| *i == end)
            && let Some(next) = track.bars.get(end + 1)
            && next.simile.is_none()
            && next.voices[b.voice]
                .beats
                .first()
                .is_some_and(|q| q.notes.iter().any(|n| n.tie))
        {
            let mut v = next.voices[b.voice].clone();
            detach_ties(&mut v.beats[0], voice.beats.last());
            if v != next.voices[b.voice] {
                changes.push((end + 1, b.voice, v));
            }
        }
        self.check_voice_changes(&changes)?;
        self.splice_voices(target, changes, (&offsets != original).then_some(offsets));
        Ok(())
    }
}

fn caret(voice: &Voice, next: usize) -> usize {
    if voice.is_empty() {
        0
    } else {
        next.min(voice.beats.len())
    }
}

// A copied continuation must not turn an unrelated note into its tie source.
fn detach_ties(beat: &mut Beat, prev: Option<&Beat>) {
    for n in &mut beat.notes {
        if crate::document::orphan(n, prev) {
            n.tie = false;
        }
    }
}

fn check_beat(track: &Track, beat: &Beat, opt: Options) -> Result<()> {
    if track.kind != TrackKind::Fretted {
        return Ok(());
    }
    let max = track.available_frets();
    if beat.notes.iter().any(|q| {
        q.string as usize >= track.strings.len()
            || q.fret > max
            || q.effects.trill.is_some_and(|t| t.fret > max)
    }) || opt.chords
        && beat
            .chord
            .as_ref()
            .is_some_and(|c| c.frets.len() > track.strings.len())
    {
        return Err("Not pasted. Too few strings or frets");
    }
    Ok(())
}

fn filter_beat(beat: &mut Beat, opt: Options) {
    if !opt.text {
        beat.text = None;
        beat.show_timer = false;
    }
    if !opt.chords {
        beat.chord = None;
    }
}

impl App {
    pub fn copy_tracks(&mut self, cut: bool) -> Result<Clip> {
        let (first, last) = self.clip_range()?;
        let range = first.beat.bar..last.beat.bar + 1;
        let score = &self.doc.score;
        if cut
            && score
                .audio
                .as_ref()
                .is_some_and(|a| a.points.iter().any(|p| range.contains(&p.bar)))
        {
            return Err("Adjust audio sync points first");
        }
        let kinds = score.tracks.iter().map(|t| t.kind).collect();
        let relative = |curve: &[MixPoint]| {
            curve
                .iter()
                .filter(|p| range.contains(&p.bar))
                .map(|p| MixPoint {
                    bar: p.bar - range.start,
                    ..*p
                })
                .collect()
        };
        let mut columns = Columns {
            mix: std::iter::once(&score.automation)
                .chain(score.tracks.iter().map(|t| &t.automation))
                .map(|m| Automation {
                    volume: relative(&m.volume),
                    pan: relative(&m.pan),
                })
                .collect(),
            styles: self
                .doc
                .tempo_styles
                .iter()
                .filter(|((b, _), _)| range.contains(b))
                .map(|(&(b, t), s)| ((b - range.start, t), s.clone()))
                .collect(),
            masters: score.master_bars[range.clone()].to_vec(),
            tracks: vec![],
        };
        // The initial tempo normally lives in the score header, outside the master bars.
        if range.start == 0 && !columns.masters[0].tempo_changes.iter().any(|p| p.tick == 0) {
            columns.masters[0].tempo_changes.insert(
                0,
                cecilia_core::TempoChange {
                    tick: 0,
                    bpm: score.tempo.into(),
                },
            );
        }
        for (i, t) in score.tracks.iter().enumerate() {
            let bars = t.bars.get(range.clone()).ok_or("Track lengths differ")?;
            let mut copied = bars.to_vec();
            for bar in &mut copied {
                // A simile may refer outside the copied range. Use its stored notes.
                bar.simile = None;
                for q in bar.voices.iter_mut().flat_map(|v| &mut v.beats) {
                    if cut {
                        self.check_removal(i, q)?;
                    }
                    q.id = 0;
                    q.lyrics.clear();
                }
            }
            columns.tracks.push(copied);
        }
        if cut {
            let mut change = self
                .doc
                .cut_bars(self.selected.unwrap(), range.start, range.len())?;
            change.anchor = self.range_anchor;
            self.edit(Change::Bar(Box::new(change)));
        }
        Ok(Clip::Tracks(columns, kinds))
    }

    fn paste_tracks(&mut self, first: Selection, columns: &Columns, opt: Options) -> Result<()> {
        let tracks = &self.doc.score.tracks;
        let copies = usize::from(opt.times);
        let count = columns.masters.len() * copies;
        let beats = columns
            .tracks
            .iter()
            .flatten()
            .flat_map(|bar| &bar.voices)
            .map(|v| v.beats.len())
            .sum::<usize>();
        if count.saturating_mul(tracks.len()) > PASTE_LIMIT
            || beats.saturating_mul(copies) > PASTE_LIMIT
        {
            return Err("Too much data. Paste fewer copies");
        }
        let mut pasted = Columns {
            mix: vec![],
            styles: Default::default(),
            masters: columns
                .masters
                .iter()
                .cycle()
                .take(count)
                .cloned()
                .collect(),
            tracks: vec![],
        };
        if opt.mix {
            let points: usize = columns
                .mix
                .iter()
                .map(|m| m.volume.len() + m.pan.len())
                .sum();
            if points.saturating_mul(copies) > PASTE_LIMIT {
                return Err("Too many automation points. Paste fewer copies");
            }
            let repeat = |curve: &[MixPoint]| {
                (0..copies)
                    .flat_map(|i| {
                        curve.iter().map(move |p| MixPoint {
                            bar: i * columns.masters.len() + p.bar,
                            ..*p
                        })
                    })
                    .collect()
            };
            pasted.mix = columns
                .mix
                .iter()
                .map(|m| Automation {
                    volume: repeat(&m.volume),
                    pan: repeat(&m.pan),
                })
                .collect();
        }
        if opt.tempo {
            for i in 0..copies {
                for (&(b, t), style) in &columns.styles {
                    pasted
                        .styles
                        .insert((i * columns.masters.len() + b, t), style.clone());
                }
            }
        }
        for m in &mut pasted.masters {
            if !opt.tempo {
                m.tempo_changes.clear();
            }
            if !opt.sections {
                m.marker = None;
            }
        }
        for (t, bars) in tracks.iter().zip(&columns.tracks) {
            let mut part = Vec::with_capacity(count);
            for bar in bars.iter().cycle().take(count) {
                let mut bar = bar.clone();
                for q in bar.voices.iter_mut().flat_map(|v| &mut v.beats) {
                    check_beat(t, q, opt)?;
                    filter_beat(q, opt);
                }
                part.push(bar);
            }
            pasted.tracks.push(part);
        }
        let mut change = self
            .doc
            .insert_columns(self.selected.unwrap(), first.beat.bar, pasted)?;
        change.anchor = self.range_anchor;
        self.edit(Change::Bar(Box::new(change)));
        Ok(())
    }
}
