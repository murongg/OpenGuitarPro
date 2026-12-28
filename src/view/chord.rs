use super::*;
use crate::chord::{Action, Editor, ROOTS, Sizing, TYPES, parse};
use canvas::{Frame, Path, Stroke};
use cecilia_core::{Chord, ChordDisplay};
use iced::{Point, Rectangle, Renderer, Size, mouse, widget::column};
use std::borrow::Cow;

struct Diagram<'a> {
    style: cecilia_core::FingeringStyle,
    shape: Cow<'a, Chord>,
    offset: u8,
    tuning: Option<Cow<'a, [u8]>>,
}

struct Grid {
    left: f32,
    top: f32,
    dx: f32,
    dy: f32,
}

impl Diagram<'_> {
    fn grid(&self, size: Size) -> Grid {
        let n = self.shape.frets.len().max(1) as f32;
        let dy = size.height / 8.7;
        let dx = (dy * 0.84).min(size.width / (n + 1.8));
        Grid {
            left: (size.width - (n - 1.) * dx) / 2.,
            top: dy * 2.27,
            dx,
            dy,
        }
    }

    fn hit(&self, size: Size, point: Point) -> Option<Action> {
        let n = self.tuning.as_ref()?.len();
        let g = self.grid(size);
        // Diagrams run bass to treble; the score indexes from the highest string.
        let col = ((point.x - g.left) / g.dx).round();
        let row = ((point.y - g.top) / g.dy).floor();
        if !(0.0..n as f32).contains(&col) || !(-1.0..5.0).contains(&row) {
            return None;
        }
        let fret = if row < 0. {
            0
        } else {
            self.offset + row as u8 + 1
        };
        Some(Action::Finger(n - 1 - col as usize, fret))
    }
}

