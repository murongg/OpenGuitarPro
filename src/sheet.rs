mod ruler;
mod zoom;
use crate::{App, Msg, document::Selection};
use cecilia_engrave::output::{Paint, outlines};
use iced::advanced::widget::{
    self, Operation,
    operation::{Scrollable, scrollable::AbsoluteOffset},
};
use iced::{
    Color, Point, Rectangle, Renderer, Size, Theme, Vector,
    advanced::mouse,
    widget::{
        Action,
        canvas::{self, Event, Frame, Geometry, Path, Stroke},
    },
};
use kurbo::PathEl;
pub(crate) use zoom::Zoom;

#[cfg(not(target_os = "macos"))]
pub fn native_events() -> iced::Task<Msg> {
    iced::Task::none()
}

// iced_winit 0.14 drops PinchGesture, so forward AppKit's local magnification deltas.
#[cfg(target_os = "macos")]
pub fn native_events() -> iced::Task<Msg> {
    use iced::futures::channel::mpsc;
    use std::sync::OnceLock;
    static SENDER: OnceLock<mpsc::UnboundedSender<Msg>> = OnceLock::new();

    extern "C" fn magnify(x: f64, y: f64, delta: f64) {
        if let Some(sender) = SENDER.get() {
            let _ =
                sender.unbounded_send(Msg::Magnify(Point::new(x as f32, y as f32), delta as f32));
        }
    }
    extern "C" fn open(path: *const std::ffi::c_char) {
        use std::os::unix::ffi::OsStrExt;
        if let Some(sender) = SENDER.get() {
            let msg = if path.is_null() {
                Msg::Close
            } else {
                // AppKit owns fileSystemRepresentation only for this synchronous callback.
                let bytes = unsafe { std::ffi::CStr::from_ptr(path) }.to_bytes();
                Msg::OpenPath(std::ffi::OsStr::from_bytes(bytes).into())
            };
            let _ = sender.unbounded_send(msg);
        }
    }
    unsafe extern "C" {
        fn ogp_watch_pinch(
            callback: extern "C" fn(f64, f64, f64),
            open: extern "C" fn(*const std::ffi::c_char),
        );
    }
    let (sender, receiver) = mpsc::unbounded();
    if SENDER.set(sender).is_err() {
        return iced::Task::none();
    }
    // The app owns a single window and the callback and sender live for its lifetime.
    unsafe { ogp_watch_pinch(magnify, open) };
    iced::Task::stream(receiver)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reveal {
    width: f32,
    focus_y: f32,
    head: f32,
    top: f32,
    bottom: f32,
}

// Scrollable visits its children after its own scroll operation. Measure the actual
// sheet first so title height, grid wrapping and the current sidebar widths are included.
struct LocateSheet {
    target: Reveal,
    bounds: Option<Rectangle>,
}

impl Operation<Msg> for LocateSheet {
    fn traverse(&mut self, apply: &mut dyn FnMut(&mut dyn Operation<Msg>)) {
        apply(self)
    }
    fn container(&mut self, id: Option<&widget::Id>, bounds: Rectangle) {
        if id == Some(&widget::Id::new("active-sheet")) {
            self.bounds = Some(bounds);
        }
    }
    fn finish(&self) -> widget::operation::Outcome<Msg> {
        use widget::operation::Outcome;
        match self.bounds {
            Some(sheet) => Outcome::Chain(Box::new(ScrollSheet {
                target: self.target,
                sheet,
            })),
            None => Outcome::None,
        }
    }
}

struct ScrollSheet {
    target: Reveal,
    sheet: Rectangle,
}

impl Operation<Msg> for ScrollSheet {
    fn traverse(&mut self, apply: &mut dyn FnMut(&mut dyn Operation<Msg>)) {
        apply(self)
    }

    fn scrollable(
        &mut self,
        id: Option<&widget::Id>,
        bounds: Rectangle,
        content: Rectangle,
        offset: Vector,
        state: &mut dyn Scrollable,
    ) {
        if id != Some(&widget::Id::new("parts")) {
            return;
        }
        let scale = self.sheet.width / self.target.width;
        let left = self.sheet.x - content.x;
        let heading = self.sheet.y - content.y;
        let head = left + self.target.head * scale;
        let top = heading + self.target.top * scale;
        // The lower staff's breathing room must stop at this page, even with more pages below.
        let bottom = heading + (self.target.bottom * scale).min(self.sheet.height);
        let x = if self.sheet.width <= bounds.width + 0.5 {
            offset
                .x
                .min(left)
                .max(left + self.sheet.width - bounds.width)
        } else if head < offset.x + 24. || head > offset.x + bounds.width - 24. {
            head - bounds.width * 0.22
        } else {
            offset.x
        };
        let y = if bottom - top > bounds.height {
            heading + self.target.focus_y * scale - bounds.height / 2.
        } else if top < offset.y {
            if bottom <= bounds.height { 0. } else { top }
        } else if bottom > offset.y + bounds.height {
            bottom - bounds.height
        } else {
            offset.y
        };
        state.scroll_to(
            AbsoluteOffset {
                x: x.clamp(0., (content.width - bounds.width).max(0.)),
                y: y.clamp(0., (content.height - bounds.height).max(0.)),
            }
            .into(),
        );
    }
}

fn point(p: kurbo::Point) -> Point {
    Point::new(p.x as f32, p.y as f32)
}

impl App {
    pub fn sheet_target(&self) -> Option<Reveal> {
        if self.playing && self.timeline.manual() {
            return None;
        }
        let id = self.focus_beat()?;
        let layout = &self.doc.layout;
        let beat = layout.beats.get(&id)?;
        // The playback cursor may borrow an onset from another track. Keep the chosen part visible.
        let staff = if id.track != self.doc.track {
            layout
                .beats
                .get(&self.bar_start(id.bar).beat)
                .unwrap_or(beat)
        } else {
            beat
        };
        let sp = self.doc.staff_space() as f32;
        let string = self.selected.map_or(0, |n| self.doc.tab_row(n) as usize);
        let line = self
            .selected
            .filter(|_| self.on_standard() && !self.playing && self.listening.is_none())
            .and_then(|n| {
                let index = self.doc.standard_staff(n.beat.track)?;
                Some(staff.line_y(index, self.staff_line(n))?.0)
            });
        let focus_y = line
            .or_else(|| {
                staff.staves.iter().find_map(|pos| match pos {
                    cecilia_engrave::StaffPos::Strings { ys, .. } => ys.get(string).copied(),
                    _ => None,
                })
            })
            .unwrap_or((staff.top + staff.bottom) / 2.);
        // An unfinished bar's insertion slot shares its previous beat's layout entry.
        let head = self
            .selected
            .filter(|n| !self.playing && self.listening.is_none() && n.beat != id)
            .and_then(|n| self.carets(n).next())
            .map_or(beat.head, |r| r.center().x);
        Some(Reveal {
            width: layout.pages.get(beat.page)?.width as f32,
            focus_y: focus_y as f32,
            head: head as f32,
            top: (staff.top as f32 - 9. * sp).max(0.),
            bottom: staff.bottom as f32 + 6. * sp,
        })
    }

    pub fn reveal_staff(&self) -> iced::Task<Msg> {
        self.sheet_target().map_or_else(iced::Task::none, |target| {
            widget::operate(LocateSheet {
                target,
                bounds: None,
            })
        })
    }

    pub fn sheet(&self, page: usize) -> Sheet<'_> {
        Sheet { app: self, page }
    }
}

