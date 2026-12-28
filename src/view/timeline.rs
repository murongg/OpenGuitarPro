use super::*;
use crate::timeline::{Action as Edit, Origin};
use iced::{
    Point, Rectangle, Renderer, Size,
    advanced::mouse,
    time::{Duration, Instant},
    widget::{
        Action,
        canvas::{self, Event, Frame, Geometry},
    },
};

pub fn left(w: f32) -> f32 {
    (w * 0.376).clamp(333., 547.)
}
pub fn capacity(w: f32) -> usize {
    (((w - left(w)) / 24.) as usize).max(1)
}

pub struct Timeline<'a> {
    pub app: &'a App,
    pub left: f32,
    pub start: usize,
    pub end: usize,
    pub scroll: f32,
}

struct RangeDrag {
    track: usize,
    from: Origin,
    last: usize,
    pressed_x: f32,
    moved: bool,
    next: Option<Instant>,
    ruler: bool,
}

enum Drag {
    Bars(RangeDrag),
    Thumb(f32),
    Height(f32),
}

#[derive(Default)]
pub struct Gesture {
    position: Option<Point>,
    alt: bool,
    drag: Option<Drag>,
    click: Option<mouse::Click>,
}

fn publish(edit: Edit) -> Action<Msg> {
    Action::publish(Msg::Timeline(edit)).and_capture()
}

impl Timeline<'_> {
    fn length(&self) -> usize {
        self.app.doc.score.master_bars.len()
    }
    fn stride(&self, width: f32) -> f32 {
        (width - self.left + 1.) / (self.end - self.start) as f32
    }
    fn bar(&self, x: f32, width: f32) -> usize {
        (self.start + ((x - self.left) / self.stride(width)) as usize).min(self.end - 1)
    }
    fn thumb(&self, size: Size) -> Option<Rectangle> {
        let visible = self.end - self.start;
        if visible == self.length() {
            return None;
        }
        let width = size.width - self.left;
        let w = (width * visible as f32 / self.length() as f32).max(28.);
        let x = self.left + (width - w) * self.start as f32 / (self.length() - visible) as f32;
        Some(Rectangle {
            x,
            y: size.height - 6.,
            width: w,
            height: 6.,
        })
    }
    fn slide(&self, size: Size, x: f32) -> Option<Action<Msg>> {
        let width = self.thumb(size)?.width;
        let fraction = ((x - self.left) / (size.width - self.left - width)).clamp(0., 1.);
        Some(publish(Edit::Scroll(
            (fraction * (self.length() - (self.end - self.start)) as f32).round() as usize,
        )))
    }

    fn edges(&self, width: f32) -> Option<[f32; 2]> {
        let (start, end) = self.app.selection_ticks()?;
        Some([start, end].map(|loc| {
            let ticks = self.app.doc.score.played_ticks(loc.bar).max(1);
            let tick = loc.tick.min(ticks) as f32 / ticks as f32;
            self.left + (loc.bar as f32 - self.start as f32 + tick) * self.stride(width)
        }))
    }
    fn handle(&self, size: Size, p: Point) -> Option<(Origin, usize)> {
        if self.app.detached_range.is_some() || !(18.0..=35.).contains(&p.y) {
            return None;
        }
        let [l, r] = self.edges(size.width)?;
        let (first, last) = self.app.playback_span()?;
        let dl = (p.x - l).abs();
        let dr = (p.x - r).abs();
        if dl.min(dr) > 5. {
            return None;
        }
        if dl < dr {
            Some((Origin::End(last), first.beat.bar))
        } else {
            Some((Origin::Start(first), last.beat.bar))
        }
    }

    fn select(&self, drag: &mut RangeDrag, to: usize, start: usize) -> Action<Msg> {
        drag.last = to;
        drag.moved = true;
        publish(Edit::Select {
            start,
            track: drag.track,
            from: drag.from,
            to,
        })
    }

    fn wheel(
        &self,
        delta: mouse::ScrollDelta,
        alt: bool,
        p: Point,
        size: Size,
    ) -> Option<Action<Msg>> {
        let (x, y, unit) = match delta {
            mouse::ScrollDelta::Lines { x, y } => (x, y, 1.),
            mouse::ScrollDelta::Pixels { x, y } => (x, y, self.stride(size.width)),
        };
        let horizontal = x.abs() > y.abs();
        let across =
            horizontal || alt || (p.x >= self.left && (p.y < 24. || p.y >= size.height - 24.));
        let visible = self.end - self.start;
        if across && visible < self.length() {
            let by = if horizontal { -x } else { -y } / unit;
            return Some(publish(Edit::Pan {
                start: self.start,
                capacity: visible,
                by,
            }));
        }
        if self.app.playing && !self.app.timeline.manual() {
            // Vertical wheel events still belong to the track scroller below this canvas.
            return Some(Action::publish(Msg::Timeline(Edit::Scroll(self.start))));
        }
        None
    }
}