impl canvas::Program<Msg> for Diagram<'_> {
    type State = ();
    fn update(
        &self,
        _: &mut (),
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<iced::widget::Action<Msg>> {
        let canvas::Event::Mouse(mouse::Event::ButtonPressed(button)) = event else {
            return None;
        };
        let hit = self.hit(bounds.size(), cursor.position_in(bounds)?)?;
        let action = match (button, hit) {
            (mouse::Button::Left, action) => action,
            (mouse::Button::Right, Action::Finger(i, f))
                if f > 0 && self.shape.frets[i] == Some(f) =>
            {
                Action::PickFinger(i as u8)
            }
            _ => return None,
        };
        Some(iced::widget::Action::publish(Msg::Diagram(action)).and_capture())
    }
    fn mouse_interaction(
        &self,
        _: &(),
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if cursor
            .position_in(bounds)
            .and_then(|p| self.hit(bounds.size(), p))
            .is_some()
        {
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
        let Some(tuning) = self.tuning.as_deref() else {
            // The summary and the library use the very same outlines as print.
            let mut page = cecilia_engrave::display::Page::default();
            cecilia_engrave::layout::diagrams::draw_styled(
                &mut page,
                &self.shape,
                kurbo::Rect::new(0., 0., bounds.width.into(), bounds.height.into()),
                self.style,
            );
            for item in &page.items {
                crate::sheet::paint_item(&mut frame, item);
            }
            return vec![frame.into_geometry()];
        };
        let g = self.grid(bounds.size());
        let n = self.shape.frets.len();
        let ink = Color::BLACK;
        let line = |frame: &mut Frame, x, y, x2, y2, width| {
            frame.stroke(
                &Path::line(Point::new(x, y), Point::new(x2, y2)),
                Stroke::default().with_color(ink).with_width(width),
            );
        };
        let print = |frame: &mut Frame, content: String, x, y, size: f32, color| {
            frame.fill_text(canvas::Text {
                content,
                position: Point::new(x, y),
                size: size.into(),
                color,
                font: SERIF,
                align_x: iced::alignment::Horizontal::Center.into(),
                align_y: iced::alignment::Vertical::Center,
                ..Default::default()
            });
        };
        let width = g.dx * n.saturating_sub(1) as f32;
        let right = g.left + width;
        let top = g.top;
        let floor = top + 5. * g.dy;
        let thin = 0.9;
        print(
            &mut frame,
            clip(&self.shape.name, 22),
            bounds.width / 2.,
            0.65 * g.dy,
            22.,
            ink,
        );
        for i in 0..=5 {
            let y = top + i as f32 * g.dy;
            line(
                &mut frame,
                g.left,
                y,
                right,
                y,
                if i == 0 && self.offset == 0 {
                    g.dy * 0.22
                } else {
                    thin
                },
            );
        }
        if self.offset > 0 {
            print(
                &mut frame,
                self.offset.saturating_add(1).to_string(),
                g.left - 0.83 * g.dx,
                top + g.dy * 0.5,
                14.,
                ink,
            );
        }
        let formula = parse(&self.shape.name);
        let root = formula.map(|f| f.root);
        let names = formula.map_or(&ROOTS, |f| f.pitches());
        let matched = formula.filter(|f| f.matches_shape(tuning, &self.shape));
        for (i, f) in self.shape.frets.iter().enumerate() {
            let x = right - i as f32 * g.dx;
            line(&mut frame, x, top, x, floor, thin);
            let r = g.dx * 0.335;
            let y = top - 0.64 * g.dy;
            let mut color = ink;
            if let Some(fret) = f {
                let pc = (tuning[i] as usize + *fret as usize) % 12;
                if root == Some(pc) {
                    color = color!(0x86581d);
                }
                print(
                    &mut frame,
                    matched.and_then(|f| f.spelling(pc)).map_or_else(
                        || names[pc].into(),
                        |(step, alter)| crate::pitch::class_name(step, alter),
                    ),
                    x,
                    floor
                        + if self.shape.fingers.is_empty() {
                            0.6
                        } else {
                            1.08
                        } * g.dy,
                    13.,
                    color,
                );
            }
            match f {
                None => {
                    line(&mut frame, x - r, y - r, x + r, y + r, thin * 1.8);
                    line(&mut frame, x - r, y + r, x + r, y - r, thin * 1.8);
                }
                Some(0) => frame.stroke(
                    &Path::circle(Point::new(x, y), r),
                    Stroke::default().with_color(color).with_width(thin * 1.8),
                ),
                Some(f) if *f > self.offset && *f - self.offset <= 5 => {
                    let cy = top + ((*f - self.offset) as f32 - 0.5) * g.dy;
                    frame.fill(&Path::circle(Point::new(x, cy), r * 1.2), color);
                }
                Some(f) => print(&mut frame, f.to_string(), x, y, 13., ink),
            }
        }
        for b in &self.shape.barres {
            let a = usize::from(b.first_string);
            let z = usize::from(b.last_string);
            if a < n
                && z < n
                && a != z
                && let Some(fret @ 1..=5) = b.fret.checked_sub(self.offset)
            {
                let y = top + (f32::from(fret) - 0.5) * g.dy;
                line(
                    &mut frame,
                    right - a as f32 * g.dx,
                    y,
                    right - z as f32 * g.dx,
                    y,
                    0.68 * g.dx,
                );
            }
        }
        for (&s, &finger) in &self.shape.fingers {
            let Some(&label) = self.style.left().get(usize::from(finger)) else {
                continue;
            };
            let Some(Some(fret)) = self.shape.frets.get(usize::from(s)) else {
                continue;
            };
            let x = right - f32::from(s) * g.dx;
            if let Some(row @ 1..=5) = fret.checked_sub(self.offset) {
                let y = top + (f32::from(row) - 0.5) * g.dy;
                print(&mut frame, label.to_string(), x, y, g.dx * 0.62, ui.white);
            }
            print(
                &mut frame,
                label.to_string(),
                x,
                floor + 0.46 * g.dy,
                13.,
                ink,
            );
        }
        if let Some(Action::Finger(i, f)) = cursor
            .position_in(bounds)
            .and_then(|p| self.hit(bounds.size(), p))
        {
            let y = if f == 0 {
                top - 0.64 * g.dy
            } else {
                top + (f - self.offset) as f32 * g.dy - g.dy / 2.
            };
            frame.stroke(
                &Path::circle(Point::new(right - i as f32 * g.dx, y), g.dx * 0.46),
                Stroke::default().with_color(ui.tab).with_width(1.5),
            );
        }
        vec![frame.into_geometry()]
    }
}

// The library and picker must still let the user identify a completely hidden chord.
fn preview(shape: &Chord) -> Cow<'_, Chord> {
    let mut full = Cow::Borrowed(shape);
    if shape.display != Default::default() {
        full.to_mut().display = Default::default();
    }
    full
}

