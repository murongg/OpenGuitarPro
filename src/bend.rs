use crate::{App, Change, Selection};
use Shape::*;
use cecilia_core::{Bend, BendPoint, Whammy};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Bar(Whammy),
    BendUp,
    Release,
    BendRelease,
    Hold,
    Prebend,
    PrebendBend,
    PrebendRelease,
}

#[derive(Debug, Clone, Copy)]
pub enum Action {
    Choose(Shape),
    Drag(usize, u8, i16),
    Reset,
}

pub struct Editor {
    selection: Selection,
    pub existing: bool,
    pub points: Vec<BendPoint>,
    pub shape: Shape,
    pub tied: bool,
    origin: i16,
}

fn point(position: u8, value: i16) -> BendPoint {
    BendPoint {
        position,
        value,
        vibrato: false,
    }
}

impl Editor {
    pub fn whammy(app: &App) -> Option<Self> {
        let beat = app.sounding_beats().next()?;
        let old = beat
            .effects
            .tremolo_bar
            .as_ref()
            .filter(|c| !c.points.is_empty());
        let mut ed = Self {
            selection: app.selected?,
            existing: old.is_some(),
            points: old.map(|c| c.points.clone()).unwrap_or_default(),
            shape: Bar(old.map_or(Whammy::Dip, Bend::whammy_shape)),
            tied: false,
            origin: 0,
        };
        if !ed.existing {
            ed.reset();
        }
        Some(ed)
    }

    pub fn is_bar(&self) -> bool {
        matches!(self.shape, Bar(_))
    }

    pub fn open(app: &App) -> Option<Self> {
        let selection = app.selected.filter(|&n| app.doc.editable(n))?;
        let note = app.doc.beat(selection).note_on_string(selection.string)?;
        if note.dead {
            return None;
        }
        let origin = if note.tie {
            app.doc
                .previous_note(selection)
                .and_then(|n| n.effects.bend.as_ref())
                .and_then(|b| b.points.last())
                .map_or(0, |p| p.value.clamp(0, 12))
        } else {
            0
        };
        let mut ed = Self {
            selection,
            existing: note.effects.bend.is_some(),
            points: vec![],
            shape: if origin == 12 { Hold } else { BendUp },
            tied: note.tie,
            origin,
        };
        if let Some(b) = &note.effects.bend {
            ed.points = b.points.clone();
            // A leading flat segment encodes the delay before a simple bend in GP5.
            if let [a, m, _] = &ed.points[..]
                && a.position == 0
                && m.value == a.value
                && !a.vibrato
            {
                ed.points.remove(0);
            }
            let a = ed.points.first()?.value;
            let z = ed.points.last()?.value;
            ed.shape = if ed.points.len() > 2 {
                BendRelease
            } else if a == z {
                if note.tie { Hold } else { Prebend }
            } else if a > z {
                if note.tie { Release } else { PrebendRelease }
            } else if a > 0 && !note.tie {
                PrebendBend
            } else {
                BendUp
            };
        } else {
            ed.reset();
        }
        Some(ed)
    }

    pub fn enabled(&self, shape: Shape) -> bool {
        if self.is_bar() != matches!(shape, Bar(_)) {
            return false;
        }
        match shape {
            Bar(_) => true,
            Release | Hold => self.tied && self.origin > 0,
            Prebend | PrebendBend | PrebendRelease => !self.tied,
            BendUp | BendRelease => self.origin < 12,
        }
    }

    fn reset(&mut self) {
        let v = self.origin;
        let peak = (v + 4).min(12);
        self.points = match self.shape {
            Bar(kind) => match kind {
                Whammy::Dip => vec![point(0, 0), point(30, -4), point(60, 0)],
                Whammy::InvertedDip => vec![point(0, 0), point(30, 4), point(60, 0)],
                Whammy::Dive => vec![point(0, 0), point(60, -4)],
                Whammy::Rise => vec![point(0, 0), point(60, 4)],
                Whammy::ReleaseUp => vec![point(0, -4), point(60, 0)],
                Whammy::ReleaseDown => vec![point(0, 4), point(60, 0)],
            },
            BendUp => vec![point(0, v), point(15, peak)],
            Release => vec![point(0, v), point(15, 0)],
            BendRelease => vec![point(0, v), point(10, peak), point(20, peak), point(30, 0)],
            Hold => vec![point(0, v), point(60, v)],
            Prebend => vec![point(0, 4), point(60, 4)],
            PrebendBend => vec![point(0, 4), point(15, 6)],
            PrebendRelease => vec![point(0, 4), point(15, 0)],
        }
    }

