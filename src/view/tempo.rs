use super::*;
use crate::tempo::{Action::*, At, Editor, Kind, Points};
use iced::{
    Point, Rectangle, Renderer, Size, mouse,
    widget::{
        Action,
        canvas::{Event, Frame, Path, Stroke},
        column,
    },
};

const HEIGHT: f32 = 310.;

const PAD: f32 = 9.;
const UNITS: [&str; 5] = [
    "Eighth note",
    "Quarter note",
    "Dotted quarter",
    "Half note",
    "Dotted half",
];

impl Editor {
    fn lane_height(&self, active: bool) -> f32 {
        match (self.kind, active) {
            (Kind::Tempo, _) => HEIGHT,
            (Kind::Volume, true) => 110.,
            (Kind::Volume, false) => 70.,
            (Kind::Pan, true) => 146.,
            (Kind::Pan, false) => 90.,
        }
    }
    pub(crate) fn reveal_offset(&self) -> f32 {
        self.track.map_or(0., |i| {
            (21. + (i + 1) as f32 * self.lane_height(false) + self.lane_height(true) - HEIGHT)
                .max(0.)
        })
    }
    pub(crate) fn focus_curve(&self) -> iced::Task<Msg> {
        use iced::widget::operation::{AbsoluteOffset, focus, scroll_to, select_all};
        scroll_to(
            "curves",
            AbsoluteOffset {
                x: 0.,
                y: self.reveal_offset(),
            },
        )
        .chain(focus("tempo"))
        .chain(select_all("tempo"))
    }
}

