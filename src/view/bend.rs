use super::*;
use crate::bend::{
    Action::*,
    Editor,
    Shape::{self, *},
};
use cecilia_core::{BendPoint, Whammy::*};
use iced::{
    Point, Rectangle, Renderer, mouse,
    widget::{
        Action,
        canvas::{Event, Frame, Path, Stroke},
        column,
    },
};

pub(super) fn dialog(ui: Ui, ed: &Editor) -> El<'_> {
    let mut menu = column![];
    let choices: &[(Shape, &str)] = if ed.is_bar() {
        &[
            (Bar(Dip), ui.tr("Dip")),
            (Bar(Dive), ui.tr("Dive")),
            (Bar(ReleaseUp), ui.tr("Release up")),
            (Bar(InvertedDip), ui.tr("Inverted dip")),
            (Bar(Rise), ui.tr("Rise")),
            (Bar(ReleaseDown), ui.tr("Release down")),
        ]
    } else {
        &[
            (BendUp, ui.tr("Bend")),
            (Release, ui.tr("Release")),
            (BendRelease, ui.tr("Bend/Release")),
            (Hold, ui.tr("Hold")),
            (Prebend, ui.tr("Prebend")),
            (PrebendBend, ui.tr("Prebend/Bend")),
            (PrebendRelease, ui.tr("Prebend/Release")),
        ]
    };
    for &(kind, label) in choices {
        let enabled = ed.enabled(kind);
        let bg = if kind == ed.shape {
            ui.active
        } else if enabled {
            ui.dark
        } else {
            ui.desk
        };
        let icon = canvas(Icon(
            kind,
            if !enabled {
                ui.muted
            } else if kind == ed.shape {
                ui.selected
            } else {
                ui.white
            },
        ))
        .width(32)
        .height(20);
        menu = menu.push(
            button(row![icon, text(label).size(13)].align_y(Center).spacing(2))
                .on_press_maybe(enabled.then_some(Msg::BendEdit(Choose(kind))))
                .padding([1, 6])
                .height(23)
                .width(Fill)
                .style(paint(bg, 5.)),
        );
    }
    let menu = container(menu.spacing(1))
        .width(150)
        .height(240)
        .padding(1)
        .style(move |_| container::background(ui.dark));
    let chart = canvas(Plot(ed)).width(350).height(240);
    let footer = row![]
        .extend(ed.existing.then(|| {
            key(
                ui.tr("Remove"),
                Some(Msg::RemoveBend),
                44.,
                ui.btn,
                if ed.is_bar() {
                    ui.tr("Remove whammy curve")
                } else {
                    ui.tr("Remove bend")
                },
            )
        }))
        .push(key(
            ui.tr("Reset value"),
            Some(Msg::BendEdit(Reset)),
            44.,
            ui.btn,
            ui.tr("Restore preset"),
        ))
        .push(space().width(Fill))
        .push(key(
            ui.tr("Cancel"),
            Some(Msg::Cancel),
            44.,
            ui.btn,
            ui.tr("Cancel  Esc"),
        ))
        .push(key(
            ui.tr("OK"),
            Some(Msg::Create),
            44.,
            ui.active,
            ui.tr("OK  Return"),
        ))
        .spacing(10);
    let panel = container(column![
        text(if ed.is_bar() {
            ui.tr("Whammy bar")
        } else {
            ui.tr("Bend")
        })
        .size(17)
        .font(BOLD)
        .height(40),
        row![menu, chart].spacing(9),
        space().height(26),
        footer
    ])
    .padding(12)
    .width(533)
    .style(move |_| container::Style {
        background: Some(ui.base.into()),
        text_color: Some(ui.white),
        border: border::rounded(12),
        ..Default::default()
    });
    container(panel)
        .center(Fill)
        .style(move |_| container::background(Color::from_rgba(0., 0., 0., 0.5)))
        .into()
}

fn segment(f: &mut Frame, a: Point, b: Point, color: Color, size: f32) {
    if a == b {
        return;
    }
    let line = Stroke::default().with_color(color);
    if a.y == b.y {
        let mut dash = line.with_width(if size > 3. { 2. } else { 1. });
        dash.line_dash.segments = if size > 3. { &[6., 2.] } else { &[2., 1.] };
        f.stroke(&Path::line(a, b), dash);
        return;
    }
    let path = Path::new(|p| {
        p.move_to(a);
        p.quadratic_curve_to(Point::new(b.x, a.y), b);
    });
    f.stroke(&path, line);
    let h = (a.y - b.y).signum() * size * 2.;
    f.fill(
        &Path::new(|p| {
            p.move_to(b);
            p.line_to(Point::new(b.x - size, b.y + h));
            p.line_to(Point::new(b.x + size, b.y + h));
            p.close();
        }),
        color,
    );
}