pub(super) fn controls(ui: Ui, size: Sizing, open: bool) -> El<'static> {
    let toggle = button(row![
        text(ui.tr("Chord diagram size and spacing"))
            .size(13)
            .width(Fill),
        text(if open { "▾" } else { "▸" }).size(13),
    ])
    .width(Fill)
    .padding(5)
    .style(paint(ui.dark, 5.))
    .on_press(Msg::DiagramControls);
    if !open {
        return toggle.into();
    }
    let line = |title, value: String, control: El<'static>| {
        row![
            label(title),
            control,
            text(value)
                .size(12)
                .width(37)
                .align_x(iced::alignment::Horizontal::Right)
        ]
        .spacing(6)
        .align_y(Center)
    };
    column![
        toggle,
        line(
            ui.tr("Header size"),
            format!("{}%", size.header),
            slider(50..=200, size.header, move |header| Msg::DiagramSizing(
                Sizing { header, ..size }
            ))
            .step(5u16)
            .into()
        ),
        line(
            ui.tr("Header gap"),
            format!("{:.1}", size.gap()),
            slider(0..=30, size.spacing, move |spacing| Msg::DiagramSizing(
                Sizing { spacing, ..size }
            ))
            .into()
        ),
        line(
            ui.tr("Beat size"),
            format!("{}%", size.beat),
            slider(50..=200, size.beat, move |beat| Msg::DiagramSizing(
                Sizing { beat, ..size }
            ))
            .step(5u16)
            .into()
        ),
        row![
            label(ui.tr("This tab only")),
            space().width(Fill),
            key(
                ui.tr("Reset value"),
                Some(Msg::DiagramSizing(Sizing::default())),
                54.,
                ui.btn,
                ui.tr("Restore diagram size and spacing")
            )
        ]
        .align_y(Center)
    ]
    .spacing(9)
    .into()
}

fn thumbnail(shape: Cow<'_, Chord>, scale: f32, style: cecilia_core::FingeringStyle) -> El<'_> {
    canvas(Diagram {
        offset: shape.first_fret,
        style,
        shape,
        tuning: None,
    })
    .width(74. * scale)
    .height(82. * scale)
    .into()
}

pub(super) fn header(
    ui: Ui,
    shapes: &[Chord],
    sizing: Sizing,
    style: cecilia_core::FingeringStyle,
    zoom: f32,
) -> Option<El<'_>> {
    let mut shown = shapes
        .iter()
        .enumerate()
        .filter(|(_, c)| c.shows_diagram())
        .peekable();
    shown.peek()?;
    let scale = sizing.header_scale() as f32 * zoom;
    let mut items = row![].spacing(6. * sizing.gap() as f32 * zoom);
    for (i, c) in shown {
        items = items.push(
            tooltip(
                button(thumbnail(Cow::Borrowed(c), scale, style))
                    .padding(0)
                    .on_press(Msg::HeaderChord(i))
                    .style(move |_, s| button::Style {
                        background: matches!(s, button::Status::Hovered | button::Status::Pressed)
                            .then_some(ui.paper_highlight().into()),
                        border: border::rounded(4),
                        ..Default::default()
                    }),
                text(ui.tr("Edit the selected chord or jump to its first occurrence")).size(12),
                iced::widget::tooltip::Position::Bottom,
            )
            .style(move |_| container::background(ui.black).color(ui.white)),
        );
    }
    Some(
        container(
            scrollable(items)
                .horizontal()
                .height(82. * scale + 11. * zoom),
        )
        .center_x(Fill)
        .into(),
    )
}