// The canvas owns its page index even when another page has keyboard focus.
pub(crate) struct Sheet<'a> {
    app: &'a App,
    page: usize,
}

impl std::ops::Deref for Sheet<'_> {
    type Target = App;
    fn deref(&self) -> &App {
        self.app
    }
}

impl Sheet<'_> {
    // Keep zoom and letterboxing identical for rendering and mouse picking.
    fn transform(&self, size: Size) -> (Vector, f32) {
        let page = &self.doc.layout.pages[self.page];
        let w = page.width as f32;
        let h = page.height as f32;
        let scale = (size.width / w).min(size.height / h).max(0.001);
        (
            Vector::new(
                (size.width - w * scale) / 2.,
                (size.height - h * scale) / 2.,
            ),
            scale,
        )
    }

    fn handles(&self, scale: f32) -> impl Iterator<Item = (Rectangle, Selection, Selection)> + '_ {
        self.playback_span()
            .filter(|_| !self.playing && self.detached_range.is_none() && !self.design_mode)
            .into_iter()
            .flat_map(|(a, b)| [(a, b, false), (b, a, true)])
            .filter_map(move |(edge, anchor, right)| {
                let b = self.doc.layout.beats.get(&edge.beat)?;
                if b.page != self.page {
                    return None;
                }
                let x = if right { b.x + b.width } else { b.x };
                // Hit area stays usable at small zoom without covering a whole short beat.
                let pad = (5. / scale).min(b.width as f32 * 0.32);
                let rect = Rectangle {
                    x: x as f32 - pad,
                    y: b.top as f32 - 5.,
                    width: pad * 2.,
                    height: (b.bottom - b.top) as f32 + 10.,
                };
                Some((rect, edge, anchor))
            })
    }

    fn handle_at(&self, size: Size, p: Point) -> Option<(Selection, Selection)> {
        let (offset, scale) = self.transform(size);
        let p = p - offset;
        self.handles(scale)
            .find(|(rect, ..)| rect.contains(Point::new(p.x / scale, p.y / scale)))
            .map(|(_, edge, anchor)| (edge, anchor))
    }

    fn resize_target(&self, size: Size, p: Point, edge: Selection) -> Option<Selection> {
        let (offset, scale) = self.transform(size);
        let p = p - offset;
        let (x, y) = (f64::from(p.x / scale), f64::from(p.y / scale));
        // Handles span the gap between TAB and staff, where there is no string hit.
        self.doc.layout.beats.iter().find_map(|(&id, b)| {
            (b.page == self.page
                && id.track == edge.beat.track
                && id.voice == edge.beat.voice
                && (b.top - 5. ..=b.bottom + 5.).contains(&y)
                && (b.x..b.x + b.width).contains(&x))
            .then_some(Selection { beat: id, ..edge })
        })
    }

    fn simile_at(&self, size: Size, p: Point) -> Option<(usize, usize)> {
        let (offset, scale) = self.transform(size);
        let p = p - offset;
        let (x, y) = ((p.x / scale) as f64, (p.y / scale) as f64);
        let layout = &self.doc.layout;
        let system = layout
            .systems
            .iter()
            .find(|s| s.page == self.page && (s.top..=s.bottom).contains(&y))?;
        let bar = system.range().find(|&i| {
            let (_, left, right) = layout.bars[i];
            (left..right).contains(&x)
        })?;
        self.doc
            .score
            .tracks
            .iter()
            .enumerate()
            .find_map(|(track, t)| {
                t.bars.get(bar)?.simile?;
                let b = layout.beats.get(&cecilia_engrave::display::BeatRef {
                    track,
                    bar,
                    voice: 0,
                    beat: 0,
                })?;
                (b.top..=b.bottom).contains(&y).then_some((track, bar))
            })
    }

    fn annotation_at(&self, size: Size, p: Point) -> Option<Msg> {
        let (offset, scale) = self.transform(size);
        let p = p - offset;
        let point = kurbo::Point::new((p.x / scale) as f64, (p.y / scale) as f64);
        let page = &self.doc.layout.pages[self.page];
        let pick = |beat| Selection {
            beat,
            string: self.doc.first_string(beat),
        };
        if let Some((beat, _)) = page
            .diagrams
            .iter()
            .chain(&page.chord_names)
            .find(|(_, r)| r.contains(point))
        {
            return Some(Msg::EditChord(pick(*beat)));
        }
        let (beat, _) = page.beat_text.iter().find(|(_, r)| r.contains(point))?;
        Some(Msg::BeatText(Some(pick(*beat))))
    }

    fn pick_input(&self, size: Size, p: Point, n: Selection) -> Msg {
        let (offset, scale) = self.transform(size);
        let p = p - offset;
        let p = kurbo::Point::new((p.x / scale) as f64, (p.y / scale) as f64);
        let anchor = self.doc.anchor(n.beat);
        let b = &self.doc.layout.beats[&anchor];
        let page = &self.doc.layout.pages[self.page];
        // Hit the engraved digit or notehead first, including ledger lines and stacked chords.
        let staves = self.doc.score.tracks[n.beat.track].staves();
        for (index, staff) in staves.iter().enumerate() {
            if self
                .doc
                .heads(self.page, |q, s, _| q == n && s == index)
                .any(|(_, r)| r.inflate(1., 1.).contains(p))
            {
                return match staff {
                    cecilia_core::Staff::Standard(_) => Msg::StaffPick(n, self.staff_line(n)),
                    cecilia_core::Staff::Jianpu => Msg::NumberPick(n),
                    _ => Msg::Pick(n),
                };
            }
        }
        let hit = page
            .hits
            .iter()
            .filter(|h| h.beat == anchor && h.rect.contains(p))
            .max_by_key(|h| h.string.is_some());
        if let Some(h) = hit {
            match staves.get(h.staff) {
                Some(cecilia_core::Staff::Standard(_)) => {
                    if let Some(d) = b.position_at(h.staff, p.y) {
                        return Msg::StaffPick(n, d);
                    }
                }
                Some(cecilia_core::Staff::Jianpu) => return Msg::NumberPick(n),
                _ => (),
            }
        }
        Msg::Pick(n)
    }

    pub fn hit(&self, size: Size, p: Point) -> Option<Selection> {
        let (offset, scale) = self.transform(size);
        let p = p - offset;
        let point = kurbo::Point::new((p.x / scale) as f64, (p.y / scale) as f64);
        let mut picked = self.doc.pick(self.page, point)?;
        if let Some(cursor) = self.selected
            && cursor.beat != picked.beat
            && self.doc.anchor(cursor.beat) == picked.beat
            && let Some(rect) = self.carets(cursor).next()
            && (point.x - rect.center().x).abs()
                < (point.x - self.doc.layout.beats[&picked.beat].head).abs()
        {
            // An insertion slot has no pitch yet. Only a TAB line can choose another string.
            if !self.doc.layout.pages[self.page]
                .hits
                .iter()
                .any(|h| h.beat == picked.beat && h.string.is_some() && h.rect.contains(point))
            {
                picked.string = cursor.string;
            } else {
                picked.string = self.doc.tab_string(cursor.beat, self.doc.tab_row(picked));
            }
            picked.beat = cursor.beat;
        }
        Some(picked)
    }
}

