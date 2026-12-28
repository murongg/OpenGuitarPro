mod arranger;
use crate::{App, Change, Selection};
use cecilia_audio::Location;
use cecilia_core::{Beat, MAX_VOICES, Voice, design::BeatOffset, rest_beats};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Operation {
    Move,
    Copy,
    Swap,
}

pub(crate) struct Span {
    first: Selection,
    last: Selection,
    pub start: Location,
    pub end: Location,
}

impl Span {
    pub fn selected(app: &App) -> Option<Self> {
        let (first, last) = app.playback_span()?;
        let (start, end) = app.selection_ticks()?;
        Some(Self {
            first,
            last,
            start,
            end,
        })
    }

    pub fn contains(&self, track: usize, voice: usize, bar: usize, beat: usize, tick: u32) -> bool {
        let a = self.first.beat;
        let b = self.last.beat;
        // Grace notes can share an onset. Only other staves need time-based alignment.
        if a.track == track && a.voice == voice {
            ((a.bar, a.beat)..=(b.bar, b.beat)).contains(&(bar, beat))
        } else {
            ((self.start.bar, self.start.tick)..(self.end.bar, self.end.tick))
                .contains(&(bar, tick))
        }
    }
}

pub struct VoiceEdit {
    focus: Selection,
    anchor: Option<Selection>,
    target: Option<(Selection, Option<Selection>)>,
    changes: Vec<(usize, usize, Voice)>,
    offsets: Option<Vec<BeatOffset>>,
    tail: Range<usize>,
}

impl VoiceEdit {
    pub fn exchange(&mut self, app: &mut App) {
        let b = self.focus.beat;
        let tick = app.doc.location(b).map(|l| l.tick);
        let anchor_tick = self
            .anchor
            .and_then(|a| app.doc.location(a.beat))
            .map(|l| l.tick);
        // Overflow columns must exist during the swap in both directions.
        let shrink = !self.tail.is_empty() && app.doc.score.master_bars.len() == self.tail.end;
        if !self.tail.is_empty() && !shrink {
            let mut last = self.focus;
            last.beat.bar = self.tail.start - 1;
            last.beat.beat = 0;
            let extra = app.doc.blank_columns(last, self.tail.len());
            app.doc.score.master_bars.extend(extra.masters);
            for (part, bars) in app.doc.score.tracks.iter_mut().zip(extra.tracks) {
                part.bars.extend(bars);
            }
        }
        let track = &mut app.doc.score.tracks[b.track];
        for (bar, voice, replacement) in &mut self.changes {
            let current = &mut track.bars[*bar].voices[*voice];
            std::mem::swap(current, replacement);
        }
        if shrink {
            app.doc.score.master_bars.truncate(self.tail.start);
            for part in &mut app.doc.score.tracks {
                part.bars.truncate(self.tail.start);
            }
        }
        if let Some(offsets) = &mut self.offsets {
            std::mem::swap(&mut app.doc.score.design.beat_offsets, offsets);
        }
        app.doc.sync_after_edit(
            b.track,
            self.changes
                .iter()
                .map(|c| c.0)
                .filter(|&i| !shrink || i < self.tail.start),
            self.changes.iter().any(|(_, voice, _)| *voice == 0),
        );
        if app
            .doc
            .score
            .audio
            .as_ref()
            .is_some_and(|a| !a.beat_points.is_empty())
        {
            app.doc.score.refresh_beat_sync();
        }
        app.doc.switch(b.track);
        app.refresh();
        // Swapping rhythms can change beat indices, but the selection stays at the same time.
        let locate = |mut n: Selection, tick| {
            n.beat = app.doc.at_voice(
                Location {
                    bar: n.beat.bar,
                    tick,
                },
                b.voice,
            )?;
            Some(n)
        };
        // Clipboard edits move the caret past the insert. Preserve both ends for undo.
        let target = self.target.or_else(|| {
            Some((
                locate(self.focus, tick?)?,
                self.anchor.zip(anchor_tick).and_then(|(n, t)| locate(n, t)),
            ))
        });
        if let Some((n, anchor)) = target {
            self.target = Some((self.focus, self.anchor));
            self.focus = n;
            self.anchor = anchor;
            app.focus_note(n);
            app.range_anchor = anchor;
        } else {
            app.selected = None;
            app.range_anchor = None;
            app.page = 0;
            app.cache.get_mut().clear();
        }
    }
}