impl canvas::Program<Msg> for Timeline<'_> {
    type State = Gesture;
    fn update(
        &self,
        state: &mut Gesture,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Msg>> {
        use mouse::Event::*;
        let size = bounds.size();
        let local = |p: Point| Point::new(p.x - bounds.x, p.y - bounds.y);
        match event {
            Event::Keyboard(iced::keyboard::Event::ModifiersChanged(m)) => state.alt = m.alt(),
            Event::Mouse(WheelScrolled { delta }) if state.drag.is_none() => {
                return self.wheel(*delta, state.alt, cursor.position_in(bounds)?, size);
            }
            Event::Mouse(ButtonPressed(mouse::Button::Left)) => {
                // During a batch the cursor argument already points at the end of the drag.
                let pos = state.position.or(cursor.position())?;
                if !bounds.contains(pos) {
                    return None;
                }
                let p = local(pos);
                if p.y < 5. {
                    let click = mouse::Click::new(pos, mouse::Button::Left, state.click);
                    state.click = Some(click);
                    if click.kind() == mouse::click::Kind::Double {
                        return Some(publish(Edit::Height(None)));
                    }
                    state.drag = Some(Drag::Height(pos.y + size.height - 48.));
                    return Some(Action::capture());
                }
                if p.x < self.left {
                    return None;
                }
                if let Some(thumb) = self.thumb(size)
                    && p.y >= thumb.y
                {
                    let dx = if thumb.contains(p) {
                        p.x - thumb.x
                    } else {
                        thumb.width / 2.
                    };
                    state.drag = Some(Drag::Thumb(dx));
                    return self.slide(size, p.x - dx);
                }
                if p.y >= size.height - 24. {
                    return None;
                }
                let bar = self.bar(p.x, size.width);
                let (from, last) = self.handle(size, p).unwrap_or((Origin::Bar(bar), bar));
                let mut track = self.app.doc.track;
                if matches!(from, Origin::Bar(_)) && p.y >= 24. {
                    // Leave the vertical scrollbar interactive.
                    if p.x >= size.width - 6.
                        && self.app.doc.score.tracks.len() as f32 * 25. > size.height - 48.
                    {
                        return None;
                    }
                    track = ((p.y - 24. + self.scroll) / 25.) as usize;
                    let t = self.app.doc.score.tracks.get(track)?;
                    if !crate::tracks::editable(t) {
                        return None;
                    }
                }
                if matches!(from, Origin::Bar(_)) {
                    let click = mouse::Click::new(pos, mouse::Button::Left, state.click);
                    state.click = Some(click);
                    if click.kind() == mouse::click::Kind::Triple {
                        state.click = None;
                        return Some(publish(Edit::Select {
                            start: self.start,
                            track,
                            from: Origin::Bar(self.length() - 1),
                            to: 0,
                        }));
                    }
                }
                state.drag = Some(Drag::Bars(RangeDrag {
                    track,
                    from,
                    last,
                    pressed_x: p.x,
                    moved: false,
                    next: None,
                    ruler: p.y < 24.,
                }));
                return Some(Action::capture());
            }
            Event::Mouse(CursorMoved { position }) => {
                state.position = Some(*position);
                let p = local(*position);
                match state.drag.as_mut()? {
                    Drag::Height(base) => {
                        return Some(publish(Edit::Height(Some(*base - position.y))));
                    }
                    Drag::Thumb(dx) => return self.slide(size, p.x - *dx),
                    Drag::Bars(drag) => {
                        let to = self.bar(p.x, size.width);
                        if to != drag.last
                            || (!drag.moved
                                && (p.x - drag.pressed_x).abs() >= 4.
                                && matches!(drag.from, Origin::Bar(_)))
                        {
                            state.click = None;
                            return Some(self.select(drag, to, self.start));
                        }
                        return Some(Action::request_redraw().and_capture());
                    }
                }
            }
            Event::Window(iced::window::Event::RedrawRequested(now)) => {
                let Drag::Bars(drag) = state.drag.as_mut()? else {
                    return None;
                };
                let x = local(state.position?).x;
                let right = x >= size.width - 9. && self.end < self.length();
                let left = x <= self.left + 9. && self.start > 0;
                if !(right || left) || !drag.moved {
                    drag.next = None;
                    return None;
                }
                // Start the dwell on entry to the edge, independent of how long the drag took.
                let next = drag.next.get_or_insert(*now + Duration::from_millis(140));
                if *now < *next {
                    return Some(Action::request_redraw_at(*next));
                }
                *next = *now + Duration::from_millis(85);
                return Some(if right {
                    self.select(drag, self.end, self.start + 1)
                } else {
                    self.select(drag, self.start - 1, self.start - 1)
                });
            }
            Event::Mouse(ButtonReleased(mouse::Button::Left)) => {
                let drag = state.drag.take()?;
                state.position = None;
                if let Drag::Bars(d) = drag
                    && !d.moved
                    && matches!(d.from, Origin::Bar(_))
                {
                    return Some(publish(Edit::Locate {
                        track: (!d.ruler).then_some(d.track),
                        bar: d.last,
                        start: self.start,
                    }));
                }
                return Some(Action::capture());
            }
            Event::Window(iced::window::Event::Unfocused) | Event::Mouse(CursorLeft) => {
                *state = Gesture::default()
            }
            _ => {}
        }
        None
    }

    fn mouse_interaction(&self, s: &Gesture, b: Rectangle, c: mouse::Cursor) -> mouse::Interaction {
        use mouse::Interaction::*;
        if matches!(s.drag, Some(Drag::Height(_))) {
            return ResizingVertically;
        }
        let Some(p) = c.position_in(b) else {
            return mouse::Interaction::None;
        };
        if p.y < 5. {
            return ResizingVertically;
        }
        if self.handle(b.size(), p).is_some() {
            return ResizingHorizontally;
        }
        if self.thumb(b.size()).is_some_and(|t| t.contains(p)) {
            return Grab;
        }
        mouse::Interaction::None
    }
    fn draw(
        &self,
        _: &Gesture,
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let ui = colors(theme);
        let size = bounds.size();
        let mut frame = Frame::new(renderer, size);
        let bottom = size.height - 24.;
        if let Some([l, r]) = self.edges(size.width) {
            let left = l.clamp(self.left, size.width);
            let width = (r.min(size.width) - left).max(0.);
            frame.fill_rectangle(
                Point::new(left, 20.),
                Size::new(width, bottom - 20.),
                ui.accent.scale_alpha(0.23),
            );
            frame.fill_rectangle(Point::new(left, 20.), Size::new(width, 3.), ui.accent);
            if self.app.detached_range.is_none() {
                for x in [l, r]
                    .into_iter()
                    .filter(|x| *x >= self.left && *x <= size.width + 1.)
                {
                    let x = x.clamp(self.left + 3., size.width - 3.);
                    frame.fill_rectangle(Point::new(x - 3., 18.), Size::new(6., 16.), ui.active);
                    frame.fill_rectangle(Point::new(x - 1., 21.), Size::new(2., 10.), ui.selected);
                }
            }
        }
        if (self.app.playing || self.app.listening.is_some())
            && let Some(loc) = self.app.doc.sequence.location_at(self.app.display_time())
            && (self.start..self.end).contains(&loc.bar)
        {
            let f = loc.tick as f32 / self.app.doc.score.played_ticks(loc.bar).max(1) as f32;
            let x = self.left + (loc.bar as f32 - self.start as f32 + f) * self.stride(size.width);
            frame.fill_rectangle(Point::new(x - 1.5, 0.), Size::new(3., bottom), ui.black);
            frame.fill_rectangle(Point::new(x - 0.75, 0.), Size::new(1.5, bottom), ui.white);
        }
        if let Some(t) = self.thumb(size) {
            frame.fill_rectangle(
                Point::new(self.left, t.y),
                Size::new(size.width - self.left, 6.),
                ui.black,
            );
            frame.fill_rectangle(Point::new(t.x, t.y + 1.), Size::new(t.width, 4.), ui.tab);
        }
        frame.fill_rectangle(
            Point::new(self.left / 2. - 19., 0.),
            Size::new(38., 2.),
            ui.btn,
        );
        vec![frame.into_geometry()]
    }
}