impl App {
    pub(crate) fn carets(&self, n: Selection) -> impl Iterator<Item = kurbo::Rect> + '_ {
        self.staff_carets(n).map(|(_, rect)| rect)
    }

    fn staff_carets(&self, n: Selection) -> impl Iterator<Item = (usize, kurbo::Rect)> + '_ {
        let anchor = self.doc.anchor(n.beat);
        let staves = self.doc.score.tracks[n.beat.track].staves();
        let standard = self
            .on_standard()
            .then(|| self.doc.standard_staff(n.beat.track))
            .flatten();
        self.doc.layout.pages[self.page]
            .hits
            .iter()
            .filter(move |h| h.beat == anchor)
            .filter_map(move |h| {
                let b = self.doc.layout.beats.get(&anchor)?;
                if let Some(s) = h.string {
                    if s != self.doc.tab_row(n) {
                        return None;
                    }
                } else if b.strings(h.staff).is_some() {
                    return None;
                } else if let Some((_, rect)) = self
                    .doc
                    .heads(self.page, |note, staff, _| note == n && staff == h.staff)
                    .next()
                {
                    return Some((h.staff, rect.inflate(1.6, 1.6)));
                } else if staves.get(h.staff) == Some(&cecilia_core::Staff::Jianpu)
                    && self.doc.fret(n).is_some()
                {
                    return None;
                }
                let x = if anchor == n.beat {
                    b.head
                } else {
                    (b.head + 32.).min(h.rect.x1 - 4.)
                };
                if Some(h.staff) == standard
                    && let Some((y, step)) = b.line_y(h.staff, self.staff_line(n))
                {
                    return Some((
                        h.staff,
                        kurbo::Rect::from_center_size((x, y), (step * 3.5, step * 3.5)),
                    ));
                }
                let half = match self.doc.fret(n) {
                    Some(fret) if self.doc.beat(n).effects.stroke.is_some() => {
                        let base = if fret < 10 { 4.8 } else { 7. };
                        base * self.doc.staff_space() / 6.5
                    }
                    _ => 9. * self.doc.score.page.spacing.factor(),
                };
                Some((
                    h.staff,
                    kurbo::Rect::from_center_size(
                        (x, h.rect.center().y),
                        (2. * half, 14. * self.doc.score.page.spacing.factor()),
                    ),
                ))
            })
    }
}