fn rests(ticks: u32) -> Result<Vec<Beat>, &'static str> {
    let beats = rest_beats(ticks);
    if beats.iter().map(Beat::ticks).sum::<u32>() != ticks {
        return Err("Cannot fill tuplet with standard rests");
    }
    Ok(beats)
}

fn plain_rest(beat: &Beat) -> bool {
    let mut rest = Beat::rest(beat.duration);
    rest.id = beat.id;
    *beat == rest
}

// Only split plain rests. A selection boundary must never shorten a sounding note.
fn boundary(voice: &mut Voice, tick: u32) -> Result<usize, &'static str> {
    let mut pos = 0;
    for (i, b) in voice.beats.iter().enumerate() {
        if pos == tick {
            return Ok(i);
        }
        let end = pos + b.ticks();
        if end > tick {
            if !plain_rest(b) {
                return Err("Selection overlaps target voice");
            }
            let mut left = rests(tick - pos)?;
            left[0].id = b.id;
            let at = i + left.len();
            left.extend(rests(end - tick)?);
            voice.beats.splice(i..=i, left);
            return Ok(at);
        }
        pos = end;
    }
    voice.beats.extend(rests(tick - pos)?);
    Ok(voice.beats.len())
}

fn merge<T: Default + PartialEq>(to: &mut T, from: T) -> Result<(), &'static str> {
    if from != T::default() {
        if *to != T::default() && *to != from {
            return Err("Conflicting marks or techniques. Score unchanged");
        }
        *to = from;
    }
    Ok(())
}

fn place(voice: &mut Voice, tick: u32, mut beat: Beat) -> Result<(), &'static str> {
    let mut start = boundary(voice, tick)?;
    // Graces and their principal note share a tick. Insert them in source order.
    while voice
        .beats
        .get(start)
        .is_some_and(|q| q.effects.grace.is_some())
    {
        start += 1;
    }
    if beat.effects.grace.is_some() {
        voice.beats.insert(start, beat);
        return Ok(());
    }
    let end = if start == voice.beats.len() {
        start
    } else {
        boundary(voice, tick + beat.ticks())?
    };
    let overlap = &mut voice.beats[start..end];
    if overlap.iter().all(plain_rest) {
        if overlap.iter().skip(1).any(|b| b.id != 0) {
            return Err("Target contains audio sync points");
        }
        beat.id = overlap.first().map_or(0, |b| b.id);
        voice.beats.splice(start..end, [beat]);
    } else {
        let [dest] = overlap else {
            return Err("Rhythms differ. Cannot merge");
        };
        if dest.ticks() != beat.ticks() {
            return Err("Different note durations");
        }
        merge(&mut dest.text, beat.text)?;
        dest.show_timer |= beat.show_timer;
        merge(&mut dest.chord, beat.chord)?;
        merge(&mut dest.effects, beat.effects)?;
        merge(&mut dest.dynamic, beat.dynamic)?;
        merge(&mut dest.beam, beat.beam)?;
        merge(&mut dest.stem, beat.stem)?;
        dest.invert_stem |= beat.invert_stem;
        merge(&mut dest.chant_division, beat.chant_division)?;
        for note in beat.notes {
            if let Some(existing) = dest.note_on_string(note.string) {
                if existing != &note {
                    return Err("Target string already occupied");
                }
            } else {
                dest.notes.push(note);
            }
        }
    }
    Ok(())
}

