use super::*;
use crate::marks::{
    Action::{self, *},
    Draft, Editor,
};
use cecilia_core::StemDir;
use iced::widget::column;

pub(super) fn tools(ui: Ui, a: &App) -> El<'static> {
    let mut group = column![].spacing(4);
    let mut line = row![];
    for items in [
        [
            ("①", StringNumber, ui.tr("String number")),
            ("／", Slash, ui.tr("Slash")),
            ("⌒", Legato, ui.tr("Legato  ⇧H")),
            ("BV", Barre, ui.tr("Barre…  ⇧I")),
            ("rasg.", Rasgueado, ui.tr("Rasgueado…  ⇧R")),
            ("▦", Scale, ui.tr("Scale diagram…  ⇧S")),
        ],
        [
            ("∿", Ornament(1), ui.tr("Upper mordent")),
            ("∤", Ornament(2), ui.tr("Lower mordent")),
            ("∾", Ornament(3), ui.tr("Turn")),
            ("∽", Ornament(4), ui.tr("Inverted turn")),
            ("5", Quintuplet, ui.tr("Quintuplet")),
            ("⌜3⌝", Bracket, ui.tr("Force tuplet bracket")),
        ],
    ] {
        for (label, action, tip) in items {
            if a.drums() && !crate::marks::supports_drums(&action) {
                continue;
            }
            let state = crate::marks::state(a, &action);
            let bg = if state == Some(true) {
                ui.active
            } else {
                ui.base
            };
            let button = if let Ornament(i) = action {
                let chars: &'static [char] = match i {
                    1 => &['\u{e56c}'],
                    2 => &['\u{e56d}'],
                    3 => &['\u{e567}'],
                    _ => &['\u{e568}'],
                };
                button(
                    canvas(super::palette::Glyph(
                        chars,
                        if state == Some(true) {
                            ui.selected
                        } else if state.is_some() {
                            ui.white
                        } else {
                            ui.dim
                        },
                    ))
                    .width(26)
                    .height(24),
                )
                .padding([1, 3])
                .style(paint(bg, 4.))
                .on_press_maybe(state.map(|_| Msg::Mark(action)))
            } else {
                button(text(label).size(13).center().width(32).height(26).color(
                    if state == Some(true) {
                        ui.selected
                    } else if state.is_some() {
                        ui.white
                    } else {
                        ui.dim
                    },
                ))
                .padding(0)
                .style(paint(bg, 4.))
                .on_press_maybe(state.map(|_| Msg::Mark(action)))
            };
            line = line.push(
                tooltip(button, text(tip).size(12), Position::FollowCursor)
                    .style(|t| container::background(colors(t).black)),
            );
        }
        if !a.drums() {
            group = group.push(line);
            line = row![];
        }
    }
    if a.drums() {
        group = group.push(line);
    }
    let stem = |dir| {
        let act = crate::beaming::Action::Stem(dir);
        let state = a.beaming_state(act);
        key(
            if dir == StemDir::Up { "↑" } else { "↓" },
            state.map(|_| Msg::Beaming(act)),
            25.,
            if state == Some(true) {
                ui.active
            } else {
                ui.base
            },
            if dir == StemDir::Up {
                ui.tr("Stems up")
            } else {
                ui.tr("Stems down")
            },
        )
    };
    group
        .push(
            row![
                stem(StemDir::Up),
                stem(StemDir::Down),
                key(
                    ui.tr("Section"),
                    Some(Msg::Marker),
                    116.,
                    if a.doc.score.master_bars[a.bar()].marker.is_some() {
                        ui.active
                    } else {
                        ui.btn
                    },
                    ui.tr("Section…  ⌥⌘+")
                ),
            ]
            .spacing(2),
        )
        .into()
}