pub(super) fn dialog(ui: Ui, ed: &Editor) -> El<'_> {
    let action = Msg::TempoEdit;
    let tempo = ed.kind == Kind::Tempo;
    let ready = ed.valid() && !ed.needs_endpoint();
    let field_width = if tempo { 249. } else { 170. };
    let width = 729. - field_width;
    let mut fields = column![text(ui.tr("Point settings")).font(BOLD).size(15)]
        .spacing(12)
        .width(field_width);
    if let Some(p) = ed.point() {
        let s = &p.style;
        let unit = UNITS[usize::from(s.unit - 1)];
        let step = |symbol: &'static str, up| {
            button(text(symbol).size(9).center().width(Fill))
                .width(20)
                .height(14)
                .padding(0)
                .style(paint(ui.btn, 2.))
                .on_press(Msg::TempoEdit(Step(up)))
        };
        let setting = |title: &'static str| {
            text(title)
                .width(if tempo { 54 } else { 32 })
                .size(13)
                .align_x(iced::Right)
        };
        if tempo {
            fields = fields
                .push(
                    row![
                        setting(ui.tr("Label")),
                        text_input("", &s.label)
                            .on_input(|v| Msg::TempoEdit(Label(v)))
                            .on_submit(Msg::Create)
                            .padding(6)
                            .size(13)
                    ]
                    .align_y(Center)
                    .spacing(9),
                )
                .push(
                    row![
                        setting(ui.tr("Unit")),
                        pick_list(UNITS.map(|v| ui.choice(v)), Some(ui.choice(unit)), |v| {
                            Msg::TempoEdit(Unit(
                                UNITS.iter().position(|u| *u == v.value).unwrap() as u8 + 1,
                            ))
                        })
                        .text_size(13)
                        .width(143)
                    ]
                    .align_y(Center)
                    .spacing(9),
                )
                .push(
                    row![
                        setting(ui.tr("Tempo")),
                        text_input("bpm", &ed.input)
                            .id("tempo")
                            .on_input(|v| Msg::TempoEdit(Input(v)))
                            .on_submit(Msg::Create)
                            .padding(6)
                            .size(14)
                            .width(62),
                        column![step("▲", true), step("▼", false)].spacing(1),
                        text("bpm").size(12),
                        button(text("TAP").size(13))
                            .style(paint(ui.btn, 5.))
                            .on_press_with(|| Msg::TempoEdit(Tap(std::time::Instant::now())))
                    ]
                    .align_y(Center)
                    .spacing(9),
                );
        } else {
            fields = fields.push(
                row![
                    text(ui.choice(ed.kind).label).size(13),
                    text_input("%", &ed.input)
                        .id("tempo")
                        .on_input(|v| Msg::TempoEdit(Input(v)))
                        .on_submit(Msg::Create)
                        .width(60)
                        .size(14)
                        .padding(5),
                    column![step("▲", true), step("▼", false)].spacing(1),
                    text("%").size(13)
                ]
                .spacing(5)
                .align_y(Center),
            );
        }
        fields = fields.push(
            row![
                setting(ui.tr("Transition")),
                column![
                    radio(ui.tr("Hold until next"), false, Some(s.linear), |v| {
                        Msg::TempoEdit(Linear(v))
                    })
                    .size(15)
                    .text_size(13),
                    radio(ui.tr("Ramp to next"), true, Some(s.linear), |v| {
                        Msg::TempoEdit(Linear(v))
                    })
                    .size(15)
                    .text_size(13)
                ]
                .spacing(9)
            ]
            .spacing(9),
        );
        if tempo {
            fields = fields.push(
                row![
                    text(ui.tr("Hide automation")).size(13),
                    toggler(s.hidden)
                        .size(17)
                        .on_toggle(|v| Msg::TempoEdit(Hidden(v))),
                    text(ui.tr(if s.hidden { "On" } else { "Off" })).size(13)
                ]
                .align_y(Center)
                .spacing(8),
            );
        }
        if !ed.valid() {
            fields = fields.push(
                text(match ed.kind {
                    Kind::Tempo => ui.tr("Enter a tempo from 1 to 360"),
                    Kind::Pan => ui.tr("Enter an integer from −100 to 100"),
                    Kind::Volume => ui.tr("Enter an integer from 0 to 100"),
                })
                .size(13)
                .color(color!(0xff9577)),
            );
        }
        if ed.needs_endpoint() {
            fields = fields.push(
                text(ui.tr("Double-click to add a second point or remove automation."))
                    .size(12)
                    .color(ui.dim),
            );
        }
        if ed.selected != Some((0, 0)) {
            fields = fields.push(key(
                ui.tr("Delete point"),
                Some(action(Remove)),
                82.,
                ui.btn,
                ui.tr("Remove selected point"),
            ));
        }
    } else {
        fields = fields.push(text(ui.tr("No selection")).size(14).color(ui.dim));
    }
    let mut rows = column![];
    for track in std::iter::once(None).chain((0..ed.names.len()).map(Some).take(if tempo {
        0
    } else {
        ed.names.len()
    })) {
        let active = ed.track == track;
        let height = ed.lane_height(active) + if !tempo && track.is_none() { 21. } else { 0. };
        let max = if tempo {
            ed.nodes
                .values()
                .map(|p| p.bpm as f32)
                .fold(crate::tempo::MAX_BPM as f32, f32::max)
        } else {
            100.
        };
        let graph = Graph {
            ui,
            ed,
            track,
            width,
            height,
            max,
        };
        rows = rows.push(canvas(graph).width(width).height(height));
    }
    let chart = column![
        slim(rows).id("curves").height(HEIGHT).width(width),
        slider(0..=ed.limit().max(1) as u32, ed.first as u32, |i| {
            Msg::TempoEdit(Scroll(i as usize))
        })
        .height(13),
        row![
            text(ui.tr("Snap to grid")).size(13),
            toggler(ed.snap)
                .size(17)
                .on_toggle(|v| Msg::TempoEdit(Snap(v))),
            text(ui.tr(if ed.snap { "On" } else { "Off" })).size(13),
            space().width(Fill),
            text(ui.tr("Zoom")).size(13),
            slider(25..=200, ed.zoom, |z| Msg::TempoEdit(Zoom(z)))
                .step(25)
                .width(174)
        ]
        .align_y(Center)
        .spacing(8)
    ]
    .width(width)
    .spacing(8);
    let header = row![
        text(ui.tr("Automation editor"))
            .font(BOLD)
            .width(field_width)
            .size(18),
        text(ui.tr("Type")).font(BOLD).size(14),
        pick_list(
            [Kind::Tempo, Kind::Volume, Kind::Pan].map(|k| ui.choice(k)),
            Some(ui.choice(ed.kind)),
            move |option| {
                let kind = option.value;
                let track = if kind == Kind::Tempo {
                    None
                } else if tempo {
                    Some(ed.focus_track)
                } else {
                    ed.track
                };
                Msg::TempoEdit(Lane(kind, track))
            }
        )
        .width(108)
        .text_size(14)
        .padding([5, 10]),
        key(
            ui.tr("Remove automation"),
            (ed.nodes.len() > 1 || ed.needs_endpoint()).then_some(action(Reset)),
            113.,
            ui.btn,
            ui.tr("Clear only this curve")
        )
    ]
    .align_y(Center)
    .spacing(14);
    let footer = row![
        key(
            ui.tr("Apply"),
            ready.then_some(Msg::ApplyTempo),
            52.,
            ui.btn,
            ui.tr("Apply changes and keep open")
        ),
        text(ui.tr("Double-click to add points. Drag to adjust."))
            .size(12)
            .color(ui.dim),
        space().width(Fill),
        key(
            ui.tr("Cancel"),
            Some(Msg::Cancel),
            54.,
            ui.btn,
            ui.tr("Cancel  Esc")
        ),
        key(
            ui.tr("OK"),
            ready.then_some(Msg::Create),
            54.,
            ui.active,
            ui.tr("OK  Return")
        )
    ]
    .spacing(12)
    .align_y(Center);
    let panel = container(column![header, row![fields, chart].spacing(14), footer].spacing(20))
        .width(771)
        .padding(14)
        .style(move |_| container::Style {
            background: Some(ui.base.into()),
            text_color: Some(ui.white),
            border: border::rounded(12).color(ui.btn).width(1),
            ..Default::default()
        });
    container(panel)
        .center(Fill)
        .style(move |_| container::background(Color::from_rgba(0., 0., 0., 0.5)))
        .into()
}