#[derive(Default)]
pub struct SelectionGesture {
    click: Option<mouse::Click>,
    resize: Option<Selection>,
    last_position: Option<Point>,
    design: Option<ruler::Drag>,
    shift: bool,
}

// Keep the engraved vectors in page coordinates. Only the interaction overlay changes each frame.
impl iced::advanced::Widget<Msg, Theme, Renderer> for Sheet<'_> {
    fn size(&self) -> Size<iced::Length> {
        Size::new(iced::Fill, iced::Fill)
    }
    fn layout(
        &mut self,
        _: &mut widget::Tree,
        _: &Renderer,
        limits: &iced::advanced::layout::Limits,
    ) -> iced::advanced::layout::Node {
        iced::advanced::layout::Node::new(limits.max())
    }
    fn draw(
        &self,
        _: &widget::Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &iced::advanced::renderer::Style,
        layout: iced::advanced::Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use iced::Transformation;
        use iced::advanced::{Renderer as _, graphics::geometry::Renderer as _};
        let bounds = layout.bounds();
        if !bounds.intersects(viewport) {
            return;
        }
        let page = &self.doc.layout.pages[self.page];
        let (offset, scale) = self.transform(bounds.size());
        let sheet = self.cache.borrow_mut().entry(self.page).or_default().draw(
            renderer,
            Size::new(page.width as f32, page.height as f32),
            |frame| {
                let dimmed = if self.doc.multi_voice {
                    None
                } else {
                    page.dim_voices(Some(self.doc.track), self.doc.active_voice, 95)
                };
                let editing = self
                    .selected
                    .filter(|_| !self.playing)
                    .map(|s| (s.beat.track, s.beat.bar));
                let mut hidden = page
                    .incomplete
                    .iter()
                    .filter(|(track, bar, _)| !self.bar_errors || editing == Some((*track, *bar)))
                    .flat_map(|(_, _, range)| range.clone())
                    .peekable();
                for (index, item) in dimmed.as_ref().unwrap_or(page).items.iter().enumerate() {
                    if hidden.next_if_eq(&index).is_some() {
                        continue;
                    }
                    paint_item(frame, item);
                }
            },
        );
        let transform = Transformation::translate(bounds.x + offset.x, bounds.y + offset.y)
            * Transformation::scale(scale);
        renderer.with_transformation(transform, |r| r.draw_geometry(sheet));
    }
}