fn choice(ui: Ui, s: impl Into<String>, a: Action, active: bool, w: f32) -> El<'static> {
    key(
        s,
        Some(Msg::Mark(a)),
        w,
        if active { ui.active } else { ui.btn },
        ui.tr("Choose"),
    )
}
fn number(ui: Ui, name: &'static str, v: u8, min: u8, max: u8, f: fn(u8) -> Action) -> El<'static> {
    row![
        text(name).size(13).width(66),
        key(
            "−",
            (v > min).then(|| Msg::Mark(f(v - 1))),
            26.,
            ui.btn,
            ui.tr("Decrease")
        ),
        text(v.to_string()).size(14).center().width(26),
        key(
            "+",
            (v < max).then(|| Msg::Mark(f(v + 1))),
            26.,
            ui.btn,
            ui.tr("Increase")
        )
    ]
    .align_y(Center)
    .spacing(3)
    .into()
}
pub(super) fn view(ui: Ui, e: &Editor) -> El<'_> {
    let (title, w, body): (&str, f32, El) = match &e.draft {
        Draft::Clef(c) => {
            let mut types = row![].spacing(5);
            for (i, name) in [
                ui.tr("G2 Treble"),
                ui.tr("F4 Bass"),
                ui.tr("C3 Alto"),
                ui.tr("C4 Tenor"),
            ]
            .into_iter()
            .enumerate()
            {
                types = types.push(choice(
                    ui,
                    name,
                    ClefShape(i as u8),
                    c.shape == i as u8,
                    94.,
                ));
            }
            let mut oct = row![].spacing(5);
            for (v, name) in [
                (2, "15ma"),
                (1, "8va"),
                (0, ui.tr("Normal")),
                (-1, "8vb"),
                (-2, "15mb"),
            ] {
                oct = oct.push(choice(ui, name, Octave(v), c.octave == v, 74.));
            }
            (
                ui.tr("Clef"),
                424.,
                column![
                    types,
                    label(ui.tr("Octave")),
                    oct,
                    label(ui.tr("From this bar, keep sounding pitch"))
                ]
                .spacing(12)
                .into(),
            )
        }
        Draft::Barre(f, h) => (
            ui.tr("Barre chord"),
            296.,
            column![
                row![
                    choice(ui, ui.tr("Full barre"), Half(false), !*h, 125.),
                    choice(ui, ui.tr("Half barre"), Half(true), *h, 125.)
                ]
                .spacing(8),
                number(ui, ui.tr("Fret number"), *f, 1, 36, Fret)
            ]
            .spacing(16)
            .into(),
        ),
        Draft::Rasgueado(k) => {
            let mut rows = column![].spacing(6);
            for (i, chunk) in cecilia_core::RASGUEADOS.chunks(6).enumerate() {
                let mut line = row![].spacing(4);
                for (j, name) in chunk.iter().enumerate() {
                    let idx = (i * 6 + j) as u8;
                    let pattern = match idx {
                        2..=11 if idx.is_multiple_of(2) => ui.tr(" Triplet"),
                        2..=11 => ui.tr("Short-short-long"),
                        _ => "",
                    };
                    line = line.push(choice(
                        ui,
                        format!("{}{pattern}", name.split('_').next().unwrap()),
                        Pattern(idx),
                        idx == *k,
                        88.,
                    ));
                }
                rows = rows.push(line);
            }
            (ui.tr("Rasgueado"), 584., rows.into())
        }
        Draft::Scale {
            diagram: d,
            style,
            label: mark,
        } => {
            let controls = column![
                number(ui, ui.tr("String count"), d.strings, 1, 12, Strings),
                number(ui, ui.tr("Frets"), d.frets, 1, 24, Frets),
                number(ui, ui.tr("First fret"), d.first, 1, 36, First),
                choice(ui, ui.tr("Fret markers"), Markers, d.markers, 148.),
                choice(ui, ui.tr("Stack vertically"), Vertical, d.vertical, 148.),
                text_input(ui.tr("Marker text"), mark)
                    .on_input(|v| Msg::Mark(Label(v)))
                    .size(13)
                    .width(148.),
                row![
                    choice(ui, "●", Style(0), *style == 0, 48.),
                    choice(ui, "○", Style(1), *style == 1, 48.),
                    choice(ui, "■", Style(2), *style == 2, 48.)
                ]
                .spacing(2),
                choice(ui, ui.tr("Clear markers"), Reset, false, 148.)
            ]
            .spacing(8);
            let grid = canvas(Board(d)).width(Fill).height(280);
            (
                ui.tr("Scale diagram"),
                740.,
                column![
                    text_input(ui.tr("Diagram title"), &d.title)
                        .on_input(|v| Msg::Mark(Title(v)))
                        .size(14),
                    row![controls, grid].spacing(12),
                    label(ui.tr(
                        "Click a fret to toggle a marker. First row or column is the open string."
                    ))
                ]
                .spacing(10)
                .into(),
            )
        }
    };
    super::rhythm::panel(
        ui,
        title,
        w,
        body,
        e.existing.then_some(Msg::Mark(Remove)),
        true,
    )
}

struct Board<'a>(&'a cecilia_core::ScaleDiagram);