fn tiles<'a>(ui: Ui, ed: &'a Editor) -> El<'a> {
    let library = ed.library;
    let (shapes, active) = if library {
        (&ed.used, Cow::Borrowed(&ed.shape))
    } else {
        (&ed.choices, preview(&ed.shape))
    };
    let mut grid = column![].spacing(4);
    let cols = if library { 6 } else { 4 };
    for (i, group) in shapes.chunks(cols).enumerate() {
        let mut line = row![].spacing(4);
        let show_omissions = library && group.iter().any(|c| c.omitted != 0);
        for (j, c) in group.iter().enumerate() {
            let action = if library {
                Action::Use(c.clone())
            } else {
                Action::Candidate(i * cols + j)
            };
            let mut image = thumbnail(preview(c), 1., ed.fingerings);
            if library && !c.display.diagram {
                image = iced::widget::stack![
                    image,
                    container(space())
                        .width(Fill)
                        .height(Fill)
                        .style(move |_| container::background(ui.white.scale_alpha(0.38))),
                ]
                .into();
            }
            let mut tile = column![image].align_x(Center);
            if library {
                let d = c.display;
                let caption = match (d.name, d.diagram, d.fingering) {
                    (false, false, _) => ui.tr("Hidden"),
                    (true, false, _) => ui.tr("Name only"),
                    (false, true, false) => ui.tr("Diagram only"),
                    (false, true, true) => ui.tr("Diagram · Fingers"),
                    (true, true, false) => ui.tr("Name · Diagram"),
                    (true, true, true) => ui.tr("Show all"),
                };
                tile = tile.push(text(caption).size(11).color(ui.dark));
                if show_omissions {
                    let omitted = parse(&c.name)
                        .filter(|_| c.omitted != 0)
                        .map(|f| {
                            crate::chord::Formula::omissions(
                                ui.lang,
                                &f.components(&ed.tuning_for(c), c),
                            )
                        })
                        .unwrap_or_default();
                    tile = tile.push(text(omitted).size(10).width(74).center().color(ui.btn));
                }
            }
            line = line.push(
                button(tile)
                    .padding(2)
                    .on_press(Msg::Diagram(action))
                    .style(tile_style(ui.palette, c == active.as_ref())),
            );
        }
        grid = grid.push(line);
    }
    slim(grid)
        .width(Fill)
        .height(if library { 268 } else { 90 })
        .into()
}