impl canvas::Program<Msg> for Sheet<'_> {
    type State = SelectionGesture;

    fn update(
        &self,
        state: &mut SelectionGesture,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Msg>> {
        // Batched drags share a final cursor. Apply only its scroll offset to each event.
        let on_sheet = |position: Point| {
            let current = cursor.position()?;
            Some(position + (current - self.viewport_cursor.get().unwrap_or(current)))
        };
        if !self.design_mode {
            state.design = None;
        }
        match event {
            Event::Keyboard(iced::keyboard::Event::ModifiersChanged(m)) => {
                state.shift = m.shift();
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                state.design = None;
                let start = state
                    .last_position
                    .and_then(on_sheet)
                    .or_else(|| cursor.position())?;
                let local = mouse::Cursor::Available(start).position_in(bounds)?;
                self.sheet_drag.set(None);
                state.resize = None;
                let last_click = state.click.take();
                if !state.shift
                    && let Some((edge, anchor)) = self.handle_at(bounds.size(), local)
                {
                    state.resize = Some(anchor);
                    self.sheet_drag.set(Some(edge));
                    return Some(Action::capture());
                }
                if let Some(msg) = self.annotation_at(bounds.size(), local) {
                    return Some(Action::publish(msg).and_capture());
                }
                if self.design_mode
                    && let Some(action) = self.press_design(state, bounds, start)
                {
                    return Some(action);
                }
                if let Some((track, bar)) = self.simile_at(bounds.size(), local) {
                    return Some(Action::publish(Msg::Cell(track, bar)).and_capture());
                }
                let note = self.hit(bounds.size(), local)?;
                if !state.shift && !self.design_mode {
                    let click = mouse::Click::new(local, mouse::Button::Left, last_click);
                    if click.kind() == mouse::click::Kind::Triple {
                        return Some(Action::publish(Msg::SelectAll).and_capture());
                    }
                    state.click = Some(click);
                }
                self.sheet_drag.set(Some(note));
                let msg = if state.shift && self.selected.is_some() {
                    Msg::Extend(note)
                } else {
                    self.pick_input(bounds.size(), local, note)
                };
                return Some(Action::publish(msg).and_capture());
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                state.last_position = Some(*position);
                let at = on_sheet(*position)?;
                if let Some(drag) = &mut state.design {
                    self.guide(drag, bounds, at);
                    return Some(Action::request_redraw().and_capture());
                }
                let previous = self.sheet_drag.get()?;
                let local = mouse::Cursor::Available(at).position_in(bounds)?;
                if let Some(anchor) = state.resize {
                    let note = self.resize_target(bounds.size(), local, previous)?;
                    if note.beat != previous.beat && self.doc.editable(note) {
                        self.sheet_drag.set(Some(note));
                        return Some(Action::publish(Msg::ResizeSpan(anchor, note)).and_capture());
                    }
                    return Some(Action::capture());
                }
                let note = self.hit(bounds.size(), local)?;
                if previous.beat != note.beat
                    && previous.beat.track == note.beat.track
                    && previous.beat.voice == note.beat.voice
                {
                    state.click = None;
                    self.sheet_drag.set(Some(note));
                    return Some(Action::publish(Msg::Extend(note)).and_capture());
                }
            }
            Event::Mouse(
                mouse::Event::ButtonReleased(mouse::Button::Left) | mouse::Event::CursorLeft,
            ) => {
                self.sheet_drag.set(None);
                state.last_position = None;
                state.resize = None;
                if let Some(drag) = state.design.take() {
                    if matches!(event, Event::Mouse(mouse::Event::CursorLeft)) {
                        return Some(Action::request_redraw());
                    }
                    return Some(Action::publish(drag.finish()).and_capture());
                }
            }
            Event::Window(iced::window::Event::Unfocused) => {
                self.sheet_drag.set(None);
                *state = SelectionGesture::default();
            }
            _ => {}
        }
        None
    }

    fn mouse_interaction(
        &self,
        state: &SelectionGesture,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if state.resize.is_some()
            || cursor
                .position_in(bounds)
                .is_some_and(|p| self.handle_at(bounds.size(), p).is_some())
        {
            return mouse::Interaction::ResizingHorizontally;
        }
        if self.design_mode {
            if state.design.is_some() {
                return mouse::Interaction::ResizingHorizontally;
            }
            if let Some(kind) = self.design_cursor(bounds, cursor) {
                return kind;
            }
        }
        if cursor.position_in(bounds).is_some_and(|p| {
            self.annotation_at(bounds.size(), p).is_some()
                || self.simile_at(bounds.size(), p).is_some()
                || self.hit(bounds.size(), p).is_some()
        }) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        state: &SelectionGesture,
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let (offset, scale) = self.transform(bounds.size());
        let mut overlay = Frame::new(renderer, bounds.size());
        overlay.translate(offset);
        overlay.scale(scale);
        if let Some((from, to)) = self.playback_span() {
            for (id, b) in &self.doc.layout.beats {
                if id.track == from.beat.track
                    && id.voice == from.beat.voice
                    && b.page == self.page
                    && ((from.beat.bar, from.beat.beat)..=(to.beat.bar, to.beat.beat))
                        .contains(&(id.bar, id.beat))
                {
                    overlay.fill_rectangle(
                        Point::new(b.x as f32, b.top as f32 - 5.),
                        Size::new(b.width as f32, (b.bottom - b.top) as f32 + 10.),
                        Color::from_rgba8(62, 138, 242, 0.23),
                    );
                }
            }
        }
        if let Some(bar) = self
            .simile_cursor
            .filter(|_| !self.playing && self.listening.is_none())
            && let Some(b) = self.doc.layout.beats.get(&self.bar_start(bar).beat)
            && b.page == self.page
        {
            let (_, left, right) = self.doc.layout.bars[bar];
            overlay.fill_rectangle(
                Point::new(left as f32, b.top as f32),
                Size::new((right - left) as f32, (b.bottom - b.top) as f32),
                Color::from_rgba8(249, 182, 51, 0.22),
            );
        } else if (self.playing || self.listening.is_some() || self.selected.is_none())
            && let Some(id) = self.focus_beat()
            && let Some(b) = self.doc.layout.beats.get(&id)
            && b.page == self.page
        {
            let x = if self.doc.score.tracks[id.track].bars[id.bar]
                .simile
                .is_some()
            {
                let (_, left, right) = self.doc.layout.bars[id.bar];
                let tick = self
                    .doc
                    .sequence
                    .location_at(self.display_time())
                    .map_or(0, |loc| loc.tick);
                let fraction =
                    f64::from(tick) / f64::from(self.doc.score.played_ticks(id.bar).max(1));
                (left + (right - left) * fraction) as f32
            } else {
                b.head as f32
            };
            let mut top = b.top;
            let mut bottom = b.bottom;
            if self.doc.multitrack
                && let Some(system) = self
                    .doc
                    .layout
                    .systems
                    .iter()
                    .find(|s| s.range().contains(&id.bar))
            {
                top = top.min(system.top);
                bottom = bottom.max(system.bottom);
            }
            let y = top as f32 - 7.;
            let h = (bottom - top) as f32 + 14.;
            overlay.fill_rectangle(
                Point::new(x - 10., y),
                Size::new(20., h),
                Color::from_rgba8(62, 138, 242, 0.14),
            );
            overlay.fill_rectangle(Point::new(x - 10., y), Size::new(1.6, h), crate::CURSOR);
        }
        if let Some(n) = self
            .selected
            .filter(|_| !self.playing && self.listening.is_none() && self.page == self.app.page)
        {
            let track = &self.doc.score.tracks[n.beat.track];
            let staves = track.staves();
            let mode = self.input_mode();
            let active = staves
                .iter()
                .position(|s| s.notation() == mode)
                .unwrap_or(0);
            for (index, rect) in self.staff_carets(n) {
                let focused = active == index;
                if focused
                    && let Some(cecilia_core::Staff::Standard(_)) = staves.get(index)
                    && self.doc.fret(n).is_none()
                {
                    let bottom = track.bar_clef(n.beat.bar).bottom();
                    let pos = self.staff_line(n) - bottom;
                    let b = &self.doc.layout.beats[&self.doc.anchor(n.beat)];
                    let edge = pos.clamp(0, 8);
                    for i in 1..=(pos - edge).abs() / 2 {
                        let line = bottom + edge + 2 * i * (pos - edge).signum();
                        if let Some((y, step)) = b.line_y(index, line) {
                            let at = |side: f64| {
                                Point::new((rect.center().x + side * 2.4 * step) as f32, y as f32)
                            };
                            overlay.stroke(
                                &Path::line(at(-1.), at(1.)),
                                Stroke::default().with_color(Color::BLACK).with_width(0.85),
                            );
                        }
                    }
                }
                let origin = point(rect.origin());
                let size = Size::new(rect.width() as f32, rect.height() as f32);
                let (fill, stroke) = if focused {
                    (
                        Color {
                            a: 0.36,
                            ..crate::appearance::colors(theme).voices()[n.beat.voice]
                        },
                        Color::BLACK,
                    )
                } else {
                    (
                        Color::from_rgba8(105, 108, 117, 0.21),
                        Color::from_rgb8(93, 94, 99),
                    )
                };
                overlay.fill_rectangle(origin, size, fill);
                overlay.stroke_rectangle(
                    origin,
                    size,
                    Stroke::default().with_color(stroke).with_width(if focused {
                        1.2
                    } else {
                        0.9
                    }),
                );
            }
        }
        for (r, ..) in self.handles(scale) {
            let x = r.center_x();
            overlay.fill_rectangle(
                Point::new(x - 0.75 / scale, r.y),
                Size::new(1.5 / scale, r.height),
                crate::CURSOR,
            );
            let grip = (15. / scale).min(r.height);
            overlay.fill_rectangle(
                Point::new(x - 2.5 / scale, r.center_y() - grip * 0.5),
                Size::new(5. / scale, grip),
                crate::CURSOR,
            );
        }
        if self.design_mode {
            self.draw_rulers(&mut overlay, state.design);
        }
        vec![overlay.into_geometry()]
    }
}

