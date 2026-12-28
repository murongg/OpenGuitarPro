//! A simile belongs to one track. Store its performed notes for playback and expansion.
use crate::{App, Document, Selection, document::orphan};
use cecilia_core::{Bar, Simile, Simile::*, Track};

fn width(mark: Simile) -> usize {
    if mark == OneBar { 1 } else { 2 }
}

fn source(bars: &[Bar], i: usize) -> Option<usize> {
    let mark = bars[i].simile?;
    let src = i.checked_sub(width(mark))?;
    match mark {
        TwoBarsFirst if bars.get(i + 1)?.simile != Some(TwoBarsSecond) => None,
        TwoBarsSecond if bars[i - 1].simile != Some(TwoBarsFirst) => None,
        _ => Some(src),
    }
}

pub fn splits_pair(track: &Track, range: std::ops::Range<usize>) -> bool {
    (0..track.bars.len()).any(|i| {
        source(&track.bars, i).is_some_and(|src| range.contains(&i) != range.contains(&src))
    })
}

pub struct Edit {
    pub start: usize,
    pub bars: Vec<Bar>,
    pub confirm: bool,
    focus: [(Selection, Option<Selection>); 2],
}

impl Edit {
    pub fn prepare(app: &App, count: usize) -> Result<Self, &'static str> {
        if !matches!(count, 1 | 2) {
            return Err("Repeat one or two bars only");
        }
        let doc = &app.doc;
        let t = &doc.score.tracks[doc.track];
        let at = app.bar();
        let current = t.bars.get(at).ok_or("Bar missing on this track")?;
        let mut start = at;
        let mut end = at + count;
        let expand = current.simile.is_some_and(|m| width(m) == count);
        if expand {
            if source(&t.bars, at).is_none() {
                return Err("Incomplete repeat sign");
            }
            if current.simile == Some(TwoBarsSecond) {
                start = at.saturating_sub(1);
                end = start + count;
            }
        } else if let Some((a, b)) = app.selected_span().filter(|_| app.range_anchor.is_some()) {
            start = a.beat.bar;
            end = (b.beat.bar + 1).max(start + count);
        }
        if end > t.bars.len()
            || end > doc.score.master_bars.len()
            || !(end - start).is_multiple_of(count)
        {
            return Err("Select consecutive pairs of bars");
        }
        if !expand && start < count {
            return Err("Not enough preceding bars");
        }
        let mut confirm = false;
        let mut bars = Vec::new();
        for i in start..end {
            let dst = &t.bars[i];
            if expand {
                let mut bar = dst.clone();
                bar.simile = None;
                bars.push(bar);
                continue;
            }
            if dst.simile.is_some() {
                return Err("Expand repeats in target bars");
            }
            let src = start - count + (i - start) % count;
            if doc.score.master_bars[src].time_signature != doc.score.master_bars[i].time_signature
                || doc.score.played_ticks(src) != doc.score.played_ticks(i)
            {
                return Err("Meter or duration mismatch");
            }
            if t.bars[src].voices.iter().all(|v| v.is_empty()) {
                return Err("Enter notes or rests in the source bar");
            }
            for beat in dst.voices.iter().flat_map(|v| &v.beats) {
                app.check_removal(doc.track, beat)?;
                confirm |= !beat.empty;
            }
            let mut bar = Bar {
                clef: dst.clef,
                pedal: dst.pedal.clone(),
                voices: vec![],
                simile: Some(if count == 1 {
                    OneBar
                } else if (i - start).is_multiple_of(2) {
                    TwoBarsFirst
                } else {
                    TwoBarsSecond
                }),
            };
            copy_music(&t.bars[src], &mut bar);
            for (v, voice) in bar.voices.iter().enumerate() {
                app.check_repeat_length(i, v, voice.beats.len())?;
            }
            bars.push(bar);
        }
        if !expand {
            doc.check_lengths(bars.iter().enumerate().flat_map(|(offset, bar)| {
                bar.voices
                    .iter()
                    .enumerate()
                    .map(move |(v, part)| (start + offset, v, part.ticks()))
            }))?;
        }
        if !expand && let Some(next) = t.bars.get(end).filter(|b| b.simile.is_none()) {
            for (v, voice) in next.voices.iter().enumerate() {
                let previous = bars
                    .last()
                    .and_then(|bar| bar.voices.get(v))
                    .and_then(|v| v.beats.last());
                if voice
                    .beats
                    .first()
                    .is_some_and(|b| b.notes.iter().any(|n| orphan(n, previous)))
                {
                    return Err("Remove the tie into the next bar first");
                }
            }
        }
        let focus = app.bar_start(if expand { at } else { start });
        Ok(Self {
            start,
            bars,
            confirm,
            focus: [
                (focus, None),
                (
                    app.selected.unwrap_or_else(|| app.bar_start(at)),
                    app.range_anchor,
                ),
            ],
        })
    }

    pub fn exchange(&mut self, app: &mut App) {
        app.pause();
        // Track changes between undo and redo must never redirect the bar swap.
        let (target, anchor) = self.focus[0];
        self.focus.swap(0, 1);
        let track = target.beat.track;
        let bars = &mut app.doc.score.tracks[track].bars[self.start..];
        let len = self.bars.len();
        self.bars.swap_with_slice(&mut bars[..len]);
        app.doc
            .sync_after_edit(track, self.start..self.start + len, true);
        app.clear_selection();
        app.doc.active_voice = target.beat.voice;
        app.doc.switch(track);
        app.refresh();
        app.cache.get_mut().clear();
        if app.doc.editable(target) {
            app.focus_note(target);
            app.range_anchor = anchor;
        } else {
            app.focus_simile(target.beat.bar);
        }
    }
}

