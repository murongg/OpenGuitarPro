use super::*;
use crate::design::{Action as Edit, Target};
use cecilia_core::design::AUTO_WIDTH;
use cecilia_engrave::SystemInfo;

const BLUE: Color = Color::from_rgb8(44, 118, 210);
const RED: Color = Color::from_rgb8(208, 71, 57);
const MUTED: Color = Color::from_rgb8(155, 166, 183);

#[derive(Clone, Copy)]
pub(super) struct Drag {
    target: Target,
    click: Option<Selection>,
    origin: f64,
    x: f64,
    start: f64,
}

fn controls(s: &SystemInfo) -> [(f64, Edit); 3] {
    [
        (15., Edit::Count(s.first_bar, false)),
        (37., Edit::Count(s.first_bar, true)),
        (59., Edit::ClearRow(s.first_bar)),
    ]
}

fn ruler_y(s: &SystemInfo) -> f64 {
    (s.top - 27.).max(11.)
}

impl Sheet<'_> {
    fn ruler_hit(&self, p: kurbo::Point) -> Option<Edit> {
        let layout = &self.doc.layout;
        for s in layout
            .systems
            .iter()
            .filter(|s| s.page == self.page && (p.y - ruler_y(s)).abs() <= 10.)
        {
            for (x, cmd) in controls(s) {
                if (p.x - x).abs() <= 10. {
                    return Some(cmd);
                }
            }
            for i in s.range().take(s.bars - 1) {
                if (p.x - layout.bars[i].2).abs() <= 9. {
                    return Some(Edit::Drag(Target::Boundary(i), 0.));
                }
            }
        }
        None
    }

    fn design_point(&self, bounds: Rectangle, at: Point) -> kurbo::Point {
        let (offset, k) = self.transform(bounds.size());
        let p = at - bounds.position() - offset;
        kurbo::Point::new((p.x / k) as f64, (p.y / k) as f64)
    }

    pub(super) fn press_design(
        &self,
        state: &mut SelectionGesture,
        bounds: Rectangle,
        at: Point,
    ) -> Option<Action<Msg>> {
        let p = self.design_point(bounds, at);
        let layout = &self.doc.layout;
        let (target, origin, click) = match self.ruler_hit(p) {
            Some(Edit::Drag(Target::Boundary(i), _)) => {
                (Target::Boundary(i), layout.bars[i].2, None)
            }
            Some(cmd) => return Some(Action::publish(Msg::Design(cmd)).and_capture()),
            None => {
                let n = self.doc.pick(self.page, p)?;
                let head = layout.beats.get(&n.beat)?.head;
                if (head - p.x).abs() > 10.
                    || self.doc.score.tracks[n.beat.track].bars[n.beat.bar].voices[n.beat.voice]
                        .is_empty()
                {
                    return None;
                }
                (Target::Beat(n.beat), head, Some(n))
            }
        };
        state.design = Some(Drag {
            target,
            click,
            origin,
            start: p.x,
            x: origin,
        });
        Some(Action::request_redraw().and_capture())
    }

    pub(super) fn guide(&self, drag: &mut Drag, bounds: Rectangle, at: Point) {
        let mut x = drag.origin + self.design_point(bounds, at).x - drag.start;
        if let Target::Boundary(bar) = drag.target {
            let layout = &self.doc.layout;
            // A neighbouring system's barline acts as a magnetic guide on the same page.
            if let Some(snap) = layout
                .systems
                .iter()
                .filter(|s| s.page == self.page && !s.range().contains(&bar))
                .flat_map(|s| s.range().take(s.bars - 1))
                .map(|i| layout.bars[i].2)
                .filter(|v| (x - v).abs() < 4.)
                .min_by(|a, b| (a - x).abs().total_cmp(&(b - x).abs()))
            {
                x = snap;
            }
        }
        drag.x = x;
    }

    pub(super) fn design_cursor(
        &self,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<mouse::Interaction> {
        let p = self.design_point(bounds, cursor.position()?);
        Some(match self.ruler_hit(p)? {
            Edit::Drag(..) => mouse::Interaction::ResizingHorizontally,
            _ => mouse::Interaction::Pointer,
        })
    }

    pub(super) fn draw_rulers(&self, frame: &mut Frame, drag: Option<Drag>) {
        let layout = &self.doc.layout;
        let d = &self.doc.score.design;
        for s in layout.systems.iter().filter(|s| s.page == self.page) {
            let y = ruler_y(s) as f32;
            for (x, action) in controls(s) {
                let x = x as f32;
                let active = match action {
                    Edit::Count(_, true) => s.range().end < layout.bars.len() && s.bars < 64,
                    Edit::Count(_, false) => s.bars > 1,
                    _ => {
                        d.line_start(s.first_bar).is_some()
                            || d.bar_widths.iter().any(|b| s.range().contains(&b.bar))
                            || d.beat_offsets.iter().any(|b| s.range().contains(&b.bar))
                    }
                };
                let color = if active { BLUE } else { MUTED };
                frame.fill(&Path::circle(Point::new(x, y), 9.), color);
                let icon = Path::new(|b| {
                    if matches!(action, Edit::ClearRow(_)) {
                        b.move_to(Point::new(x - 3., y - 3.));
                        b.line_to(Point::new(x + 3., y + 3.));
                        b.move_to(Point::new(x - 3., y + 3.));
                        b.line_to(Point::new(x + 3., y - 3.));
                    } else {
                        b.move_to(Point::new(x - 4., y));
                        b.line_to(Point::new(x + 4., y));
                        if matches!(action, Edit::Count(_, true)) {
                            b.move_to(Point::new(x, y - 4.));
                            b.line_to(Point::new(x, y + 4.));
                        }
                    }
                });
                frame.stroke(
                    &icon,
                    Stroke::default().with_width(1.6).with_color(Color::WHITE),
                );
            }
            let left = s.x0.max(72.) as f32;
            frame.fill_rectangle(
                Point::new(left, y),
                Size::new((s.x1 as f32 - left).max(0.), 1.),
                MUTED,
            );
            for i in s.range().take(s.bars - 1) {
                let x = layout.bars[i].2 as f32;
                let color = if d.width(i) != AUTO_WIDTH || d.width(i + 1) != AUTO_WIDTH {
                    RED
                } else {
                    BLUE
                };
                frame.fill(
                    &Path::new(|b| {
                        b.move_to(Point::new(x - 7., y - 6.));
                        b.line_to(Point::new(x + 7., y - 6.));
                        b.line_to(Point::new(x, y + 5.));
                        b.close();
                    }),
                    color,
                );
            }
        }
        if let Some(drag) = drag {
            frame.fill_rectangle(
                Point::new(drag.x as f32 - 1., 0.),
                Size::new(2., layout.pages[self.page].height as f32),
                Color::from_rgb8(245, 181, 15),
            );
        }
    }
}

impl Drag {
    pub(super) fn finish(self) -> Msg {
        let dx = self.x - self.origin;
        if dx.abs() < 1.5
            && let Some(note) = self.click
        {
            return Msg::Pick(note);
        }
        Msg::Design(Edit::Drag(self.target, dx))
    }
}
