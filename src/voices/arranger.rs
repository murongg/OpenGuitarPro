//! Rebar a track in written order. Plan every voice before changing the score.
use super::rests;
use crate::{App, Selection};
use cecilia_core::{BarCount, Beat, Note, Score, Voice};
use std::collections::BTreeMap;

const SPLIT: &str = "Cannot split this tuplet or technique at a barline. Score unchanged.";
const LIMIT: &str = "Too many bars or tracks";

fn continuation(beat: &Beat, drums: bool) -> Beat {
    let mut next = Beat::default();
    if !drums {
        for n in beat.notes.iter().filter(|n| !n.dead) {
            let mut tied = Note::new(n.string, n.fret);
            tied.tie = true;
            tied.velocity = n.velocity;
            tied.alter = n.alter;
            tied.effects.harmonic = n.effects.harmonic;
            next.notes.push(tied);
        }
    }
    next
}

struct Run<'a> {
    score: &'a Score,
    start: usize,
    limit: usize,
    drums: bool,
    output: Vec<Voice>,
    used: u32,
}

impl Run<'_> {
    fn bar(&self) -> usize {
        self.start + self.output.len() - 1
    }

    fn meter(&self) -> u32 {
        self.score.master_bars[self.bar().min(self.score.master_bars.len() - 1)].ticks()
    }

    fn next(&mut self) -> Result<(), &'static str> {
        if self.bar() + 1 >= self.limit {
            return Err("Adjust the bars before a free-time or repeated bar first");
        }
        if self.bar() + 2 > 10000 || (self.bar() + 2) * self.score.tracks.len() > 128000 {
            return Err(LIMIT);
        }
        self.output.push(Voice::default());
        self.used = 0;
        Ok(())
    }

    fn push(&mut self, beat: &Beat) -> Result<(usize, usize), &'static str> {
        if self.used == self.meter() {
            self.next()?;
        }
        let dest = (self.bar(), self.output.last().unwrap().beats.len());
        let mut left = beat.ticks();
        let mut first = true;
        loop {
            let room = self
                .meter()
                .checked_sub(self.used)
                .filter(|&r| r > 0)
                .ok_or("Invalid meter or tempo")?;
            let close = BarCount {
                ticks: left,
                expected: room,
            }
            .is_complete();
            if first && (left <= room || close) {
                self.output.last_mut().unwrap().beats.push(beat.clone());
                self.used += if close { room } else { left };
                break;
            }
            if beat.duration.tuplet.is_some()
                || beat.effects.tremolo_bar.is_some()
                || beat.effects.legato
                || beat.notes.iter().any(|n| {
                    n.effects.bend.is_some()
                        || n.effects.trill.is_some()
                        || crate::tuning::links_next(n)
                })
            {
                return Err(SPLIT);
            }
            let take = left.min(room);
            for rest in rests(take)? {
                // Only the onset owns the sync ID, lyrics, chord, text and attack effects.
                let mut piece = if first {
                    beat.clone()
                } else {
                    continuation(beat, self.drums)
                };
                piece.duration = rest.duration;
                self.output.last_mut().unwrap().beats.push(piece);
                first = false;
            }
            self.used += take;
            left -= take;
            if left == 0 {
                break;
            }
            self.next()?;
        }
        Ok(dest)
    }

    fn finish(mut self) -> Result<Vec<Voice>, &'static str> {
        let gap = self.meter() - self.used;
        if gap > 0 {
            self.output.last_mut().unwrap().beats.extend(rests(gap)?);
        }
        Ok(self.output)
    }
}

impl App {
    pub fn arrange_bars(&mut self) -> Result<bool, &'static str> {
        let score = &self.doc.score;
        let track = self.doc.track;
        let part = &score.tracks[track];
        let len = score.master_bars.len();
        if score.tracks.iter().any(|t| t.bars.len() != len) {
            return Err("Invalid bar or voice count");
        }
        let mut changes = vec![];
        let mut moved = BTreeMap::new();
        let protected = |i: usize| score.variable_length(i) || part.bars[i].simile.is_some();
        for v in 0..cecilia_core::MAX_VOICES {
            let voice = |i: usize| part.bars[i].voices.get(v);
            let empty = |i: usize| voice(i).is_none_or(Voice::is_empty);
            let mut start = 0;
            while start < len {
                if protected(start) || empty(start) {
                    start += 1;
                    continue;
                }
                let end = (start + 1..len)
                    .find(|&i| protected(i) || empty(i))
                    .unwrap_or(len);
                // A gap in a secondary voice is intentional silence. Never pull a later entry across it.
                let limit = (end..len)
                    .find(|&i| protected(i) || !empty(i))
                    .unwrap_or(usize::MAX);
                if (start..end).all(|i| {
                    score
                        .bar_count(track, i, v)
                        .is_some_and(|c| c.is_complete())
                }) {
                    start = end;
                    continue;
                }
                let mut run = Run {
                    score,
                    start,
                    limit,
                    drums: part.is_percussion(),
                    output: vec![Voice::default()],
                    used: 0,
                };
                for bar in start..end {
                    for (i, beat) in voice(bar).unwrap().beats.iter().enumerate() {
                        if beat.empty {
                            continue;
                        }
                        let dest = run.push(beat)?;
                        moved.insert((bar, v, i), dest);
                    }
                }
                let mut output = run.finish()?;
                output.resize_with(output.len().max(end - start), || Voice {
                    beats: vec![Beat {
                        empty: true,
                        ..Beat::default()
                    }],
                });
                for (offset, next) in output.into_iter().enumerate() {
                    let bar = start + offset;
                    if bar >= len || voice(bar) != Some(&next) {
                        if bar < len {
                            for placeholder in voice(bar).unwrap().beats.iter().filter(|b| b.empty)
                            {
                                self.check_removal(track, placeholder)?;
                            }
                            self.check_repeat_length(bar, v, next.beats.len())?;
                        }
                        changes.push((bar, v, next));
                    }
                }
                start = end;
            }
        }
        if changes.is_empty() {
            return Ok(false);
        }
        let focus = self.selected.unwrap_or_else(|| self.bar_start(self.bar()));
        let remap = |mut n: Selection| {
            let b = &mut n.beat;
            if let Some(&(bar, beat)) = moved.get(&(b.bar, b.voice, b.beat)) {
                b.bar = bar;
                b.beat = beat;
            } else if let Some((_, _, voice)) = changes
                .iter()
                .find(|(bar, v, _)| (*bar, *v) == (b.bar, b.voice))
            {
                b.beat = b.beat.min(voice.beats.len().saturating_sub(1));
            }
            n
        };
        let target = Some((remap(focus), self.range_anchor.map(remap)));
        let mut offsets = score.design.beat_offsets.clone();
        for o in offsets.iter_mut().filter(|o| o.track == track) {
            if let Some(&(bar, beat)) = moved.get(&(o.bar, o.voice, o.beat)) {
                o.bar = bar;
                o.beat = beat;
            }
        }
        self.apply_voices(focus, changes, target, Some(offsets));
        Ok(true)
    }
}
