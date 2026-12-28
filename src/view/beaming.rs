use super::*;
use crate::beaming::Action::{self, *};
use cecilia_core::BeamMode::*;
use iced::{Point, Rectangle, Renderer, Size, mouse};

pub(super) fn tools(ui: Ui, app: &App) -> El<'static> {
    let mut tools = row![];
    for (action, tip) in [
        (Mode(Auto), ui.tr("Auto beam")),
        (Mode(Force), ui.tr("Force beam")),
        (Mode(Break), ui.tr("Break beam")),
        (Mode(BreakSecondary), ui.tr("Break secondary beam")),
        (AutoStem, ui.tr("Auto stems")),
        (Invert, ui.tr("Flip stems")),
        (Tuplets, ui.tr("Group identical tuplets")),
    ] {
        let state = app.beaming_state(action);
        let fg = if state == Some(true) {
            ui.selected
        } else if state.is_some() {
            ui.white
        } else {
            ui.dim
        };
        let icon = canvas(Icon(action, fg)).width(Fill).height(Fill);
        let btn = button(icon)
            .width(Fill)
            .height(26)
            .padding(0)
            .style(paint(
                if state == Some(true) {
                    ui.active
                } else {
                    ui.base
                },
                4.,
            ))
            .on_press_maybe(state.map(|_| Msg::Beaming(action)));
        tools = tools.push(
            tooltip(btn, text(tip).size(12), Position::FollowCursor)
                .style(|t| container::background(colors(t).black)),
        );
    }
    tools.into()
}

struct Icon(Action, Color);
impl canvas::Program<Msg> for Icon {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut f = canvas::Frame::new(renderer, bounds.size());
        let k = (bounds.width / 25.).min(1.);
        f.translate(iced::Vector::new(bounds.width / 2., bounds.height / 2.));
        f.scale(k);
        let Self(action, c) = *self;
        let label = |f: &mut canvas::Frame, s: &str, y: f32| {
            f.fill_text(canvas::Text {
                content: s.into(),
                position: Point::new(0., y),
                align_x: Center.into(),
                align_y: Center.into(),
                font: SERIF,
                size: 8.into(),
                color: c,
                ..Default::default()
            });
        };
        let rect = |f: &mut canvas::Frame, x, y, w, h| {
            f.fill_rectangle(Point::new(x, y), Size::new(w, h), c)
        };
        let note = |f: &mut canvas::Frame, x, y, up| {
            rect(f, x, if up { y - 13. } else { y }, 1.3, 13.);
            f.fill(
                &canvas::Path::circle(Point::new(x + if up { -1.4 } else { 2.6 }, y), 2.5),
                c,
            );
        };
        match action {
            Mode(Auto | Force | Break) => {
                let y = if action == Mode(Auto) { 3. } else { 6. };
                for x in [-5., 8.] {
                    note(&mut f, x, y, true);
                }
                if action == Mode(Break) {
                    rect(&mut f, -5., y - 13., 5., 2.4);
                    rect(&mut f, 4., y - 13., 5., 2.4);
                } else {
                    rect(&mut f, -5., y - 13., 14., 2.4);
                }
                if action == Mode(Auto) {
                    label(&mut f, "auto", 9.);
                }
            }
            Mode(BreakSecondary) => {
                for x in [-9., -3., 3., 9.] {
                    rect(&mut f, x, -8., 1.3, 16.);
                }
                rect(&mut f, -9., -8., 19., 2.4);
                for x in [-9., 3.] {
                    rect(&mut f, x, -4., 7., 2.);
                }
            }
            Stem(dir) => note(
                &mut f,
                0.,
                if dir == cecilia_core::StemDir::Up {
                    6.
                } else {
                    -6.
                },
                dir == cecilia_core::StemDir::Up,
            ),
            AutoStem => {
                note(&mut f, -3., 3., true);
                note(&mut f, 2., -8., false);
                label(&mut f, "auto", 9.);
            }
            Invert => {
                note(&mut f, -3., 6., true);
                note(&mut f, 2., -6., false);
                for side in [-1., 1.] {
                    let x = 9. * side;
                    rect(&mut f, x, -5., 1.2, 10.);
                    let arrow = canvas::Path::new(|p| {
                        p.move_to(Point::new(x - 2., 3. * side));
                        p.line_to(Point::new(x + 0.6, 9. * side));
                        p.line_to(Point::new(x + 3., 3. * side));
                        p.close();
                    });
                    f.fill(&arrow, c);
                }
            }
            Tuplets => {
                for x in [-8., 0., 8.] {
                    note(&mut f, x, 8., true);
                }
                rect(&mut f, -8., -5., 17., 2.);
                label(&mut f, "3", -9.);
            }
        }
        vec![f.into_geometry()]
    }
}
