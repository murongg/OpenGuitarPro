//! A beam override is stored on the right-hand beat. A stem belongs to its entire group.
use crate::{App, Change, voices::beat_range};
use cecilia_core::{BeamMode, Beat, MasterBar, StemDir};
use cecilia_engrave::display::BeatRef;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Mode(BeamMode),
    Stem(StemDir),
    AutoStem,
    Invert,
    Tuplets,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Style {
    beam: BeamMode,
    stem: StemDir,
    inverted: bool,
}

impl Style {
    pub fn read(b: &Beat) -> Self {
        Self {
            beam: b.beam,
            stem: b.stem,
            inverted: b.invert_stem,
        }
    }

    pub fn exchange(&mut self, b: &mut Beat) {
        std::mem::swap(&mut b.beam, &mut self.beam);
        std::mem::swap(&mut b.stem, &mut self.stem);
        std::mem::swap(&mut b.invert_stem, &mut self.inverted);
    }
}

fn written(b: &Beat) -> bool {
    !b.empty && b.effects.grace.is_none() && !b.notes.is_empty()
}

fn editable_pair(left: &Beat, right: &Beat, mode: BeamMode) -> bool {
    let min = if mode == BeamMode::BreakSecondary {
        16
    } else {
        8
    };
    [left, right]
        .iter()
        .all(|b| written(b) && b.duration.value.denominator() >= min)
}

fn groups(beats: &[Beat], bar: &MasterBar) -> impl Iterator<Item = Range<usize>> {
    let mut tick = 0;
    let mut start = 0;
    (0..beats.len()).filter_map(move |i| {
        tick += beats[i].ticks();
        if beats
            .get(i + 1)
            .is_some_and(|b| bar.joins_beam(&beats[i], b, tick))
        {
            return None;
        }
        let group = start..i + 1;
        start = i + 1;
        Some(group)
    })
}

fn stems(
    beats: &[Beat],
    bar: &MasterBar,
    selection: Range<usize>,
    action: Action,
    mut set: impl FnMut(usize, Style),
) {
    for group in groups(beats, bar) {
        if group.start >= selection.end || group.end <= selection.start {
            continue;
        }
        let notes = &beats[group.clone()];
        if !written(&notes[0]) || notes[0].duration.value.denominator() == 1 {
            continue;
        }
        let fixed = notes.iter().find(|q| q.stem != StemDir::Auto);
        let (stem, inverted) = match (action, fixed) {
            (Action::Stem(dir), _) => (dir, false),
            (Action::AutoStem, _) => (StemDir::Auto, false),
            (_, Some(q)) => (
                if q.stem == StemDir::Up {
                    StemDir::Down
                } else {
                    StemDir::Up
                },
                false,
            ),
            _ => (StemDir::Auto, !notes.iter().any(|q| q.invert_stem)),
        };
        for i in group {
            set(
                i,
                Style {
                    beam: beats[i].beam,
                    stem,
                    inverted,
                },
            );
        }
    }
}

fn tuplets(
    beats: &[Beat],
    selection: Range<usize>,
    single: bool,
    mut set: impl FnMut(usize, Style),
) {
    let mut start = 0;
    for run in beats.chunk_by(|l, r| {
        l.duration.tuplet == r.duration.tuplet && editable_pair(l, r, BeamMode::Force)
    }) {
        let end = start + run.len();
        let range = start..end;
        start = end;
        let Some(ratio) = run[0].duration.tuplet else {
            continue;
        };
        if range.start >= selection.end || range.end <= selection.start {
            continue;
        }
        let mut fill = 0;
        for i in range.start + 1..end {
            let left = beats[i - 1].duration;
            fill += left.ticks();
            // Match the tuplet brackets even for mixed note lengths.
            let split = fill + 2 >= u32::from(ratio.times) * left.value.ticks();
            if split {
                fill = 0;
            }
            if single || (i > selection.start && i < selection.end) {
                let beam = if split {
                    BeamMode::Break
                } else {
                    BeamMode::Force
                };
                set(
                    i,
                    Style {
                        beam,
                        ..Style::read(&beats[i])
                    },
                );
            }
        }
    }
}

impl App {
    pub fn beaming(&mut self, action: Action) {
        let mut changes = vec![];
        if let Err(message) = self.visit_beaming(action, |id, old, new| {
            if old != new {
                changes.push((id, new));
            }
        }) {
            self.status = message.into();
        } else if !changes.is_empty() {
            self.edit(Change::Beaming(changes));
        }
    }

    pub fn beaming_state(&self, action: Action) -> Option<bool> {
        let mut state = None;
        self.visit_beaming(action, |_, old, new| {
            let active = if action == Action::Invert {
                old.inverted || old.stem != StemDir::Auto
            } else {
                old == new
            };
            state = Some(state.unwrap_or(true) && active);
        })
        .ok()?;
        state
    }

    fn visit_beaming(
        &self,
        action: Action,
        mut visit: impl FnMut(BeatRef, Style, Style),
    ) -> Result<(), &'static str> {
        use Action::*;
        let Some((first, last)) = self.selected_span() else {
            return Ok(());
        };
        if !self.doc.editable(first) {
            return Ok(());
        }
        if matches!(action, AutoStem | Invert)
            && !self.doc.score.tracks[first.beat.track]
                .staves()
                .iter()
                .any(|s| s.notation() == cecilia_core::Notation::Standard)
        {
            return Ok(());
        }
        let single = first.beat == last.beat;
        let b = first.beat;
        for bar in b.bar..=last.beat.bar {
            let part = &self.doc.score.tracks[b.track].bars[bar];
            if part.simile.is_some() {
                return Err("Expand repeats or edit in parts");
            }
            let beats = &part.voices[b.voice].beats;
            let selection = beat_range(first, last, bar, beats.len());
            if selection.is_empty() {
                continue;
            }
            let mut set = |i: usize, style: Style| {
                visit(BeatRef { bar, beat: i, ..b }, Style::read(&beats[i]), style);
            };
            match action {
                Stem(_) | AutoStem | Invert => {
                    stems(
                        beats,
                        &self.doc.score.master_bars[bar],
                        selection,
                        action,
                        &mut set,
                    );
                }
                Mode(mode) => {
                    // A single cursor controls the next join. Ranges only touch internal edges.
                    let end = if single {
                        (selection.end + 1).min(beats.len())
                    } else {
                        selection.end
                    };
                    for i in selection.start + 1..end {
                        if (mode == BeamMode::Auto && beats[i].beam != BeamMode::Auto)
                            || editable_pair(&beats[i - 1], &beats[i], mode)
                        {
                            set(
                                i,
                                Style {
                                    beam: mode,
                                    ..Style::read(&beats[i])
                                },
                            );
                        }
                    }
                }
                Tuplets => {
                    tuplets(beats, selection, single, &mut set);
                }
            }
        }
        Ok(())
    }
}