fn transfer(
    source: &mut Voice,
    dest: &mut Voice,
    range: Range<usize>,
    string: Option<u8>,
    op: Operation,
) -> Result<(), &'static str> {
    let mut tick = source.beats[..range.start]
        .iter()
        .map(Beat::ticks)
        .sum::<u32>();
    if dest.is_empty() {
        // Mirror the original durations, including tuplets, to reach the selected onset exactly.
        dest.beats = source.beats[..range.start]
            .iter()
            .filter(|b| !b.empty && b.effects.grace.is_none())
            .map(|b| Beat::rest(b.duration))
            .collect();
    }
    if op == Operation::Swap {
        let end_tick = tick
            + source.beats[range.clone()]
                .iter()
                .map(Beat::ticks)
                .sum::<u32>();
        let start = boundary(dest, tick)?;
        let end = boundary(dest, end_tick)?;
        let incoming = dest
            .beats
            .splice(start..end, source.beats[range.clone()].iter().cloned())
            .collect::<Vec<_>>();
        source.beats.splice(range, incoming);
        return Ok(());
    }
    let mut removed = vec![];
    for (i, beat) in source.beats[range.clone()].iter_mut().enumerate() {
        if beat.has_event() {
            let mut copied = beat.clone();
            if let Some(s) = string
                && !beat.notes.is_empty()
                && !beat.effects.dead_slapped
            {
                copied.notes.retain(|n| n.string == s);
            }
            if copied.notes.is_empty() && !beat.notes.is_empty() {
                return Err("Select notes first");
            }
            copied.id = 0;
            copied.lyrics.clear();
            if copied.notes.len() != beat.notes.len() {
                // A partial chord transfer must not double the body strike.
                copied.effects.golpe = None;
                copied.chord = None;
                copied.text = None;
                copied.show_timer = false;
            }
            place(dest, tick, copied)?;
            if op == Operation::Move {
                beat.notes.retain(|n| {
                    !beat.effects.dead_slapped && string.is_some_and(|s| s != n.string)
                });
                if beat.notes.is_empty() {
                    if beat.effects.grace.is_some() {
                        if beat.id != 0 || !beat.lyrics.is_empty() {
                            return Err("Cannot move grace notes with sync points or lyrics");
                        }
                        removed.push(range.start + i);
                        continue;
                    }
                    *beat = Beat {
                        id: beat.id,
                        lyrics: std::mem::take(&mut beat.lyrics),
                        ..Beat::rest(beat.duration)
                    };
                }
            }
        }
        tick += beat.ticks();
    }
    for i in removed.into_iter().rev() {
        source.beats.remove(i);
    }
    if source.beats.is_empty() {
        source.beats.push(Beat {
            empty: true,
            ..Beat::default()
        });
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
pub enum BodyHit {
    Golpe(cecilia_core::Golpe),
    DeadSlap,
}

impl BodyHit {
    pub fn state(self, app: &App) -> Option<bool> {
        let span = app.selected_span()?;
        if app.playing || app.drums() || !app.doc.editable(span.0) {
            return None;
        }
        if app.range_anchor.is_none() && app.doc.beat(span.0).empty {
            return Some(false);
        }
        let mut beats = app.beats_in(Some(span)).filter(|b| !b.empty);
        let marked = |b: &Beat| match self {
            Self::Golpe(hit) => b.effects.golpe == Some(hit),
            Self::DeadSlap => b.effects.dead_slapped,
        };
        Some(marked(beats.next()?) && beats.all(marked))
    }

    pub fn toggle(self, app: &mut App) {
        let Some(remove) = self.state(app) else {
            return;
        };
        let set = |b: &mut Beat| match self {
            Self::Golpe(hit) => b.effects.golpe = (!remove).then_some(hit),
            Self::DeadSlap => b.effects.dead_slapped = !remove,
        };
        let n = app.selected.unwrap();
        if app.range_anchor.is_none() && app.doc.beat(n).empty {
            let mut b = app.doc.beat(n).clone();
            b.empty = false;
            set(&mut b);
            app.edit(Change::Note(n, Box::new(b)));
        } else {
            app.edit_beats(|b| {
                if !b.empty {
                    set(b)
                }
            });
        }
    }
}

impl App {
    pub fn technique_target(&self) -> Option<&Beat> {
        let (first, _) = self.selected_span()?;
        if self.playing || !self.doc.editable(first) {
            return None;
        }
        let b = self.doc.beat(first);
        (self.range_anchor.is_some() || !b.notes.is_empty() || b.effects.stroke.is_some())
            .then_some(b)
    }

    pub fn pattern_span(&self, include_rests: bool) -> Option<(Selection, Selection)> {
        let (first, last) = self.selected_span()?;
        if self.playing || self.drums() || !self.doc.editable(first) {
            return None;
        }
        let last = if self.range_anchor.is_none() {
            self.bar_end(first.beat.bar)
        } else {
            last
        };
        let track = &self.doc.score.tracks[first.beat.track];
        let mut notes = false;
        for bar in first.beat.bar..=last.beat.bar {
            let part = &track.bars[bar];
            if part.simile.is_some() {
                return None;
            }
            let beats = &part.voices[first.beat.voice].beats;
            notes |= beats[beat_range(first, last, bar, beats.len())]
                .iter()
                .any(|b| !b.empty && (include_rests || !b.notes.is_empty()));
        }
        notes.then_some((first, last))
    }

    pub fn wah_state(&self, wah: cecilia_core::Wah) -> Option<bool> {
        let mut beats = self.sounding_beats();
        let matches = |b: &Beat| b.effects.wah.and_then(cecilia_core::Wah::visible) == Some(wah);
        Some(matches(beats.next()?) && beats.all(matches))
    }

    pub fn sounding_beats(&self) -> impl Iterator<Item = &Beat> {
        self.selected_beats().filter(|q| !q.notes.is_empty())
    }

    pub(crate) fn selected_beats(&self) -> impl Iterator<Item = &Beat> + Clone {
        let span = self.technique_target().and_then(|_| self.selected_span());
        self.beats_in(span)
    }

    fn beats_in(
        &self,
        span: Option<(Selection, Selection)>,
    ) -> impl Iterator<Item = &Beat> + Clone {
        span.into_iter().flat_map(move |(first, last)| {
            let b = first.beat;
            let track = &self.doc.score.tracks[b.track];
            (b.bar..=last.beat.bar).flat_map(move |i| {
                let beats = &track.bars[i].voices[b.voice].beats;
                beats[beat_range(first, last, i, beats.len())].iter()
            })
        })
    }

    pub fn edit_beats(&mut self, change: impl FnMut(&mut Beat)) {
        let Some((first, last)) = self.selected_span() else {
            return;
        };
        self.edit_through(first, last, change);
    }

    pub(crate) fn edit_through(
        &mut self,
        first: Selection,
        last: Selection,
        mut change: impl FnMut(&mut Beat),
    ) {
        let b = first.beat;
        let mut changes = vec![];
        for i in b.bar..=last.beat.bar {
            let bar = &self.doc.score.tracks[b.track].bars[i];
            if bar.simile.is_some() {
                self.status = "Expand repeats or edit in parts".into();
                return;
            }
            let old = &bar.voices[b.voice];
            let mut voice = old.clone();
            let range = beat_range(first, last, i, voice.beats.len());
            for beat in &mut voice.beats[range] {
                change(beat);
            }
            if &voice != old {
                changes.push((i, b.voice, voice));
            }
        }
        self.apply_beats(self.selected.unwrap(), changes);
    }

    pub fn extend_selection(&mut self, to: Selection) {
        let Some(from) = self.range_anchor.or(self.selected) else {
            return;
        };
        self.select_span(from, to);
    }

    pub fn select_span(&mut self, from: Selection, to: Selection) {
        if from.beat.track != to.beat.track
            || from.beat.voice != to.beat.voice
            || !self.doc.editable(from)
            || !self.doc.editable(to)
        {
            return;
        }
        self.focus_note(to);
        self.range_anchor = Some(from);
    }

    pub fn extend_step(&mut self, forward: bool) {
        let Some(mut n) = self.selected else { return };
        let b = &mut n.beat;
        let bars = &self.doc.score.tracks[b.track].bars;
        if forward {
            if b.beat + 1 < bars[b.bar].voices[b.voice].beats.len() {
                b.beat += 1
            } else if b.bar + 1 < bars.len() {
                b.bar += 1;
                b.beat = 0
            } else {
                return;
            }
        } else if b.beat > 0 {
            b.beat -= 1
        } else if b.bar > 0 {
            b.bar -= 1;
            b.beat = bars[b.bar].voices[b.voice].beats.len().saturating_sub(1)
        } else {
            return;
        }
        self.extend_selection(n);
    }

    pub(crate) fn bar_end(&self, bar: usize) -> Selection {
        let mut last = self.bar_start(bar);
        if let Some(voice) = self.doc.score.tracks[self.doc.track]
            .bars
            .get(bar)
            .and_then(|b| b.voices.get(self.doc.active_voice))
        {
            last.beat.beat = voice.beats.len().saturating_sub(1);
        }
        last
    }

    pub fn go_to_edge(&mut self, bar: usize, end: bool, extend: bool) {
        let mut n = if end {
            self.bar_end(bar)
        } else {
            self.bar_start(bar)
        };
        n.string = self.selected.map_or(0, |q| q.string);
        if extend {
            self.extend_selection(n);
        } else if self.doc.editable(n) {
            self.focus_note(n);
        }
    }

    pub fn select_bars(&mut self, from: usize, to: usize) {
        let anchor = if from < to {
            self.bar_start(from)
        } else {
            self.bar_end(from)
        };
        self.select_to_bar(anchor, to, from < to);
    }

    pub fn select_to_bar(&mut self, anchor: Selection, to: usize, forward: bool) {
        // A handle keeps the opposite beat exact, even when both edges are in one bar.
        let focus = if forward {
            self.bar_end(to)
        } else {
            self.bar_start(to)
        };
        if self.doc.editable(anchor)
            && self.doc.editable(focus)
            && anchor.beat.voice == focus.beat.voice
        {
            self.focus_note(focus);
            self.range_anchor = Some(anchor);
        } else {
            self.status = "Choose editable start and end bars".into();
        }
    }

    pub fn selected_span(&self) -> Option<(Selection, Selection)> {
        let n = self.selected?;
        let a = self.range_anchor.unwrap_or(n);
        Some(if (a.beat.bar, a.beat.beat) <= (n.beat.bar, n.beat.beat) {
            (a, n)
        } else {
            (n, a)
        })
    }

    pub fn voice_enabled(&self, op: Operation, target: usize) -> bool {
        let Some((first, last)) = self.selected_span() else {
            return false;
        };
        let b = first.beat;
        if target >= MAX_VOICES || target == b.voice || self.playing {
            return false;
        }
        let bars = &self.doc.score.tracks[b.track].bars;
        let mut source = false;
        let mut other = false;
        for (i, part) in bars.iter().enumerate().take(last.beat.bar + 1).skip(b.bar) {
            let beats = &part.voices[b.voice].beats;
            let range = beat_range(first, last, i, beats.len());
            source |= beats[range.clone()].iter().any(|beat| {
                beat.has_event()
                    && (self.range_anchor.is_some()
                        || beat.notes.is_empty()
                        || beat.effects.dead_slapped
                        || op == Operation::Swap
                        || beat.note_on_string(first.string).is_some())
            });
            if op == Operation::Swap {
                let start = beats[..range.start].iter().map(Beat::ticks).sum::<u32>();
                let end = if self.range_anchor.is_some() && range == (0..beats.len()) {
                    u32::MAX
                } else {
                    start + beats[range].iter().map(Beat::ticks).sum::<u32>()
                };
                let mut pos = 0;
                other |= part.voices[target].beats.iter().any(|beat| {
                    let at = pos;
                    pos += beat.ticks();
                    at < end && pos > start && beat.has_event()
                });
            }
            if source && (op != Operation::Swap || other) {
                return true;
            }
        }
        false
    }

    pub fn transfer_voice(&mut self, op: Operation, target: usize) -> Result<(), &'static str> {
        if !self.voice_enabled(op, target) {
            return Err("Select editable notes and voices");
        }
        let focus = self.selected.unwrap();
        let (first, last) = self.selected_span().unwrap();
        let b = first.beat;
        let bars = &self.doc.score.tracks[b.track].bars;
        let mut changes = Vec::new();
        // Stage every affected pair before mutating the document. A later conflict cancels all bars.
        for (i, part) in bars.iter().enumerate().take(last.beat.bar + 1).skip(b.bar) {
            if part.simile.is_some() {
                return Err("Edit repeated bars separately");
            }
            let mut src = part.voices[b.voice].clone();
            let mut dst = part.voices[target].clone();
            let range = beat_range(first, last, i, src.beats.len());
            let whole_swap = op == Operation::Swap
                && self.range_anchor.is_some()
                && range == (0..src.beats.len());
            if !whole_swap
                && (range.is_empty()
                    || src.is_empty()
                    || (op != Operation::Swap
                        && !src.beats[range.clone()].iter().any(Beat::has_event)))
            {
                continue;
            }
            if op == Operation::Swap
                && (src
                    .beats
                    .iter()
                    .chain(&dst.beats)
                    .any(|b| !b.lyrics.is_empty()))
            {
                if self.doc.manual_lyrics.contains(&b.track) || (b.voice != 0 && target != 0) {
                    return Err("Adjust aligned lyrics first");
                }
                for beat in src.beats.iter_mut().chain(&mut dst.beats) {
                    beat.lyrics.clear();
                }
            }
            if whole_swap {
                // Whole-bar exchanges include unused voices and keep each rhythm intact.
                std::mem::swap(&mut src, &mut dst);
            } else {
                transfer(
                    &mut src,
                    &mut dst,
                    range,
                    self.range_anchor.is_none().then_some(first.string),
                    op,
                )?;
            }
            if src != part.voices[b.voice] {
                changes.push((i, b.voice, src));
            }
            if dst != part.voices[target] {
                changes.push((i, target, dst));
            }
        }
        self.check_voice_changes(&changes)?;
        let target = (op == Operation::Copy).then_some((focus, self.range_anchor));
        self.apply_voices(focus, changes, target, None);
        Ok(())
    }

    pub(crate) fn check_voice_changes(
        &self,
        changes: &[(usize, usize, Voice)],
    ) -> Result<(), &'static str> {
        for (bar, voice, part) in changes {
            self.check_repeat_length(*bar, *voice, part.beats.len())?;
        }
        self.doc
            .check_lengths(changes.iter().map(|(b, v, part)| (*b, *v, part.ticks())))
    }

    // Keep indices for edits that preserve beat order. A tick cannot identify a grace within a group.
    pub(crate) fn apply_beats(&mut self, focus: Selection, changes: Vec<(usize, usize, Voice)>) {
        if let Err(e) = self.check_voice_changes(&changes) {
            self.status = e.into();
            return;
        }
        self.apply_voices(focus, changes, Some((focus, self.range_anchor)), None);
    }

    fn apply_voices(
        &mut self,
        focus: Selection,
        changes: Vec<(usize, usize, Voice)>,
        target: Option<(Selection, Option<Selection>)>,
        offsets: Option<Vec<BeatOffset>>,
    ) {
        if !changes.is_empty() {
            let start = self.doc.score.master_bars.len();
            let mut end = start;
            let mut changes = changes;
            for (bar, _, part) in &mut changes {
                end = end.max(*bar + 1);
                // Only normalize the replacement. Undo must restore imported beam overrides.
                if let Some(first) = part.beats.first_mut() {
                    first.beam = Default::default();
                }
            }
            self.edit(Change::Voices(VoiceEdit {
                focus,
                anchor: self.range_anchor,
                target,
                tail: start..end,
                changes,
                offsets,
            }));
        }
    }

    pub fn splice_voices(
        &mut self,
        target: Selection,
        changes: Vec<(usize, usize, Voice)>,
        offsets: Option<Vec<BeatOffset>>,
    ) {
        if changes.is_empty() {
            self.focus_note(target);
        } else {
            self.apply_voices(
                self.selected.unwrap(),
                changes,
                Some((target, None)),
                offsets,
            );
        }
    }
}