// Observe manual input without swallowing scrolling or responding to our own reveal operations.
pub struct WatchScore<'a>(pub &'a App, pub f32);

impl canvas::Program<Msg> for WatchScore<'_> {
    type State = bool;
    fn update(
        &self,
        zoom: &mut bool,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Msg>> {
        self.0.score_bounds.set(bounds);
        // The overlay sees the same cursor as each page, before Scrollable adds its offset.
        if matches!(event, Event::Mouse(_)) {
            self.0.viewport_cursor.set(cursor.position());
        }
        match event {
            Event::Keyboard(iced::keyboard::Event::ModifiersChanged(m)) => {
                *zoom = m.command() || m.control()
            }
            Event::Window(iced::window::Event::Unfocused) => *zoom = false,
            // Capture before the page, header and nested scroll areas can consume the wheel.
            Event::Mouse(mouse::Event::WheelScrolled { delta })
                if *zoom && cursor.is_over(bounds) =>
            {
                let msg = match *delta {
                    mouse::ScrollDelta::Lines { y, .. } if y != 0. => Msg::ZoomStep(y > 0.),
                    mouse::ScrollDelta::Pixels { y, .. } if y != 0. => {
                        Msg::Magnify(cursor.position()?, y / 400.)
                    }
                    _ => return None,
                };
                return Some(Action::publish(msg).and_capture());
            }
            Event::Mouse(mouse::Event::WheelScrolled { .. })
                if cursor.is_over(bounds) && self.0.playing && !self.0.timeline.manual() =>
            {
                return Some(Action::publish(Msg::Timeline(Edit::Scroll(
                    self.0.timeline_range(capacity(self.1)).start,
                ))));
            }
            _ => {}
        }
        None
    }
    fn draw(
        &self,
        _: &bool,
        _: &Renderer,
        _: &Theme,
        _: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        vec![]
    }
}
