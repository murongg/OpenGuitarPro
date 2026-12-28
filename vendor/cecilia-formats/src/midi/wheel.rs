//! Convert channel-wide MIDI pitch into the few control points editable in GP.
use super::{Bend, BendPoint, RawNote};

#[derive(Default)]
pub(super) struct Wheel {
    rpn: [Option<u8>; 2],
    semitones: Option<u8>,
    cents: u8,
    position: i16,
    changes: Vec<(u64, i32)>,
}

impl Wheel {
    pub fn event(&mut self, tick: u64, status: u8, a: u8, b: u8) {
        match (status, a) {
            (0xe0, _) => self.position = (i16::from(b) << 7) + i16::from(a) - 8192,
            (0xb0, 101) => {
                self.rpn[0] = Some(b);
                return;
            }
            (0xb0, 100) => {
                self.rpn[1] = Some(b);
                return;
            }
            (0xb0, 98 | 99) => {
                self.rpn = [None; 2];
                return;
            }
            (0xb0, 6) if self.rpn == [Some(0); 2] => self.semitones = Some(b),
            (0xb0, 38) if self.rpn == [Some(0); 2] => self.cents = b,
            (0xb0, 121) => {
                self.rpn = [None; 2];
                self.position = 0;
            }
            _ => return,
        }
        // Keep full resolution until after locating the peak to avoid shortening ramps.
        let range = 100 * i32::from(self.semitones.unwrap_or(2)) + i32::from(self.cents);
        let value = i32::from(self.position) * range;
        if self.changes.last().is_some_and(|p| p.0 == tick) {
            self.changes.pop();
        }
        if self.changes.last().map_or(0, |p| p.1) != value {
            self.changes.push((tick, value));
        }
    }

    fn at(&self, tick: u64) -> i32 {
        let i = self.changes.partition_point(|p| p.0 <= tick);
        self.changes[..i].last().map_or(0, |p| p.1)
    }

    pub fn curve(&self, note: &RawNote, from: u64, to: u64, span: u64) -> Option<Bend> {
        if self.changes.is_empty() || from >= span {
            return None;
        }
        let raw = |offset: u64| {
            note.start
                + (u128::from(offset) * u128::from(note.end - note.start) / u128::from(span)) as u64
        };
        let start = raw(from);
        // A reset at note-off belongs to the next attack. A tie shares its boundary value.
        let stop = raw(to.min(span));
        let end = stop.min(note.end - 1);
        let slice = &self.changes[self.changes.partition_point(|p| p.0 <= start)..];
        let origin = self.at(start);
        if origin == 0 && slice.first().is_none_or(|p| p.0 > end) {
            return None;
        }
        let time = |i: usize| (start + ((stop - start) * i as u64 + 30) / 60).min(end);
        let values: [i32; 61] = std::array::from_fn(|i| self.at(time(i)));
        let qt = |v: i32| (v as f64 / (8192. * 50.)).round() as i16;
        let min = *values.iter().min()?;
        let max = *values.iter().max()?;
        let low = qt(min);
        let high = qt(max);
        // The editor supports one rise or dip with optional plateau, in quarter tones.
        if low < -24 || high > 12 || (low < 0 && high > 0) || (low == 0 && high == 0) {
            return None;
        }
        let point = |pos: usize| BendPoint {
            position: pos as u8,
            value: qt(values[pos]),
            vibrato: false,
        };
        // The first wheel change comes one sampling interval after a ramp starts.
        // Infer both the initial delay and any hold at the turning point this way.
        let ramp_start = |at: usize| {
            let t = time(at);
            match &slice[slice.partition_point(|p| p.0 <= t)..] {
                [(a, _), (b, _), ..] if *b <= end && end > start => {
                    let delay = (a - start).saturating_sub(b - a);
                    ((delay * 60 + (stop - start) / 2) / (stop - start)) as usize
                }
                _ => at,
            }
        };
        let mut points = vec![point(0)];
        let extreme = if low < 0 { min } else { max };
        let peak = qt(extreme);
        let first = values.iter().position(|v| *v == extreme)?;
        let last = values.iter().rposition(|v| *v == extreme)?;
        let end_value = qt(values[60]);
        if peak != points[0].value && peak != end_value {
            points.push(point(first));
            if last > first && values[first..=last].iter().all(|&v| qt(v) == peak) {
                let shoulder = ramp_start(last).min(last);
                if shoulder > first {
                    points.push(point(shoulder));
                }
            }
            points.push(point(60));
        } else if end_value == points[0].value {
            points.push(point(60));
        } else {
            let begin = ramp_start(0);
            let finish = values.iter().rposition(|&v| v != values[60])? + 1;
            if begin > 0 && begin < finish && low >= 0 {
                points.push(point(begin));
            }
            points.push(point(finish));
        }
        Some(Bend { points })
    }
}