pub(crate) fn beat_range(
    first: Selection,
    last: Selection,
    bar: usize,
    len: usize,
) -> Range<usize> {
    let start = if bar == first.beat.bar {
        first.beat.beat.min(len)
    } else {
        0
    };
    let end = if bar == last.beat.bar {
        (last.beat.beat + 1).min(len)
    } else {
        len
    };
    start..end
}

pub struct LengthIssue {
    pub track: usize,
    pub bar: usize,
    pub voice: usize,
    pub count: cecilia_core::BarCount,
}

impl crate::Document {
    pub fn first_length_issue(&self) -> Option<LengthIssue> {
        for bar in 0..self.score.master_bars.len() {
            for (track, part) in self.score.tracks.iter().enumerate() {
                let Some(column) = part.bars.get(bar) else {
                    continue;
                };
                if column.simile.is_some() {
                    continue;
                }
                for (voice, v) in column.voices.iter().enumerate() {
                    if !v.is_empty()
                        && let Some(count) = self.score.bar_count(track, bar, voice)
                        && !count.is_complete()
                    {
                        return Some(LengthIssue {
                            track,
                            bar,
                            voice,
                            count,
                        });
                    }
                }
            }
        }
        None
    }
}

impl App {
    pub fn fit_bars(&mut self) -> Result<usize, String> {
        let focus = self.selected.unwrap_or_else(|| self.bar_start(self.bar()));
        let range = self
            .selected_span()
            .map_or(focus.beat.bar..=focus.beat.bar, |(a, b)| {
                a.beat.bar..=b.beat.bar
            });
        let track = self.doc.track;
        let mut changes = Vec::new();
        for bar in range {
            let Some(part) = self.doc.score.tracks[track].bars.get(bar) else {
                continue;
            };
            if part.simile.is_some() {
                continue;
            }
            for (voice, original) in part.voices.iter().enumerate() {
                let Some(count) = self.doc.score.bar_count(track, bar, voice) else {
                    continue;
                };
                if original.is_empty() || count.is_complete() {
                    continue;
                }
                let mut next = original.clone();
                let mut ticks = count.ticks;
                // Only remove trailing plain rests. Notes, annotations and sync anchors are protected.
                while ticks > count.expected {
                    let Some(last) = next.beats.last().filter(|b| plain_rest(b) && b.id == 0)
                    else {
                        return Err(self.language.format(
                            "Bar {} voice {} too long to correct with rests",
                            &[format_args!("{}", bar + 1), format_args!("{}", voice + 1)],
                        ));
                    };
                    ticks -= last.ticks();
                    next.beats.pop();
                }
                next.beats.extend(rests(count.expected - ticks)?);
                changes.push((bar, voice, next));
            }
        }
        let count = changes.len();
        self.check_voice_changes(&changes)?;
        self.apply_voices(focus, changes, None, None);
        Ok(count)
    }
}