fn body(ui: Ui, ed: &Editor) -> El<'_> {
    use Action::*;
    if ed.library {
        let content: El = if ed.used.is_empty() {
            container(label(
                ui.tr("No chords on this track. Add a diagram to reuse it here."),
            ))
            .center(Fill)
            .height(110)
            .into()
        } else {
            tiles(ui, ed)
        };
        return column![
            row![
                text(ui.tr("Diagram library")).size(18).font(BOLD),
                space().width(Fill),
                key(
                    ui.tr("＋ New diagram"),
                    Some(Msg::Diagram(New)),
                    96.,
                    ui.active,
                    ui.tr("New chord diagram")
                )
            ]
            .align_y(Center),
            content,
            row![
                space().width(Fill),
                key(
                    ui.tr("Close window"),
                    Some(Msg::Cancel),
                    66.,
                    ui.btn,
                    ui.tr("Close  Esc")
                )
            ]
        ]
        .spacing(16)
        .into();
    }
    let display = ed.shape.display;
    let parsed = parse(&ed.shape.name);
    let formula = parsed.unwrap_or_default();
    let bass = formula.sounding_bass(&ed.tuning_for(&ed.shape), &ed.shape);
    let inversion = parsed.and_then(|f| f.with_bass(bass).inversion());
    let parts = parsed
        .map(|f| f.components(&ed.tuning_for(&ed.shape), &ed.shape))
        .unwrap_or_default();
    let help = if parts.is_empty() {
        ui.tr("Click × for open string. Click a fret to toggle. Right-click a dot to choose a finger.")
            .to_owned()
    } else {
        let omitted = crate::chord::Formula::omissions(ui.lang, &parts);
        let hint = if omitted.is_empty() {
            ui.tr("Right-click to assign a finger")
        } else {
            &omitted
        };
        let count = ui
            .lang
            .format("Voicings · {}", &[format_args!("{}", ed.choices.len())]);
        format!("{count}\n{hint}")
    };
    let names = formula.pitches();
    let pitch = move |name| names.iter().position(|&n| n == name).unwrap();
    let types = TYPES
        .iter()
        .map(|(s, _)| if s.is_empty() { ui.tr("Major") } else { *s })
        .collect::<Vec<_>>();
    let current_type = parsed.map(|f| types[f.kind]);
    let mut extensions = row![].spacing(4);
    for (i, degree) in ["7", "9", "11", "13"].into_iter().enumerate() {
        let value = formula.extension(i);
        extensions = extensions.push(key(
            degree,
            value.map(|f| Msg::Diagram(Build(f))),
            if i == 0 { 44. } else { 31. },
            if parsed.is_some() && parsed == value {
                ui.active
            } else {
                ui.btn
            },
            [
                ui.tr("Seventh chords"),
                ui.tr("9th"),
                ui.tr("11th"),
                ui.tr("13th"),
            ][i],
        ));
    }
    let inversions: El = if TYPES[formula.kind].1.len() > 4 {
        let choices = TYPES[formula.kind]
            .1
            .iter()
            .enumerate()
            .map(|(i, _)| {
                let f = formula.inverted(i).unwrap();
                let bass = f.pitches()[f.bass];
                if i == 0 {
                    ui.lang.format("Root {bass}", &[format_args!("{}", bass)])
                } else {
                    format!("#{i}   {bass}")
                }
            })
            .collect::<Vec<_>>();
        let current = inversion.map(|i| choices[i].clone());
        pick_list(choices.clone(), current, move |s| {
            let i = choices.iter().position(|v| v == &s).unwrap();
            Msg::Diagram(Build(formula.inverted(i).unwrap()))
        })
        .placeholder(ui.tr("Custom bass"))
        .width(149)
        .padding([3, 5])
        .text_size(14)
        .into()
    } else {
        let mut inversions = row![].spacing(4);
        for (i, label) in [ui.tr("Root position"), "#1", "#2", "#3"]
            .into_iter()
            .enumerate()
        {
            let value = formula.inverted(i);
            let selected = inversion == Some(i);
            inversions = inversions.push(key(
                label,
                value.map(|f| Msg::Diagram(Build(f))),
                if i == 0 { 44. } else { 31. },
                if selected {
                    ui.active
                } else if value.is_some() {
                    ui.btn
                } else {
                    ui.dark
                },
                [
                    ui.tr("Root in bass"),
                    ui.tr("First inversion"),
                    ui.tr("Second inversion"),
                    ui.tr("Third inversion"),
                ][i],
            ));
        }
        inversions.into()
    };
    let options = column![
        row![
            text(ui.tr("Chord")).size(19).font(BOLD),
            space().width(Fill),
            text(ui.lang.format(
                "Bar {} · Voice {}",
                &[
                    format_args!("{}", ed.selected.beat.bar + 1),
                    format_args!("{}", ed.selected.beat.voice + 1)
                ]
            ))
            .size(12)
            .color(ui.dim)
        ]
        .align_y(Center),
        row![
            label(ui.tr("Root")),
            pick_list(&names[..], parsed.map(|f| names[f.root]), move |n| {
                Msg::Diagram(Build(formula.shift((pitch(n) + 12 - formula.root) % 12)))
            })
            .width(149)
            .text_size(14)
        ]
        .spacing(12)
        .align_y(Center),
        row![
            label(ui.tr("Type")),
            pick_list(types.clone(), current_type, move |s| Msg::Diagram(Build(
                formula.with_kind(types.iter().position(|&t| t == s).unwrap())
            )))
            .width(149)
            .text_size(14)
        ]
        .spacing(12)
        .align_y(Center),
        row![
            label(ui.tr("Low")),
            pick_list(&names[..], parsed.map(|_| names[bass]), move |n| {
                Msg::Diagram(Build(formula.with_bass(pitch(n))))
            })
            .width(149)
            .text_size(14)
        ]
        .spacing(12)
        .align_y(Center),
        row![label(ui.tr("Inversion")), inversions]
            .spacing(12)
            .align_y(Center),
        row![label(ui.tr("Extension")), extensions]
            .spacing(12)
            .align_y(Center),
        row![
            key(
                "−",
                (ed.offset > 0).then(|| Msg::Diagram(Position(ed.offset - 1))),
                28.,
                ui.btn,
                ui.tr("Move down the neck")
            ),
            text(ui.lang.format(
                "Frets {}–{}",
                &[
                    format_args!("{}", ed.offset + 1),
                    format_args!("{}", ed.offset + 5)
                ]
            ))
            .size(13)
            .width(80)
            .center(),
            key(
                "+",
                (ed.offset < ed.limit.saturating_sub(5))
                    .then(|| Msg::Diagram(Position(ed.offset + 1))),
                28.,
                ui.btn,
                ui.tr("Move up the neck")
            )
        ]
        .spacing(5)
        .align_y(Center),
        text(help).size(13).color(ui.dim),
        label(ui.tr("Score display")),
        row![
            checkbox(display.name)
                .label(ui.tr("Name"))
                .size(14)
                .text_size(13)
                .on_toggle(move |name| Msg::Diagram(Display(ChordDisplay { name, ..display }))),
            checkbox(display.diagram)
                .label(ui.tr("Diagram"))
                .size(14)
                .text_size(13)
                .on_toggle(move |diagram| Msg::Diagram(Display(ChordDisplay {
                    diagram,
                    ..display
                }))),
            checkbox(display.fingering)
                .label(ui.tr("Fingering"))
                .size(14)
                .text_size(13)
                .on_toggle_maybe(display.diagram.then_some(move |fingering| Msg::Diagram(
                    Display(ChordDisplay {
                        fingering,
                        ..display
                    })
                )))
        ]
        .spacing(12),
        checkbox(ed.writes_notes())
            .label(ui.tr("Apply voicing to beat"))
            .text_size(13)
            .on_toggle(|v| Msg::Diagram(Write(v))),
        label(if ed.writes_notes() {
            ui.tr("Replace notes on this beat")
        } else {
            ui.tr("Keep beat notes")
        }),
        space().height(Fill),
        row![
            key(
                ui.tr("Reset value"),
                Some(Msg::Diagram(Reset)),
                62.,
                ui.btn,
                ui.tr("Clear diagram")
            ),
            if !ed.shape.barres.is_empty() {
                key(
                    ui.tr("Remove barre"),
                    Some(Msg::Diagram(ToggleBarre)),
                    112.,
                    ui.active,
                    ui.tr("Keep frets"),
                )
            } else {
                let span = ed.barre();
                let title = span.as_ref().map_or_else(
                    || ui.tr("Barre").into(),
                    |b| {
                        ui.lang.format(
                            "Barre strings {}–{}",
                            &[
                                format_args!("{}", b.first_string + 1),
                                format_args!("{}", b.last_string + 1),
                            ],
                        )
                    },
                );
                key(
                    title,
                    span.map(|_| Msg::Diagram(ToggleBarre)),
                    112.,
                    ui.btn,
                    ui.tr("Suggest a barre on the same fret"),
                )
            }
        ]
        .spacing(8)
    ]
    .spacing(9)
    .width(196);
    let fretboard = canvas(Diagram {
        shape: Cow::Borrowed(&ed.shape),
        style: ed.fingerings,
        offset: ed.offset,
        tuning: Some(ed.tuning_for(&ed.shape)),
    })
    .width(Fill)
    .height(224);
    let choices: El = if let Some(s) = ed.finger_string {
        let mut buttons = row![].spacing(7);
        for (i, c) in ed.fingerings.left().into_iter().enumerate() {
            let finger = i as u8;
            buttons = buttons.push(key(
                c.to_string(),
                Some(Msg::Diagram(Assign(Some(finger)))),
                40.,
                if ed.shape.fingers.get(&s) == Some(&finger) {
                    ui.active
                } else {
                    ui.btn
                },
                [
                    ui.tr("Thumb"),
                    ui.tr("Index"),
                    ui.tr("Middle finger"),
                    ui.tr("Ring"),
                    ui.tr("Little"),
                ][i],
            ));
        }
        column![
            buttons.push(key(
                ui.tr("Clear"),
                Some(Msg::Diagram(Assign(None))),
                62.,
                ui.btn,
                ui.tr("Clear fingers, keep barre")
            )),
            label(ui.tr("T Thumb  1 Index  2 Middle  3 Ring  4 Little"))
        ]
        .spacing(12)
        .height(90)
        .into()
    } else if ed.choices.is_empty() {
        container(label(ui.tr("Draw a shape on the fretboard")))
            .center_x(Fill)
            .height(90)
            .padding(14)
            .into()
    } else {
        tiles(ui, ed)
    };
    let mut tones = row![].align_y(Center).spacing(4);
    if ed.finger_string.is_none() && !parts.is_empty() {
        for &(degree, present) in &parts {
            let enabled = formula.toggle(&parts, degree).is_some();
            tones = tones.push(
                checkbox(present)
                    .size(13)
                    .spacing(3)
                    .text_size(12)
                    .width(31)
                    .label(degree.to_string())
                    .on_toggle_maybe(enabled.then_some(move |_| Msg::Diagram(Tone(degree)))),
            );
        }
        tones = tones.push(
            button(text(ui.tr("Auto")).size(12).center().width(Fill))
                .width(40)
                .padding(1)
                .on_press(Msg::Diagram(Automatic))
                .style(paint(ui.btn, 4.)),
        );
    }
    let editor = column![
        row![
            text_input(ui.tr("Chord name"), &ed.shape.name)
                .id("chord-name")
                .on_input(|v| Msg::Diagram(Name(v)))
                .on_submit(Msg::Create)
                .size(15)
                .padding(6),
            key(
                "▶",
                ed.has_notes().then_some(Msg::Diagram(Preview)),
                32.,
                ui.btn,
                ui.tr("Play chord")
            )
        ]
        .align_y(Center)
        .spacing(6),
        container(fretboard).style(move |_| container::background(ui.white)),
        row![
            text(if let Some(s) = ed.finger_string {
                ui.lang
                    .format("String {} · Left fingering", &[format_args!("{}", s + 1)])
            } else if !parts.is_empty() {
                ui.tr("Tones").into()
            } else if ed.choices.is_empty() {
                ui.tr("Select").into()
            } else {
                ui.lang
                    .format("Voicings · {}", &[format_args!("{}", ed.choices.len())])
            })
            .size(13)
            .color(if ed.finger_string.is_some() {
                ui.white
            } else {
                ui.dim
            }),
            space().width(Fill),
            tones
        ]
        .align_y(Center),
        choices,
        row![
            key(
                ui.tr("Delete"),
                ed.existing.then_some(Msg::Diagram(Remove)),
                65.,
                ui.btn,
                ui.tr("Remove diagram, keep notes")
            ),
            space().width(Fill),
            key(
                ui.tr("Cancel"),
                Some(Msg::Cancel),
                65.,
                ui.btn,
                ui.tr("Cancel  Esc")
            ),
            key(
                ui.tr("OK"),
                Some(Msg::Create),
                65.,
                ui.active,
                ui.tr("Confirm  Return")
            )
        ]
        .spacing(8)
    ]
    .spacing(10)
    .width(340);
    column![
        row![options, editor].height(433).spacing(24),
        text(clip(&ui.lang.message(&ed.warning), 45))
            .color(color!(0xff967b))
            .size(12)
    ]
    .into()
}