pub fn path(outline: &kurbo::BezPath) -> Path {
    Path::new(|builder| {
        for &el in outline.elements() {
            match el {
                PathEl::MoveTo(p) => builder.move_to(point(p)),
                PathEl::LineTo(p) => builder.line_to(point(p)),
                PathEl::QuadTo(a, b) => builder.quadratic_curve_to(point(a), point(b)),
                PathEl::CurveTo(a, b, c) => builder.bezier_curve_to(point(a), point(b), point(c)),
                PathEl::ClosePath => builder.close(),
            }
        }
    })
}

pub fn paint_item(frame: &mut Frame, item: &cecilia_engrave::display::Item) {
    use cecilia_engrave::display::{Align, Item};
    let rotated;
    let item = if matches!(
        item,
        Item::Text {
            align: Align::Vertical,
            ..
        }
    ) {
        rotated = fallback_outline(item);
        rotated.as_ref().unwrap_or(item)
    } else {
        if let Some(text) = fallback_text(item) {
            frame.fill_text(text);
            return;
        }
        item
    };
    for (outline, paint) in outlines(item) {
        let path = path(&outline);
        let (Paint::Fill(c) | Paint::Stroke(c, _)) = paint;
        let color = Color::from_rgba8(c.r, c.g, c.b, c.a as f32 / 255.);
        match paint {
            Paint::Fill(_) => frame.fill(&path, color),
            Paint::Stroke(_, w) => frame.stroke(
                &path,
                Stroke::default().with_width(w as f32).with_color(color),
            ),
        }
    }
}