fn copy_music(from: &Bar, to: &mut Bar) {
    let mut voices = from.voices.clone();
    for (v, voice) in voices.iter_mut().enumerate() {
        for (i, beat) in voice.beats.iter_mut().enumerate() {
            // IDs and annotations on imported signs belong to the destination beat.
            let local = to.voices.get(v).and_then(|part| part.beats.get(i));
            beat.id = local.map_or(0, |b| b.id);
            beat.lyrics = local.map(|b| b.lyrics.clone()).unwrap_or_default();
            beat.show_timer = local.is_some_and(|b| b.show_timer);
            beat.text = local.and_then(|b| b.text.clone());
        }
    }
    to.voices = voices;
}

// Follow only edited sources. Unrelated imported marks can have their own stored notes.
fn linked(bars: &[Bar], changed: impl IntoIterator<Item = usize>) -> Vec<(usize, usize)> {
    let mut affected = vec![false; bars.len()];
    for i in changed {
        affected[i] = true;
    }
    let mut links = Vec::new();
    for i in 0..bars.len() {
        if let Some(src) = source(bars, i)
            && (affected[i] || affected[src])
        {
            affected[i] = true;
            links.push((i, src));
        }
    }
    links
}

pub(crate) fn sync(track: &mut Track, changed: impl IntoIterator<Item = usize>) -> bool {
    let bars = &mut track.bars;
    let links = linked(bars, changed);
    for &(i, src) in &links {
        let (before, after) = bars.split_at_mut(i);
        // Walking in score order also refreshes chains of consecutive signs.
        copy_music(&before[src], &mut after[0]);
        for (v, part) in after[0].voices.iter_mut().enumerate() {
            let previous = before[i - 1].voices.get(v).and_then(|v| v.beats.last());
            if let Some(first) = part.beats.first_mut() {
                for n in &mut first.notes {
                    if orphan(n, previous) {
                        n.tie = false;
                    }
                }
            }
        }
    }
    !links.is_empty()
}