struct Icon(Shape, Color);
impl canvas::Program<Msg> for Icon {
    type State = ();
    fn draw(
        &self,
        _: &(),
        r: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut f = Frame::new(r, bounds.size());
        let mut draw =
            |x, y, u, v| segment(&mut f, Point::new(x, y), Point::new(u, v), self.1, 2.5);
        match self.0 {
            Bar(Dip) => {
                draw(4., 2., 14., 18.);
                draw(15., 18., 25., 2.);
            }
            Bar(InvertedDip) => {
                draw(4., 18., 14., 2.);
                draw(15., 2., 25., 18.);
            }
            Bar(Dive) => draw(6., 8., 23., 18.),
            Bar(ReleaseUp) => draw(6., 18., 23., 8.),
            Bar(Rise) => draw(6., 12., 23., 2.),
            Bar(ReleaseDown) => draw(6., 2., 23., 12.),
            BendUp => draw(9., 18., 18., 2.),
            Release => draw(9., 2., 18., 18.),
            BendRelease => {
                draw(6., 18., 12., 2.);
                draw(14., 2., 21., 18.);
            }
            Hold => draw(8., 10., 23., 10.),
            Prebend => draw(15., 18., 15., 2.),
            PrebendBend => {
                draw(9., 18., 9., 8.);
                draw(12., 14., 21., 2.);
            }
            PrebendRelease => {
                draw(9., 18., 9., 2.);
                draw(12., 2., 21., 18.);
            }
        }
        vec![f.into_geometry()]
    }
}

struct Plot<'a>(&'a Editor);
#[derive(Default)]
struct DragState {
    position: Option<Point>,
    index: Option<usize>,
}
impl Plot<'_> {
    fn range(&self) -> f32 {
        if self.0.is_bar() { 36. } else { 12. }
    }
    fn y(&self, value: i16) -> f32 {
        19. + (12. - f32::from(value)).clamp(0., self.range()) * 200. / self.range()
    }
    fn screen(&self, p: &BendPoint) -> Point {
        Point::new(30. + f32::from(p.position) * 290. / 60., self.y(p.value))
    }
    fn handle(&self, p: Point) -> Option<usize> {
        self.0
            .points
            .iter()
            .enumerate()
            .filter(|(i, _)| self.0.shape != Hold && (*i > 0 || self.0.shape != Prebend))
            .map(|(i, q)| (i, self.screen(q).distance(p)))
            .filter(|(_, d)| *d < 9.)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }
}

impl canvas::Program<Msg> for Plot<'_> {
    type State = DragState;
    fn update(
        &self,
        state: &mut DragState,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Msg>> {
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let p = mouse::Cursor::Available(state.position.or(cursor.position())?)
                    .position_in(bounds)?;
                state.index = self.handle(p);
                state.index?;
                return Some(Action::capture());
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                // Iced may batch a full gesture with the same final cursor on every event.
                state.position = Some(*position);
                let i = state.index?;
                let x = ((position.x - bounds.x - 30.) * 60. / 290.)
                    .round()
                    .clamp(0., 60.) as u8;
                let y = (12. - (position.y - bounds.y - 19.) * self.range() / 200.).round() as i16;
                return Some(Action::publish(Msg::BendEdit(Drag(i, x, y))).and_capture());
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                state.index.take()?;
                return Some(Action::capture());
            }
            Event::Window(iced::window::Event::Unfocused)
            | Event::Mouse(mouse::Event::CursorLeft) => *state = DragState::default(),
            _ => {}
        }
        None
    }
    fn mouse_interaction(
        &self,
        s: &DragState,
        b: Rectangle,
        c: mouse::Cursor,
    ) -> mouse::Interaction {
        if s.index.is_some() {
            mouse::Interaction::Grabbing
        } else if c.position_in(b).and_then(|p| self.handle(p)).is_some() {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        s: &DragState,
        r: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        c: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let ui = colors(theme);
        let mut f = Frame::new(r, bounds.size());
        f.fill_rectangle(Point::ORIGIN, bounds.size(), ui.dark);
        let grid = ui.tab;
        let step = if self.0.is_bar() { 2 } else { 1 };
        for i in (0..=self.range() as i16).step_by(step) {
            let value = 12 - i;
            let y = self.y(value);
            let mut stroke = Stroke::default().with_color(if value == 0 { ui.white } else { grid });
            if value % (step as i16 * 2) != 0 {
                stroke.line_dash.segments = &[3., 1.];
            } else {
                let label = if self.0.is_bar() {
                    (value / 4).to_string()
                } else {
                    ["0", "½", "1", "1 ½", "2", "2 ½", "3"][value as usize / 2].to_owned()
                };
                for x in [4., 323.] {
                    f.fill_text(canvas::Text {
                        content: label.clone(),
                        position: Point::new(x, y),
                        align_y: Center.into(),
                        size: 11.into(),
                        color: ui.dim,
                        ..Default::default()
                    });
                }
            }
            f.stroke(&Path::line(Point::new(30., y), Point::new(320., y)), stroke);
        }
        for x in [30., 320.] {
            f.stroke(
                &Path::line(Point::new(x, 19.), Point::new(x, 219.)),
                Stroke::default().with_color(grid),
            );
        }
        let hover = s
            .index
            .or_else(|| c.position_in(bounds).and_then(|p| self.handle(p)));
        let mut a = Point::new(
            30.,
            if self.0.tied || self.0.is_bar() {
                self.screen(&self.0.points[0]).y
            } else {
                219.
            },
        );
        for (i, p) in self.0.points.iter().enumerate() {
            let b = self.screen(p);
            if self.0.shape != Hold && (i != 0 || self.0.shape != Prebend) {
                let hot = Some(i) == hover;
                f.fill(
                    &Path::circle(b, if hot { 7. } else { 5. }),
                    if hot { ui.white } else { ui.accent },
                );
            }
            if self.0.is_bar() {
                f.stroke(
                    &Path::line(a, b),
                    Stroke::default().with_color(ui.white).with_width(1.6),
                );
            } else {
                segment(&mut f, a, b, ui.white, 5.);
            }
            a = b;
        }
        segment(&mut f, a, Point::new(320., a.y), ui.white, 5.);
        vec![f.into_geometry()]
    }
}
