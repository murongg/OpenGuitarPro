//! Sustain belongs to a track, so moving a note between voices never moves the pedal.
use crate::{App, Change, Selection};
use cecilia_core::PedalMark;

type Position = (usize, u32);

pub struct Target {
    start: Position,
    end: Position,
    pub remove: bool,
    down: bool,
}

impl Target {
    pub fn tip(&self) -> &'static str {
        if self.remove {
            "Remove pedal"
        } else if self.start != self.end {
            "Hold pedal for selection"
        } else if self.down {
            "Pedal down"
        } else {
            "Pedal up"
        }
    }
}

impl App {
    fn pedal_position(&self, n: Selection, after: bool) -> Option<Position> {
        let at = self.doc.location(n.beat)?;
        let beat = self.doc.beat(n);
        let tick = at.tick + if after { beat.ticks() } else { 0 };
        let length = self.doc.score.played_ticks(at.bar);
        if beat.empty || tick > length || (!after && tick == length) {
            return None;
        }
        Some((at.bar, PedalMark::position(tick, length)))
    }

    pub fn pedal_target(&self) -> Option<Target> {
        let (a, b) = self.selected_span()?;
        if self.playing || self.drums() || !self.doc.editable(a) {
            return None;
        }
        let start = self.pedal_position(a, false)?;
        let end = if self.range_anchor.is_some() {
            self.pedal_position(b, true)?
        } else {
            start
        };
        let bars = &self.doc.score.tracks[self.doc.track].bars;
        let at = |(i, pos): Position| bars[i].pedal.iter().find(|p| p.position == pos);
        let remove = if start == end {
            at(start).is_some()
        } else {
            at(start).is_some_and(|p| p.down) && at(end).is_some_and(|p| !p.down)
        };
        let down = start != end
            || (0..=start.0)
                .rev()
                .find_map(|i| bars[i].pedal.iter().rev().find(|p| (i, p.position) < start))
                .is_none_or(|p| !p.down);
        Some(Target {
            start,
            end,
            remove,
            down,
        })
    }

    pub fn toggle_pedal(&mut self) {
        let Some(target) = self.pedal_target() else {
            return;
        };
        let track = self.doc.track;
        let bars = &self.doc.score.tracks[track].bars;
        let mut changes = Vec::new();
        let Target {
            start,
            end,
            remove,
            down,
        } = target;
        for (i, bar) in bars.iter().enumerate().take(end.0 + 1).skip(start.0) {
            let mut marks = bar.pedal.clone();
            // Boundaries are inclusive so replacing a pattern cannot leave conflicting events.
            marks.retain(|p| !(start..=end).contains(&(i, p.position)));
            if !remove {
                if i == start.0 {
                    marks.push(PedalMark {
                        position: start.1,
                        down,
                        visible: true,
                    });
                }
                if start != end && i == end.0 {
                    marks.push(PedalMark {
                        position: end.1,
                        down: false,
                        visible: true,
                    });
                }
                marks.sort_by_key(|p| p.position);
            }
            if marks != bar.pedal {
                changes.push((i, marks));
            }
        }
        self.edit(Change::Pedal(track, changes));
    }
}