    pub fn update(&mut self, action: Action) {
        match action {
            Action::Choose(s) if self.enabled(s) => {
                self.shape = s;
                self.reset();
            }
            Action::Choose(_) => {}
            Action::Reset => self.reset(),
            Action::Drag(i, x, y) => {
                let p = &mut self.points;
                if i >= p.len() || p.len() < 2 || self.shape == Hold {
                    return;
                }
                if self.shape == Prebend {
                    for q in p {
                        q.value = y.clamp(1, 12);
                    }
                    return;
                }
                let lo = if i == 0 {
                    0
                } else {
                    p[i - 1].position.saturating_add(1)
                };
                let hi = p.get(i + 1).map_or(60, |q| q.position.saturating_sub(1));
                if let Bar(kind) = self.shape {
                    if lo <= hi {
                        p[i].position = x.clamp(lo, hi);
                    }
                    let value = match kind {
                        Whammy::Dip | Whammy::Dive | Whammy::ReleaseUp => y.clamp(-24, 0),
                        _ => y.clamp(0, 12),
                    };
                    // GPIF stores one height for both shoulders of a plateau.
                    if p.len() == 4 && (i == 1 || i == 2) && p[1].value == p[2].value {
                        p[1].value = value;
                        p[2].value = value;
                    } else {
                        p[i].value = value;
                    }
                    return;
                }
                let y = y.clamp(0, 12);
                if lo <= hi && (i != 0 || matches!(self.shape, BendUp | Release)) {
                    p[i].position = x.clamp(lo, hi);
                }
                let last = p.len() - 1;
                match self.shape {
                    BendRelease if i > 0 && i < last => {
                        // Both shoulders of the plateau share a single pitch in GPIF.
                        let peak = y
                            .max(p[0].value.max(p[last].value).saturating_add(1))
                            .min(12);
                        for q in &mut p[1..last] {
                            q.value = peak;
                        }
                    }
                    BendRelease if i == last => {
                        p[i].value = y.min(p[1].value.saturating_sub(1).max(0))
                    }
                    PrebendRelease if i == 0 => {
                        p[0].value = y.max(p[last].value.saturating_add(1)).min(12)
                    }
                    PrebendBend if i == 0 => {
                        p[0].value = y.clamp(1, p[last].value.saturating_sub(1).max(1))
                    }
                    Release | PrebendRelease if i == last => {
                        p[i].value = y.min(p[0].value.saturating_sub(1).max(0))
                    }
                    BendUp | PrebendBend if i == last => {
                        p[i].value = y.max(p[0].value.saturating_add(1)).min(12)
                    }
                    _ => {}
                }
            }
        }
    }

    pub fn commit(&self, app: &mut App, remove: bool) {
        if self.is_bar() {
            app.edit_beats(|beat| {
                if !beat.notes.is_empty() {
                    beat.effects.tremolo_bar = (!remove).then(|| Bend {
                        points: self.points.clone(),
                    });
                }
            });
            return;
        }
        let n = self.selection;
        let mut beat = app.doc.beat(n).clone();
        let Some(note) = beat.notes.iter_mut().find(|q| q.string == n.string) else {
            return;
        };
        note.effects.bend = (!remove).then(|| {
            let mut points = self.points.clone();
            if points.len() == 2 && points[0].position > 0 {
                points.insert(0, point(0, points[0].value));
            }
            Bend { points }
        });
        if beat != *app.doc.beat(n) {
            app.edit(Change::Note(n, Box::new(beat)));
        }
    }
}