impl Document {
    pub fn check_note_timing(
        &self,
        n: Selection,
        beat: &cecilia_core::Beat,
    ) -> Result<(), &'static str> {
        let b = n.beat;
        let old = self.beat(n).ticks();
        if old == beat.ticks() {
            return Ok(());
        }
        let part = &self.score.tracks[b.track].bars[b.bar].voices[b.voice];
        self.check_lengths([(b.bar, b.voice, part.ticks() - old + beat.ticks())])
    }

    // Validate the whole edit before moving notes or replacing the clipboard. An edit to a
    // source bar also changes the duration of every simile that follows it.
    pub fn check_lengths(
        &self,
        changes: impl IntoIterator<Item = (usize, usize, u32)>,
    ) -> Result<(), &'static str> {
        let score = &self.score;
        if !score
            .master_bars
            .iter()
            .enumerate()
            .any(|(i, m)| score.variable_length(i) && !m.tempo_changes.is_empty())
        {
            return Ok(());
        }
        let bars = &score.tracks[self.track].bars;
        let mut lengths = std::collections::BTreeMap::new();
        for (bar, voice, ticks) in changes {
            let voices = lengths.entry(bar).or_insert_with(|| {
                bars[bar]
                    .voices
                    .iter()
                    .map(|v| v.ticks())
                    .collect::<Vec<_>>()
            });
            voices[voice] = ticks;
        }
        for (bar, src) in linked(bars, lengths.keys().copied()) {
            let source = lengths
                .get(&src)
                .cloned()
                .unwrap_or_else(|| bars[src].voices.iter().map(|v| v.ticks()).collect());
            lengths.insert(bar, source);
        }
        for (i, voices) in lengths {
            let m = &score.master_bars[i];
            if !score.variable_length(i) || m.tempo_changes.is_empty() {
                continue;
            }
            let others = score
                .tracks
                .iter()
                .enumerate()
                .filter(|(t, _)| *t != self.track)
                .filter_map(|(_, t)| t.bars.get(i))
                .flat_map(|b| &b.voices)
                .map(|v| v.ticks());
            let ticks = m.flexible_ticks(others.chain(voices).max().unwrap_or(0));
            if m.tempo_changes.iter().any(|c| c.tick >= ticks) {
                return Err("Move the tempo point before shortening the bar");
            }
        }
        Ok(())
    }

    pub fn sync_after_edit(
        &mut self,
        track: usize,
        changed: impl IntoIterator<Item = usize>,
        lyrics_changed: bool,
    ) {
        let part = &mut self.score.tracks[track];
        // Undo can remove the last sign and still shift the words after it.
        if (sync(part, changed) || lyrics_changed)
            && let Some(lines) = self.verses.get(&track)
            && !self.manual_lyrics.contains(&track)
        {
            crate::lyrics::distribute(part, lines);
        }
    }
}

impl App {
    pub fn check_repeat_length(
        &self,
        bar: usize,
        voice: usize,
        len: usize,
    ) -> Result<(), &'static str> {
        let track = self.doc.track;
        let bars = &self.doc.score.tracks[track].bars;
        if len >= bars[bar].voices[voice].beats.len() {
            return Ok(());
        }
        for (i, _) in linked(bars, [bar]) {
            if bars[i].voices[voice]
                .beats
                .iter()
                .skip(len)
                .any(|b| b.text.is_some() || b.show_timer || self.check_removal(track, b).is_err())
            {
                return Err("Expand the repeat to keep text, lyrics and sync points");
            }
        }
        Ok(())
    }

    pub fn simile(&self, bar: usize) -> Option<Simile> {
        self.doc.score.tracks[self.doc.track].bars.get(bar)?.simile
    }

    pub fn focus_simile(&mut self, bar: usize) {
        self.clear_selection();
        if let Some(t) = self
            .doc
            .sequence
            .time_of(cecilia_audio::Location { bar, tick: 0 })
        {
            self.seek(t);
        }
        self.simile_cursor = Some(bar);
        self.follow();
        self.cache.get_mut().clear();
    }
}
