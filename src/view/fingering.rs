use super::*;
use crate::fingering::{Editor, Hand};
use cecilia_core::FingeringStyle;
use iced::{
    Point, Rectangle, Renderer, mouse,
    widget::{
        Action,
        canvas::{Frame, Path, Stroke},
        column,
    },
};

pub(super) fn picker(ui: Ui, ed: &Editor, style: FingeringStyle) -> El<'static> {
    let value = ed.value.filter(|_| !ed.mixed);
    let mut buttons = column![].spacing(4);
    for (i, (symbol, name)) in ed
        .hand
        .symbols(style)
        .into_iter()
        .zip([
            ui.tr("Thumb"),
            ui.tr("Index"),
            ui.tr("Middle finger"),
            ui.tr("Ring"),
            ui.tr("Little"),
        ])
        .enumerate()
    {
        let i = i as u8;
        buttons = buttons.push(
            button(
                row![
                    text(symbol.to_string()).font(BOLD).width(30).size(15),
                    text(name).size(13)
                ]
                .align_y(Center),
            )
            .width(108)
            .padding([4, 12])
            .style(paint(if value == Some(i) { ui.active } else { ui.btn }, 4.))
            .on_press(Msg::Finger(i)),
        );
    }
    let info = if ed.mixed {
        ui.tr("Mixed fingering")
    } else if value.is_none() {
        ui.tr("No fingering")
    } else {
        ""
    };
    column![
        row![
            text(ui.lang.format(
                "String {} · {} notes",
                &[
                    format_args!("{}", ed.string + 1),
                    format_args!("{}", ed.count)
                ]
            ))
            .size(13)
            .color(ui.dim),
            space().width(Fill),
            text(info).size(13).color(ui.dim)
        ],
        row![
            canvas(Diagram {
                hand: ed.hand,
                style,
                preview: false,
                value,
                icon: None
            })
            .width(160)
            .height(164),
            space().width(Fill),
            buttons.push(key(
                ui.tr("Clear ⌫"),
                Some(Msg::Delete),
                108.,
                ui.dark,
                ui.tr("Clear this hand")
            ))
        ]
        .align_y(Center),
    ]
    .spacing(14)
    .into()
}

pub(super) fn icon(hand: Hand, fg: Color) -> El<'static> {
    canvas(Diagram {
        hand,
        style: Default::default(),
        preview: false,
        value: None,
        icon: Some(fg),
    })
    .width(20)
    .height(21)
    .into()
}

struct Diagram {
    style: FingeringStyle,
    preview: bool,
    hand: Hand,
    value: Option<u8>,
    icon: Option<Color>,
}

impl Diagram {
    // Scale coordinates and stroke widths together. Tiny-skia transforms paths only.
    fn scale(&self) -> f32 {
        if self.icon.is_some() { 0.125 } else { 1. }
    }
    fn point(&self, x: f32, y: f32) -> Point {
        let x = if self.hand == Hand::Left { 160. - x } else { x };
        Point::new(x * self.scale(), y * self.scale())
    }
    fn digits(&self) -> [(Point, Point); 5] {
        [
            (17., 84., 60., 132.),
            (51., 32., 54., 88.),
            (81., 16., 81., 85.),
            (111., 26., 108., 85.),
            (140., 51., 134., 97.),
        ]
        .map(|(x, y, u, v)| (self.point(x, y), self.point(u, v)))
    }
    fn hit(&self, bounds: Rectangle, cursor: mouse::Cursor) -> Option<u8> {
        if self.icon.is_some() || self.preview {
            return None;
        }
        let p = cursor.position_in(bounds)?;
        self.digits()
            .iter()
            .position(|&(a, b)| {
                let d = b - a;
                let t = (((p.x - a.x) * d.x + (p.y - a.y) * d.y) / (d.x * d.x + d.y * d.y))
                    .clamp(0., 1.);
                p.distance(a + d * t) <= 13.
            })
            .map(|i| i as u8)
    }
}

