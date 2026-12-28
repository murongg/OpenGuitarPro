use crate::{App, Selection};
use cecilia_core::{Beat, Fading, Hairpin, Score, dynamic_name};

pub const LEVELS: [u8; 8] = [15, 31, 47, 63, 79, 95, 111, 127];

pub struct Editor {
    pub kind: Hairpin,
    pub from: u8,
    pub to: Option<u8>,
    pub existing: bool,
    pub target: Option<Selection>,
}

fn following(app: &App, after: Selection) -> impl Iterator<Item = (Selection, &Beat)> {
    let b = after.beat;
    app.doc.score.tracks[b.track]
        .bars
        .iter()
        .enumerate()
        .skip(b.bar)
        .take_while(|(_, bar)| bar.simile.is_none())
        .flat_map(move |(i, bar)| {
            let start = if i == b.bar { b.beat + 1 } else { 0 };
            bar.voices[b.voice]
                .beats
                .iter()
                .enumerate()
                .skip(start)
                .filter(|(_, beat)| !beat.notes.is_empty())
                .map(move |(j, beat)| {
                    let mut n = after;
                    n.beat.bar = i;
                    n.beat.beat = j;
                    (n, beat)
                })
        })
}

// GP files repeat the active dynamic on every note. Stop at the next actual marking.
fn through(app: &App, first: Selection) -> Selection {
    let before = app.doc.beat(first).dynamic_velocity();
    following(app, first)
        .take_while(|(_, b)| b.dynamic_velocity() == before)
        .last()
        .map_or(first, |(s, _)| s)
}

impl App {
    pub fn fade_state(&self, kind: Fading) -> Option<bool> {
        self.sounding_beats()
            .map(|b| b.effects.fading() == Some(kind))
            .reduce(|a, b| a && b)
    }

    pub fn toggle_fade(&mut self, kind: Fading) {
        let Some(remove) = self.fade_state(kind) else {
            return;
        };
        self.edit_beats(|b| {
            if !b.notes.is_empty() {
                b.effects.set_fading((!remove).then_some(kind));
            }
        });
    }

    pub fn set_dynamic(&mut self, value: u8) {
        let Some((first, last)) = self.selected_span() else {
            return;
        };
        if self.sounding_beats().next().is_none() {
            return;
        }
        let end = if self.range_anchor.is_none() {
            through(self, first)
        } else {
            last
        };
        self.edit_through(first, end, |b| {
            if !b.notes.is_empty() {
                b.set_dynamic(value)
            }
        });
    }
}

impl Editor {
    pub fn open(app: &App, kind: Hairpin) -> Option<Self> {
        let (_, last) = app.selected_span()?;
        let first = app.sounding_beats().next()?;
        let from = first.dynamic_velocity();
        let mut target = following(app, last).next().map(|(s, _)| s);
        // At the end of a piece, use the last selected attack as the destination.
        if target.is_none()
            && app.sounding_beats().nth(1).is_some()
            && !app.doc.beat(last).notes.is_empty()
        {
            target = Some(last);
        }
        let existing = app.selected_beats().any(|b| b.effects.hairpin.is_some());
        let mut ed = Self {
            kind,
            from,
            to: None,
            existing,
            target,
        };
        if let Some(n) = target {
            let current = app.doc.beat(n).dynamic_velocity();
            ed.to = if ed.accepts(current) {
                Some(current)
            } else {
                LEVELS
                    .into_iter()
                    .filter(|&v| ed.accepts(v))
                    .min_by_key(|v| v.abs_diff(from))
            };
        }
        Some(ed)
    }

    pub fn accepts(&self, value: u8) -> bool {
        self.target.is_some()
            && LEVELS.contains(&value)
            && match self.kind {
                Hairpin::Crescendo => value > self.from,
                Hairpin::Decrescendo => value < self.from,
            }
    }

    pub fn commit(&self, app: &mut App) {
        let Some((first, last)) = app.selected_span() else {
            return;
        };
        let Some((target, to)) = self.target.zip(self.to) else {
            app.edit_beats(|b| {
                if !b.empty {
                    b.effects.hairpin = Some(self.kind)
                }
            });
            return;
        };
        let mut count = app.selected_beats().count() - usize::from(target == last);
        app.edit_through(first, through(app, target), |b| {
            if count > 0 {
                count -= 1;
                if !b.empty {
                    b.effects.hairpin = Some(self.kind);
                }
                if !b.notes.is_empty() {
                    b.set_dynamic(self.from);
                }
            } else if !b.notes.is_empty() {
                b.set_dynamic(to);
            }
        });
    }
}

pub fn preserved(score: &Score, saved: &Score) -> bool {
    type Mark = (
        [usize; 4],
        Option<Hairpin>,
        Option<Fading>,
        Option<&'static str>,
    );
    fn marks(s: &Score) -> Vec<Mark> {
        let mut result = vec![];
        for (t, track) in s.tracks.iter().enumerate() {
            let hairpins = track
                .bars
                .iter()
                .flat_map(|b| &b.voices)
                .flat_map(|v| &v.beats)
                .any(|b| b.effects.hairpin.is_some());
            for (i, bar) in track.bars.iter().enumerate() {
                for (v, voice) in bar.voices.iter().enumerate() {
                    for (j, b) in voice.beats.iter().filter(|b| !b.empty).enumerate() {
                        if b.effects.hairpin.is_some()
                            || b.effects.fading().is_some()
                            || (hairpins && !b.notes.is_empty())
                        {
                            result.push((
                                [t, i, v, j],
                                b.effects.hairpin,
                                b.effects.fading(),
                                (hairpins && !b.notes.is_empty())
                                    .then(|| dynamic_name(b.dynamic_velocity())),
                            ));
                        }
                    }
                }
            }
        }
        result
    }
    marks(score) == marks(saved)
}
