use crate::{App, Change, document::ScoreView};
use cecilia_core::design::DesignOverrides;
use cecilia_engrave::{SystemInfo, display::BeatRef};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Target {
    Boundary(usize),
    Beat(BeatRef),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    Toggle,
    Break(usize),
    Count(usize, bool),
    ClearRow(usize),
    Reset,
    Drag(Target, f64),
}

impl App {
    pub fn design(&mut self, action: Action) {
        use Action::*;
        if action == Toggle {
            self.design_mode ^= true;
            if self.design_mode && !self.doc.view.uses_design() {
                self.doc.view = ScoreView::Page;
                self.relayout();
            }
            return;
        }
        let mut d = self.doc.score.design.clone();
        let total = self.doc.score.master_bars.len();
        match action {
            Reset => d = DesignOverrides::default(),
            _ if !self.doc.view.uses_design() => return,
            Break(bar) if bar > 0 && bar < total => {
                d.set_line_start(bar, d.line_start(bar).is_none().then_some(None));
            }
            Count(first, add) => {
                let Some(s) = self.system(first) else { return };
                if add && (s.range().end >= total || s.bars >= 64) || !add && s.bars == 1 {
                    return;
                }
                let end = s.range().end;
                // Moving a boundary must also consume the next explicit start in imported layouts.
                if let Some(next) = d.line_start(end) {
                    if !add && next.count == Some(64) {
                        return;
                    }
                    d.set_line_start(end, None);
                    if !add {
                        d.set_line_start(end - 1, Some(next.count.map(|n| n + 1)));
                    } else if end + 1 < total && next.count != Some(1) {
                        d.set_line_start(end + 1, Some(next.count.map(|n| n - 1)));
                    }
                }
                let count = if add { s.bars + 1 } else { s.bars - 1 };
                d.set_line_start(first, Some(Some(count as u32)));
            }
            ClearRow(first) => {
                let Some(s) = self.system(first) else { return };
                d.bar_widths.retain(|w| !s.range().contains(&w.bar));
                d.beat_offsets.retain(|o| !s.range().contains(&o.bar));
                d.line_starts.retain(|l| !s.range().contains(&l.bar));
            }
            Drag(target, dx) if self.design_mode && dx.is_finite() && dx.abs() > 0.1 => {
                self.move_design(&mut d, target, dx);
            }
            _ => return,
        }
        if d != self.doc.score.design {
            self.edit(Change::Design(d));
        }
    }

    fn system(&self, first: usize) -> Option<&SystemInfo> {
        self.doc
            .layout
            .systems
            .iter()
            .find(|s| s.first_bar == first)
    }

    fn move_design(&self, d: &mut DesignOverrides, target: Target, dx: f64) {
        let layout = &self.doc.layout;
        match target {
            Target::Boundary(bar) => {
                let Some(s) = layout.systems.iter().find(|s| s.range().contains(&bar)) else {
                    return;
                };
                let widths = s
                    .range()
                    .map(|b| layout.bars[b].2 - layout.bars[b].1)
                    .collect::<Vec<_>>();
                let Some(weights) =
                    s.drag_barline(&widths, &layout.natural[s.range()], bar - s.first_bar, dx)
                else {
                    return;
                };
                // On a short exercise the engraver widened the other bars for note entry too.
                for i in s.range() {
                    d.set_width(i, weights[i - s.first_bar]);
                }
            }
            Target::Beat(id) => {
                let Some(pos) = layout.beats.get(&id) else {
                    return;
                };
                let sp = self.doc.staff_space();
                let (_, left, right) = layout.bars[id.bar];
                let head = |beat| layout.beats.get(&BeatRef { beat, ..id }).map(|p| p.head);
                let min = id.beat.checked_sub(1).and_then(head).unwrap_or(left) + 1.4 * sp;
                let max = head(id.beat + 1).unwrap_or(right) - 1.4 * sp;
                // Dense passages may already be closer than the margin. Never move past a neighbour.
                let delta = dx.clamp((min - pos.head).min(0.), (max - pos.head).max(0.));
                let old = d.offset(id.track, id.bar, id.voice, id.beat);
                let value = old + (delta * 10. / sp).round() as i32;
                d.set_offset(id.track, id.bar, id.voice, id.beat, value.clamp(-256, 256));
            }
        }
    }
}