pub fn fallback_outline(
    item: &cecilia_engrave::display::Item,
) -> Option<cecilia_engrave::display::Item> {
    use cecilia_engrave::display::FontKind;
    use cecilia_engrave::display::Item;
    use kurbo::BezPath;
    let Item::Text {
        color,
        align,
        at,
        font,
        ..
    } = item
    else {
        return None;
    };
    let text = fallback_text(item)?;
    let mut path = BezPath::new();
    text.draw_with(|glyph, _| {
        use iced::advanced::graphics::geometry::path::lyon_path::{Event, math::Point};
        let pt = |p: Point| (f64::from(p.x), f64::from(p.y));
        for event in glyph.raw().iter() {
            match event {
                Event::Begin { at } => path.move_to(pt(at)),
                Event::Line { to, .. } => path.line_to(pt(to)),
                Event::Quadratic { ctrl, to, .. } => path.quad_to(pt(ctrl), pt(to)),
                Event::Cubic {
                    ctrl1, ctrl2, to, ..
                } => path.curve_to(pt(ctrl1), pt(ctrl2), pt(to)),
                Event::End { close: true, .. } => path.close_path(),
                Event::End { .. } => {}
            }
        }
    });

    if matches!(
        font,
        FontKind::Italic | FontKind::BoldItalic | FontKind::SerifItalic | FontKind::SerifBoldItalic
    ) {
        // Match Cecilia's synthetic slant about the original baseline before rotation.
        use kurbo::Affine;
        path.apply_affine(
            Affine::translate((0., at.y)) * Affine::skew(-0.2, 0.) * Affine::translate((0., -at.y)),
        );
    }
    Some(Item::Path {
        path: align.orient(*at, path),
        color: *color,
        stroke: None,
    })
}