pub(super) fn dialog(ui: Ui, ed: &Editor) -> El<'_> {
    let panel = container(body(ui, ed))
        .padding(20)
        .width(if ed.library { 540. } else { 600. })
        .style(move |_| container::Style {
            background: Some(ui.base.into()),
            text_color: Some(ui.white),
            border: border::rounded(10).color(ui.btn).width(1),
            ..Default::default()
        });
    container(panel)
        .center(Fill)
        .style(move |_| container::background(Color::from_rgba(0., 0., 0., 0.5)))
        .into()
}

// Fingerings are painted directly on the tile and need a light surface on hover.
fn tile_style(ui: Scheme, selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let highlighted =
            selected || matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(
                if highlighted {
                    ui.paper_highlight()
                } else {
                    ui.white
                }
                .into(),
            ),
            text_color: ui.black,
            border: border::rounded(4),
            ..Default::default()
        }
    }
}

#[test]
fn diagram_hover_keeps_dark_fingering_labels_readable() {
    for ui in &crate::appearance::THEMES {
        for status in [button::Status::Hovered, button::Status::Pressed] {
            let style = tile_style(ui, false)(&Theme::Dark, status);
            let Some(iced::Background::Color(fill)) = style.background else {
                panic!()
            };
            assert!(ui.btn.relative_contrast(fill) >= 4.5);
        }
    }
}
