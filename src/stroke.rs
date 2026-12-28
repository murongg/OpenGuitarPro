//! Guitar Pro uses separate brush and arpeggio timing properties for the same gesture.
use crate::App;
use cecilia_core::{Beat, DurationValue, Score, Stroke, StrokeDirection as Dir, StrokeTiming};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gesture {
    pub direction: Dir,
    pub arpeggio: bool,
}

impl Gesture {
    pub const fn new(down: bool, arpeggio: bool) -> Self {
        Self {
            direction: if down { Dir::Down } else { Dir::Up },
            arpeggio,
        }
    }

    pub fn title(self) -> &'static str {
        match (self.arpeggio, self.direction) {
            (false, Dir::Down) => "Brush down",
            (false, _) => "Brush up",
            (true, Dir::Down) => "Arpeggio down",
            (true, _) => "Arpeggio up",
        }
    }
}

pub struct Editor {
    pub gesture: Gesture,
    pub limit: u32,
    pub ticks: u32,
    pub start: u8,
    pub existing: bool,
}

pub fn picking(economy: bool, start_up: bool) -> impl FnMut(&mut Beat) {
    let mut previous = None;
    let mut up = start_up;
    move |beat| {
        let mut strings = beat.notes.iter().filter(|n| !n.tie).map(|n| n.string);
        let Some(first) = strings.next() else { return };
        let (high, low) = strings.fold((first, first), |(h, l), s| (h.min(s), l.max(s)));
        if economy && let Some((prev_high, prev_low)) = previous {
            // String 0 is the treble edge. Overlapping chords alternate in place.
            if low < prev_high {
                up = false;
            } else if high > prev_low {
                up = true;
            }
        }
        beat.effects.pick_stroke = if up { Dir::Up } else { Dir::Down };
        previous = Some((high, low));
        up = !up;
    }
}

pub fn current(b: &Beat) -> Option<(Gesture, StrokeTiming)> {
    let s = b.effects.stroke?;
    Some((
        Gesture {
            direction: s.direction,
            arpeggio: s.arpeggio,
        },
        b.effects.stroke_timing.unwrap_or(StrokeTiming {
            ticks: s.duration.ticks(),
            start: 100,
        }),
    ))
}

pub fn set(b: &mut Beat, value: Option<(Gesture, StrokeTiming)>) {
    b.effects.stroke = value.map(|(g, t)| Stroke {
        direction: g.direction,
        arpeggio: g.arpeggio,
        // GP5 has only an enum. The export check rejects any lossy approximation.
        duration: DurationValue::ALL
            .into_iter()
            .min_by_key(|d| d.ticks().abs_diff(t.ticks))
            .unwrap(),
    });
    b.effects.stroke_timing = value.map(|(_, t)| t);
}

fn limit(b: &Beat) -> u32 {
    // GP8 offers the largest binary preset that fits, even inside tuplets.
    DurationValue::ALL
        .iter()
        .map(|d| d.ticks() / 2)
        .find(|&n| n <= b.ticks() / 2)
        .unwrap_or(30)
        .max(30)
}

impl Editor {
    pub fn new(b: &Beat, gesture: Gesture, last: Option<StrokeTiming>) -> Self {
        let limit = limit(b);
        let previous = current(b).filter(|(g, _)| g.arpeggio == gesture.arpeggio);
        let t = previous.map(|(_, t)| t).or(last).unwrap_or(StrokeTiming {
            ticks: limit,
            start: 100,
        });
        Self {
            gesture,
            limit,
            ticks: t.ticks.min(limit),
            start: t.start,
            existing: previous.is_some(),
        }
    }

    pub fn timing(&self) -> StrokeTiming {
        StrokeTiming {
            ticks: self.ticks,
            start: self.start,
        }
    }
}

impl App {
    pub fn apply_stroke(&mut self, editor: Option<&Editor>) {
        self.edit_beats(|beat| {
            if beat.notes.is_empty() && editor.is_some() {
                return;
            }
            let value = editor.map(|e| {
                let mut t = e.timing();
                t.ticks = t.ticks.min(limit(beat));
                (e.gesture, t)
            });
            if current(beat) != value {
                set(beat, value);
            }
        });
    }
}

pub fn markings(
    score: &Score,
) -> impl Iterator<Item = (usize, usize, usize, usize, Gesture, StrokeTiming)> + '_ {
    score.tracks.iter().enumerate().flat_map(|(t, track)| {
        track.bars.iter().enumerate().flat_map(move |(i, bar)| {
            bar.voices.iter().enumerate().flat_map(move |(v, voice)| {
                voice
                    .beats
                    .iter()
                    .filter(|b| !b.empty)
                    .enumerate()
                    .filter_map(move |(j, b)| {
                        let (g, time) = current(b)?;
                        Some((t, i, v, j, g, time))
                    })
            })
        })
    })
}