struct Graph<'a> {
    ui: Ui,
    ed: &'a Editor,
    track: Option<usize>,
    width: f32,
    height: f32,
    max: f32,
}
impl Graph<'_> {
    fn nodes(&self) -> &Points {
        self.ed.lane(self.ed.kind, self.track)
    }
    fn active(&self) -> bool {
        self.track == self.ed.track
    }
    fn top(&self) -> f32 {
        if self.track.is_none() { 42. } else { 21. }
    }
    fn floor(&self) -> f32 {
        self.height - 9.
    }
    fn min(&self) -> f32 {
        if self.ed.kind == Kind::Pan { -100. } else { 0. }
    }
    fn x(&self, (bar, tick): At) -> f32 {
        let step = (self.width - 2. * PAD) / self.ed.count() as f32;
        let frac = self
            .ed
            .meters
            .get(bar)
            .map_or(0., |m| tick as f32 / m.ticks as f32);
        PAD + step * (bar as f32 - self.ed.first as f32 + frac)
    }
    fn screen(&self, at: At, bpm: f64) -> Point {
        Point::new(
            self.x(at),
            self.floor()
                - (self.floor() - self.top() - 14.)
                    * ((bpm as f32 - self.min()) / (self.max - self.min())).clamp(0., 1.),
        )
    }
    fn at(&self, p: Point) -> (At, f64) {
        let at = self.ed.grid(
            self.ed.first as f32
                + (p.x - PAD).clamp(0., self.width - 2. * PAD) * self.ed.count() as f32
                    / (self.width - 2. * PAD),
        );
        let bpm = (self.min()
            + (self.floor() - p.y) * (self.max - self.min()) / (self.floor() - self.top() - 14.))
            .round()
            .clamp(self.ed.kind.bounds().0 as f32, self.max);
        (at, bpm as f64)
    }
    fn hit(&self, p: Point) -> Option<At> {
        self.nodes()
            .range((self.ed.first, 0)..=(self.ed.first + self.ed.count(), 0))
            .map(|(&at, n)| (at, self.screen(at, n.bpm).distance(p)))
            .filter(|(_, d)| *d <= 9.)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|v| v.0)
    }
}

