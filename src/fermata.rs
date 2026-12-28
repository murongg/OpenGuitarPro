//! A fermata stretches one shared beat without moving the written notes or tempo nodes.
use crate::App;
use cecilia_core::{Fermata, FermataKind, Score, TempoChange};
use std::collections::BTreeMap;

pub struct Editor {
    pub mark: Fermata,
    pub existing: bool,
}

impl Editor {
    pub fn open(a: &App) -> Option<Self> {
        let n = a.selected?;
        let b = a.doc.beat(n);
        if a.playing
            || a.listening.is_some()
            || !a.doc.editable(n)
            || b.empty
            || b.effects.grace.is_some()
        {
            return None;
        }
        let loc = a.doc.location(n.beat)?;
        let tick = loc.tick;
        let score = &a.doc.score;
        if tick >= score.played_ticks(loc.bar) {
            return None;
        }
        let old = score.master_bars[loc.bar]
            .fermatas
            .iter()
            .find(|m| m.tick == tick);
        let kind = FermataKind::Medium;
        Some(Self {
            mark: old.copied().unwrap_or(Fermata {
                tick,
                kind,
                length: 0.5,
            }),
            existing: old.is_some(),
        })
    }

    pub fn commit(&self, a: &mut App, remove: bool) {
        a.notation(|bar| {
            let marks = &mut bar.fermatas;
            marks.retain(|m| m.tick != self.mark.tick);
            if !remove {
                let at = marks.partition_point(|m| m.tick < self.mark.tick);
                marks.insert(at, self.mark);
            }
        });
    }
}

// Use the shortest shared subdivision, including rests, even if its track is muted.
// Pair written and performed onsets before projecting holds onto a swung playback copy.
fn boundaries(score: &Score, playback: &Score, bar: usize) -> BTreeMap<u32, u32> {
    let mut times = BTreeMap::new();
    let end = score.played_ticks(bar);
    for (a, b) in score.tracks.iter().zip(&playback.tracks) {
        let (Some(src), Some(dst)) = (a.bars.get(bar), b.bars.get(bar)) else {
            continue;
        };
        for (src, dst) in src.voices.iter().zip(&dst.voices) {
            let (mut written, mut played) = (0, 0);
            for (q, p) in src.beats.iter().zip(&dst.beats) {
                if !q.empty && q.effects.grace.is_none() && written < end {
                    times.entry(written).or_insert(played);
                }
                written += q.ticks();
                played += p.ticks();
            }
            if written > 0 && written < end {
                times.entry(written).or_insert(played);
            }
        }
    }
    times.insert(end, end);
    times
}

pub fn perform(score: &Score, playback: &mut Score) {
    let mut bpm = f64::from(playback.tempo);
    for (i, bar) in score.master_bars.iter().enumerate() {
        if bar.fermatas.is_empty() {
            if let Some(change) = playback.master_bars[i].tempo_changes.last() {
                bpm = change.bpm;
            }
            continue;
        }
        let mut times = boundaries(score, playback, i);
        let end = score.played_ticks(i);
        for f in &bar.fermatas {
            if f.tick < end {
                times.entry(f.tick).or_insert(f.tick);
            }
        }
        let changes = &mut playback.master_bars[i].tempo_changes;
        // Keep authored tempo changes inside a hold and restore the current BPM at its end.
        let mut events: BTreeMap<u32, (Option<f64>, Option<f64>)> = BTreeMap::new();
        for c in changes.drain(..) {
            events.entry(c.tick).or_default().0 = Some(c.bpm);
        }
        for f in &bar.fermatas {
            let mut ticks = times.range(f.tick..).map(|(_, v)| *v);
            let (Some(from), Some(to)) = (ticks.next(), ticks.next()) else {
                continue;
            };
            if to <= from {
                continue;
            }
            // shortcut: tempo interpolation fitted to five GP8 slider values, recalibrate if playback changes.
            let factor = 12. / (8. - 5. * f.length.clamp(0., 1.));
            events.entry(from).or_default().1 = Some(factor);
            events.entry(to).or_default().1 = Some(1.);
        }
        let mut stretch = 1.;
        for (tick, (tempo, ratio)) in events {
            bpm = tempo.unwrap_or(bpm);
            stretch = ratio.unwrap_or(stretch);
            changes.push(TempoChange {
                tick,
                bpm: bpm / stretch,
            });
        }
    }
}