impl canvas::Program<Msg> for Diagram {
    type State = ();
    fn update(
        &self,
        _: &mut (),
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Msg>> {
        if matches!(
            event,
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
        ) {
            return Some(Action::publish(Msg::Finger(self.hit(bounds, cursor)?)).and_capture());
        }
        None
    }
    fn mouse_interaction(
        &self,
        _: &(),
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if self.hit(bounds, cursor).is_some() {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let ui = colors(theme);
        let mut frame = Frame::new(renderer, bounds.size());
        let base = self.icon.unwrap_or(ui.btn);
        let hover = self.hit(bounds, cursor);
        let p = |x, y| self.point(x, y);
        for (i, (tip, end)) in self.digits().into_iter().enumerate() {
            let ink = if self.value == Some(i as u8) {
                ui.accent
            } else if hover == Some(i as u8) {
                ui.tab
            } else {
                base
            };
            frame.stroke(
                &Path::line(tip, end),
                Stroke::default()
                    .with_width(23. * self.scale())
                    .with_color(ink)
                    .with_line_cap(canvas::LineCap::Round),
            );
            if self.icon.is_none() {
                frame.fill_text(canvas::Text {
                    content: self.hand.symbols(self.style)[i].to_string(),
                    font: BOLD,
                    position: tip,
                    align_x: Center.into(),
                    align_y: Center.into(),
                    size: 14.into(),
                    color: if ink == ui.accent { ui.black } else { ui.white },
                    ..Default::default()
                });
            }
        }
        let palm = Path::new(|path| {
            path.move_to(p(42., 76.));
            path.line_to(p(145., 82.));
            path.quadratic_curve_to(p(149., 125.), p(119., 154.));
            path.line_to(p(66., 154.));
            path.quadratic_curve_to(p(38., 131.), p(42., 76.));
            path.close();
        });
        frame.fill(&palm, base);
        vec![frame.into_geometry()]
    }
}

pub(super) fn settings(ui: Ui, style: FingeringStyle) -> El<'static> {
    let preview = |hand, title: &'static str| {
        column![
            text(title).size(14).font(BOLD),
            canvas(Diagram {
                hand,
                style,
                preview: true,
                value: None,
                icon: None
            })
            .width(160)
            .height(162)
        ]
        .width(Fill)
        .align_x(Center)
        .spacing(10)
    };
    let choices = |title: &'static str, hand, options: &[[char; 5]]| {
        let mut choices = row![label(title), space().width(Fill)]
            .spacing(5)
            .align_y(Center);
        for (i, symbols) in options.iter().enumerate() {
            let next = match hand {
                Hand::Left => FingeringStyle {
                    left: i as u8,
                    ..style
                },
                Hand::Right => FingeringStyle {
                    right: i as u8,
                    ..style
                },
            };
            choices = choices.push(key(
                symbols.iter().collect::<String>(),
                Some(Msg::FingerStyle(next)),
                72.,
                if next == style { ui.active } else { ui.btn },
                ui.tr("Preview fingering symbols"),
            ));
        }
        choices
    };
    column![
        row![
            preview(Hand::Left, ui.tr("Left hand · Fretting")),
            preview(Hand::Right, ui.tr("Right hand · Picking"))
        ],
        choices(ui.tr("Left hand"), Hand::Left, &FingeringStyle::LEFT),
        choices(ui.tr("Right hand"), Hand::Right, &FingeringStyle::RIGHT),
        row![
            label(ui.tr("Use for score and print")),
            space().width(Fill),
            key(
                ui.tr("Defaults"),
                (style != Default::default()).then_some(Msg::FingerStyle(Default::default())),
                84.,
                ui.dark,
                ui.tr("Restore T1234 and pimac")
            )
        ]
        .align_y(Center)
    ]
    .spacing(14)
    .into()
}