#[derive(Default)]
struct Gesture {
    cursor: Option<Point>,
    last: Option<(Point, std::time::Instant)>,
    drag: Option<At>,
}
impl canvas::Program<Msg> for Graph<'_> {
    type State = Gesture;
    fn update(
        &self,
        s: &mut Gesture,
        e: &Event,
        b: Rectangle,
        c: mouse::Cursor,
    ) -> Option<Action<Msg>> {
        let send = |a| Some(Action::publish(Msg::TempoEdit(a)).and_capture());
        match e {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let p = mouse::Cursor::Available(s.cursor.or(c.position())?).position_in(b)?;
                if !self.active() {
                    return send(Lane(self.ed.kind, self.track));
                }
                if p.y < self.top() {
                    return None;
                }
                let double = s
                    .last
                    .is_some_and(|(q, t)| q.distance(p) < 6. && t.elapsed().as_millis() < 400);
                s.last = (!double).then(|| (p, std::time::Instant::now()));
                s.drag = self.hit(p);
                if s.drag.is_none() && double {
                    let (at, value) = self.at(p);
                    s.drag = Some(at);
                    return send(Add(at, value));
                }
                send(Select(s.drag))
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                s.cursor = Some(*position);
                let original = s.drag?;
                let (at, value) = self.at(Point::new(position.x - b.x, position.y - b.y));
                send(Drag(if original == (0, 0) { original } else { at }, value))
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                s.drag.take()?;
                Some(Action::capture())
            }
            Event::Mouse(mouse::Event::CursorLeft)
            | Event::Window(iced::window::Event::Unfocused) => {
                *s = Gesture::default();
                None
            }
            _ => None,
        }
    }
    fn mouse_interaction(&self, s: &Gesture, b: Rectangle, c: mouse::Cursor) -> mouse::Interaction {
        if s.drag.is_some() {
            mouse::Interaction::Grabbing
        } else if c.position_in(b).and_then(|p| self.hit(p)).is_some() {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::default()
        }
    }
    fn draw(
        &self,
        _: &Gesture,
        r: &Renderer,
        theme: &Theme,
        b: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let ui = colors(theme);
        let mut f = Frame::new(r, b.size());
        let ed = self.ed;
        let accent = match ed.kind {
            Kind::Tempo => ui.accent,
            Kind::Volume => color!(0x00c577),
            Kind::Pan => color!(0xfd4a5c),
        };
        f.fill_rectangle(
            Point::ORIGIN,
            b.size(),
            if self.active() { ui.dark } else { ui.black },
        );
        f.fill_rectangle(Point::ORIGIN, Size::new(self.width, 21.), ui.black);
        f.fill_rectangle(
            Point::new(0., self.top() - 21.),
            Size::new(self.width, 21.),
            if self.active() { ui.active } else { ui.tab },
        );
        let label = |f: &mut Frame, x, y, content: String, color| {
            f.fill_text(canvas::Text {
                content,
                position: Point::new(x, y),
                align_y: Center.into(),
                size: 11.into(),
                color,
                ..Default::default()
            })
        };
        let name = self
            .track
            .map_or(self.ui.tr("Master track"), |i| ed.names[i].as_str());
        if ed.kind != Kind::Tempo {
            f.fill_rectangle(
                Point::new(4., self.top() - 16.),
                Size::new(10., 10.),
                accent,
            );
        }
        label(
            &mut f,
            if ed.kind == Kind::Tempo { 5. } else { 20. },
            self.top() - 11.,
            clip(name, 56),
            if self.active() { ui.selected } else { ui.white },
        );
        let end = ed.first + ed.count();
        let grid = Stroke::default().with_color(ui.tab);
        for i in ed.first..=end {
            let x = self.x((i, 0));
            f.stroke(
                &Path::line(Point::new(x, self.top()), Point::new(x, self.floor())),
                grid,
            );
            if i == end {
                break;
            }
            if self.track.is_none() {
                label(&mut f, x, 11., (i + 1).to_string(), ui.white);
            }
            let m = ed.meters[i];
            let mut dash = grid;
            dash.line_dash.segments = &[5., 4.];
            for tick in (m.beat..m.ticks).step_by(m.beat as usize) {
                let x = self.x((i, tick));
                f.stroke(
                    &Path::line(Point::new(x, self.top()), Point::new(x, self.floor())),
                    dash,
                );
            }
        }
        let base = self.screen((0, 0), 0.).y;
        for y in [self.top() + 14., base] {
            f.stroke(
                &Path::line(Point::new(PAD, y), Point::new(self.width - PAD, y)),
                grid,
            );
        }
        let mut iter = self
            .nodes()
            .range(..=(ed.first, 0))
            .next_back()
            .into_iter()
            .chain(self.nodes().range((ed.first, 1)..))
            .peekable();
        while let Some((&at, n)) = iter.next() {
            if at > (end, 0) {
                break;
            }
            let a = self.screen(at, n.bpm);
            let next = iter
                .peek()
                .copied()
                .map_or(Point::new(self.width - PAD, a.y), |(&k, q)| {
                    self.screen(k, q.bpm)
                });
            let z = if n.style.linear {
                next
            } else {
                Point::new(next.x, a.y)
            };
            f.fill(
                &Path::new(|p| {
                    p.move_to(a);
                    p.line_to(z);
                    p.line_to(Point::new(z.x, base));
                    p.line_to(Point::new(a.x, base));
                    p.close();
                }),
                accent.scale_alpha(0.24),
            );
            let mut line = Stroke::default().with_color(accent).with_width(2.);
            if !n.style.linear {
                line.line_dash.segments = &[4., 2.];
            }
            f.stroke(&Path::line(a, z), line);
            if z != next {
                f.stroke(&Path::line(z, next), line);
            }
        }
        if !self.active() {
            return vec![f.into_geometry()];
        }
        for (&k, n) in ed.nodes.range((ed.first, 0)..=(end, 0)) {
            let p = self.screen(k, n.bpm);
            if Some(k) == ed.selected {
                f.stroke(
                    &Path::rectangle(Point::new(p.x - 7., p.y - 7.), Size::new(14., 14.)),
                    Stroke::default().with_width(1.5).with_color(ui.white),
                );
            }
            f.fill(&Path::circle(p, 4.), ui.white);
            f.fill(&Path::circle(p, 3.), accent);
            label(
                &mut f,
                (p.x - 7.).clamp(2., self.width - 35.),
                p.y - 13.,
                format!("{}", (n.bpm * 10.).round() / 10.),
                ui.white,
            );
        }
        vec![f.into_geometry()]
    }
}