fn fallback_text(item: &cecilia_engrave::display::Item) -> Option<canvas::Text> {
    use cecilia_engrave::display::{Align, Item};
    // The engraving fonts have no CJK outlines. Shape these runs with system fallbacks.
    if let Item::Text {
        text,
        at,
        size,
        align,
        color,
        font,
    } = item
        && text
            .chars()
            .any(|c| !cecilia_engrave::fonts::fonts().has(*font, c))
    {
        use cecilia_engrave::display::FontKind;
        let bold = matches!(
            font,
            FontKind::Bold | FontKind::SerifBold | FontKind::BoldItalic | FontKind::SerifBoldItalic
        );
        return Some(canvas::Text {
            font: iced::Font {
                weight: if bold {
                    iced::font::Weight::Bold
                } else {
                    iced::font::Weight::Normal
                },
                ..iced::Font::DEFAULT
            },
            content: text.clone(),
            position: Point::new(at.x as f32, (at.y - 0.35 * size) as f32),
            size: (*size as f32).into(),
            color: Color::from_rgba8(color.r, color.g, color.b, color.a as f32 / 255.),
            align_x: match align {
                Align::Left => iced::alignment::Horizontal::Left,
                Align::Center | Align::Vertical => iced::alignment::Horizontal::Center,
                Align::Right => iced::alignment::Horizontal::Right,
            }
            .into(),
            align_y: iced::alignment::Vertical::Center,
            shaping: iced::widget::text::Shaping::Advanced,
            ..Default::default()
        });
    }
    None
}