impl Board<'_> {
    fn spacing(&self, size: iced::Size) -> (f32, f32) {
        let (along, across) = if self.0.vertical {
            (size.height, size.width)
        } else {
            (size.width, size.height)
        };
        (
            (along / (self.0.frets as f32 + 2.)).min(if self.0.vertical { 34. } else { 58. }),
            (across / (self.0.strings as f32 + 1.)).min(28.),
        )
    }
    fn position(&self, size: iced::Size, s: f32, f: f32) -> iced::Point {
        let (dx, dy) = self.spacing(size);
        let x = (f - self.0.frets as f32 / 2.) * dx;
        let y = (s - (self.0.strings - 1) as f32 / 2.) * dy;
        let (x, y) = if self.0.vertical { (-y, x) } else { (x, y) };
        iced::Point::new(size.width / 2. + x, size.height / 2. + y)
    }
    fn hit(&self, b: iced::Rectangle, cursor: iced::mouse::Cursor) -> Option<(u8, u8)> {
        let p = cursor.position_in(b)?;
        let d = p - self.position(b.size(), 0., 0.);
        let (x, y) = if self.0.vertical {
            (d.y, -d.x)
        } else {
            (d.x, d.y)
        };
        let (dx, dy) = self.spacing(b.size());
        let fret = (x / dx).floor() + 1.;
        let string = (y / dy).round();
        (string >= 0.
            && string < self.0.strings as f32
            && fret >= 0.
            && fret <= self.0.frets as f32)
            .then_some((string as u8, fret as u8))
    }
}
impl canvas::Program<Msg> for Board<'_> {
    type State = ();
    fn update(
        &self,
        _: &mut (),
        event: &canvas::Event,
        b: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> Option<iced::widget::Action<Msg>> {
        if !matches!(
            event,
            canvas::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left))
        ) {
            return None;
        }
        let (s, f) = self.hit(b, cursor)?;
        Some(iced::widget::Action::publish(Msg::Mark(Point(s, f))).and_capture())
    }
    fn mouse_interaction(
        &self,
        _: &(),
        b: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> iced::mouse::Interaction {
        if self.hit(b, cursor).is_some() {
            iced::mouse::Interaction::Pointer
        } else {
            Default::default()
        }
    }
    fn draw(
        &self,
        _: &(),
        r: &iced::Renderer,
        theme: &Theme,
        b: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let ui = colors(theme);
        use canvas::{Path, Stroke};
        let d = self.0;
        let mut frame = canvas::Frame::new(r, b.size());
        frame.fill_rectangle(iced::Point::ORIGIN, b.size(), PAPER);
        let at = |s, f| self.position(b.size(), s, f);
        let last = (d.strings - 1) as f32;
        let ink = color!(0x293040);
        let stroke = Stroke::default().with_color(ink);
        let label = |frame: &mut canvas::Frame, position, content, size: f32, color| {
            frame.fill_text(canvas::Text {
                content,
                position,
                size: size.into(),
                color,
                align_x: Center.into(),
                align_y: Center.into(),
                font: BOLD,
                ..Default::default()
            })
        };
        for s in 0..d.strings {
            frame.stroke(
                &Path::line(at(s as f32, 0.), at(s as f32, d.frets as f32)),
                stroke.with_width(0.8 + 0.12 * s as f32),
            );
        }
        for f in 0..=d.frets {
            frame.stroke(
                &Path::line(at(0., f as f32), at(last, f as f32)),
                stroke.with_width(if f == 0 && d.first == 1 { 5. } else { 1. }),
            );
            let fret = d.first + f.saturating_sub(1);
            if f == 1 || f > 0 && d.markers && matches!(fret % 12, 0 | 3 | 5 | 7 | 9) {
                label(
                    &mut frame,
                    at(last + 0.9, f as f32 - 0.5),
                    fret.to_string(),
                    11.,
                    ink,
                );
            }
        }
        let (dx, dy) = self.spacing(b.size());
        let radius = dx.min(dy) * 0.39;
        if let Some((s, f)) = self.hit(b, cursor) {
            frame.fill(
                &Path::circle(at(s as f32, f as f32 - 0.5), radius + 2.),
                ui.tab,
            );
        }
        for p in &d.points {
            let pt = at(p.string as f32, p.fret as f32 - 0.5);
            let shape = if p.style == 2 {
                Path::rectangle(
                    pt - iced::Vector::new(radius, radius),
                    iced::Size::new(2. * radius, 2. * radius),
                )
            } else {
                Path::circle(pt, radius)
            };
            let hollow = p.style == 1;
            frame.fill(&shape, if hollow { PAPER } else { ink });
            frame.stroke(&shape, stroke.with_width(1.4));
            if !p.label.is_empty() {
                label(
                    &mut frame,
                    pt,
                    p.label.clone(),
                    (radius * 2.4 / (p.label.chars().count() as f32)).min(12.),
                    if hollow { ink } else { ui.white },
                );
            }
        }
        vec![frame.into_geometry()]
    }
}
