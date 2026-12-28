use super::*;
use cecilia_core::Equalizer;
pub(super) mod equalizer;
use iced::{
    Point, Rectangle, Renderer, Size,
    advanced::mouse,
    widget::{
        Action,
        canvas::{self, Event, Frame, Geometry},
        column,
    },
};

pub fn track_color(track: &cecilia_core::Track) -> Color {
    let mut c = track.display_color.unwrap_or(track.color);
    if c == cecilia_core::Color::default() {
        c = crate::tracks::palette_color(usize::from(track.midi.channel / 2) % 5);
    }
    Color::from_rgb8(c.r, c.g, c.b)
}

fn automation_button(
    ui: Ui,
    track: Option<usize>,
    kind: crate::tempo::Kind,
    enabled: bool,
    bg: Color,
    width: f32,
) -> El<'static> {
    let volume = kind == crate::tempo::Kind::Volume;
    let tip = match (track, volume) {
        (None, true) => ui.tr("Master volume automation"),
        (None, false) => ui.tr("Master pan automation"),
        (_, true) => ui.tr("Track volume automation"),
        (_, false) => ui.tr("Track pan automation"),
    };
    let shade = if enabled {
        if volume {
            color!(0x79bf62)
        } else {
            color!(0xea5769)
        }
    } else {
        bg
    };
    tooltip(
        button(
            text("A")
                .font(BOLD)
                .center()
                .size(14)
                .width(Fill)
                .color(if enabled { ui.white } else { ui.muted }),
        )
        .padding(0)
        .height(22)
        .width(width)
        .style(paint(shade, 3.))
        .on_press(Msg::Automation(kind, track)),
        text(tip).size(12),
        Position::FollowCursor,
    )
    .style(|t| container::background(colors(t).black))
    .into()
}

pub fn fader<'a>(ui: Ui, v: u8, max: u8, f: impl Fn(u8) -> Msg + 'a) -> El<'a> {
    slider(0..=max, v, f)
        .on_release(Msg::MixEnd)
        .height(18)
        .style(move |theme, s| {
            let mut st = slider::default(theme, s);
            st.handle.shape = slider::HandleShape::Rectangle {
                width: 5,
                border_radius: 0.into(),
            };
            st.handle.background = ui.white.into();
            st.handle.border_width = 0.;
            st.rail.width = 7.;
            st.rail.backgrounds = (ui.black.into(), ui.black.into());
            st
        })
        .into()
}

#[derive(Clone, Copy)]
enum Control {
    Pan(usize, f32),
    Band(usize, Equalizer),
    Focus,
    Master,
    Audio,
}
struct Dial(Control, i16);

#[derive(Default)]
struct Turn {
    cursor: Option<Point>,
    start: Option<(Point, i16)>,
    last: Option<mouse::Click>,
}

impl Dial {
    fn message(&self, v: i16) -> Msg {
        match self.0 {
            Control::Band(index, mut eq) => {
                eq.knobs[index] = v.clamp(-1000, 1000);
                Msg::SetEqualizer(eq)
            }
            Control::Pan(i, _) => Msg::Pan(i, (64 + v).clamp(0, 127) as u8),
            Control::Focus => Msg::Focus(v.clamp(-100, 100) as i8),
            Control::Audio => Msg::Backing(crate::backing::Action::Pan(v.clamp(-100, 100) as i8)),
            Control::Master => Msg::MasterPan(v.clamp(-100, 100) as i8),
        }
    }

    fn view(self, ui: Ui, width: f32) -> El<'static> {
        let label = match self.0 {
            Control::Band(..) => ui.tr("Equalizer"),
            Control::Pan(..) => ui.tr("Pan"),
            Control::Focus => ui.tr("Focus track"),
            Control::Audio => ui.tr("Audio pan"),
            Control::Master => ui.tr("Master pan"),
        };
        let tip = if matches!(self.0, Control::Band(..)) {
            ui.tr("Drag to adjust, double-click to reset").into()
        } else {
            ui.lang.format(
                "{label}  {:+}  ·  Drag to adjust, double-click to center",
                &[format_args!("{}", label), format_args!("{:+}", self.1)],
            )
        };
        tooltip(
            canvas(self).width(width).height(24),
            text(tip).size(12),
            Position::FollowCursor,
        )
        .style(|t| container::background(colors(t).black))
        .into()
    }
}

impl canvas::Program<Msg> for Dial {
    type State = Turn;
    fn update(
        &self,
        s: &mut Turn,
        e: &Event,
        b: Rectangle,
        c: mouse::Cursor,
    ) -> Option<Action<Msg>> {
        match e {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                // A batched drag starts in window coordinates, even inside the track scroller.
                let offset = match self.0 {
                    Control::Pan(_, y) => iced::Vector::new(0., y),
                    _ => iced::Vector::ZERO,
                };
                let p = s.cursor.or_else(|| c.position().map(|p| p - offset))?;
                if !b.contains(p + offset) {
                    return None;
                }
                let click = mouse::Click::new(p, mouse::Button::Left, s.last);
                s.last = Some(click);
                s.start = Some((p, self.1));
                if click.kind() == mouse::click::Kind::Double {
                    s.start = Some((p, 0));
                    return Some(Action::publish(self.message(0)).and_capture());
                }
                Some(Action::capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                s.cursor = Some(*position);
                let (start, initial) = s.start?;
                let d = *position - start;
                let scale = if matches!(self.0, Control::Band(..)) {
                    10.
                } else {
                    1.
                };
                let value = (initial as f32 + (d.x - d.y) * scale)
                    .round()
                    .clamp(-1000., 1000.) as i16;
                Some(Action::publish(self.message(value)).and_capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                s.start.take()?;
                Some(Action::publish(Msg::MixEnd).and_capture())
            }
            Event::Window(iced::window::Event::Unfocused)
            | Event::Mouse(mouse::Event::CursorLeft) => {
                let active = s.start.is_some();
                *s = Turn::default();
                active.then(|| Action::publish(Msg::MixEnd))
            }
            _ => None,
        }
    }
    fn mouse_interaction(&self, s: &Turn, b: Rectangle, c: mouse::Cursor) -> mouse::Interaction {
        if s.start.is_some() {
            mouse::Interaction::Grabbing
        } else if c.is_over(b) {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::default()
        }
    }
    fn draw(
        &self,
        _: &Turn,
        renderer: &Renderer,
        theme: &Theme,
        b: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let ui = colors(theme);
        let mut f = Frame::new(renderer, b.size());
        let mid = Point::new(b.width * 0.5, 12.);
        let point =
            |angle: f32, r: f32| Point::new(mid.x + angle.sin() * r, mid.y - angle.cos() * r);
        let limit = match self.0 {
            Control::Pan(..) => 64.,
            Control::Band(..) => 1000.,
            _ => 100.,
        };
        let angle = 2.38 * f32::from(self.1) / limit;
        let rim = canvas::Path::new(|p| {
            p.move_to(point(-2.38, 8.5));
            for i in 1..=24 {
                p.line_to(point(-2.38 + 4.76 * i as f32 / 24., 8.5));
            }
        });
        let stroke = canvas::Stroke::default().with_width(2.);
        f.fill(&canvas::Path::circle(mid, 8.), ui.dark);
        f.stroke(&rim, stroke.with_color(ui.muted));
        if let Control::Band(_, eq) = self.0 {
            let arc = canvas::Path::new(|p| {
                p.move_to(point(0., 8.5));
                for i in 1..=12 {
                    p.line_to(point(angle * i as f32 / 12., 8.5));
                }
            });
            f.stroke(
                &arc,
                stroke.with_color(if eq.enabled { ui.accent } else { ui.dim }),
            );
        }
        f.stroke(
            &canvas::Path::line(point(angle, 2.), point(angle, 9.)),
            stroke.with_color(ui.white),
        );
        vec![f.into_geometry()]
    }
}

struct TrackIcon(Option<Instrument>);
impl canvas::Program<Msg> for TrackIcon {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        theme: &Theme,
        b: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let ui = colors(theme);
        let mut f = Frame::new(renderer, b.size());
        let stroke = canvas::Stroke::default()
            .with_color(ui.white)
            .with_width(1.3);
        let p = Point::new;
        match self.0 {
            Some(Instrument::Drums) => {
                let shell = canvas::Path::new(|path| {
                    path.move_to(p(2., 8.));
                    path.bezier_curve_to(p(2., 4.), p(16., 4.), p(16., 8.));
                    path.line_to(p(16., 14.));
                    path.bezier_curve_to(p(16., 18.), p(2., 18.), p(2., 14.));
                    path.close();
                });
                f.stroke(&shell, stroke);
                f.stroke(
                    &canvas::Path::new(|path| {
                        path.move_to(p(2., 8.));
                        path.bezier_curve_to(p(2., 12.), p(16., 12.), p(16., 8.));
                    }),
                    stroke,
                );
                for x in [6., 12.] {
                    f.stroke(&canvas::Path::line(p(x, 11.), p(x, 16.)), stroke);
                    f.stroke(&canvas::Path::line(p(x, 8.), p(x + 5., 2.)), stroke);
                }
            }
            Some(kind) => {
                let electric = matches!(kind, Instrument::Electric | Instrument::Bass);
                let pins = if kind == Instrument::Bass {
                    4
                } else if electric {
                    6
                } else {
                    3
                };
                let head = if electric {
                    [
                        (8., 2.),
                        (13., 1.),
                        (14., 5.),
                        (11., 8.),
                        (11., 17.),
                        (6., 17.),
                    ]
                } else {
                    [
                        (5., 3.),
                        (9., 2.),
                        (13., 3.),
                        (12., 14.),
                        (10., 17.),
                        (7., 17.),
                    ]
                };
                f.fill(
                    &canvas::Path::new(|path| {
                        path.move_to(p(head[0].0, head[0].1));
                        for (x, y) in &head[1..] {
                            path.line_to(p(*x, *y));
                        }
                        path.close();
                    }),
                    ui.white,
                );
                for i in 0..pins {
                    let y = 4. + i as f32 * 10. / (pins - 1) as f32;
                    let x = if electric { 5.2 - 0.14 * y } else { 3. };
                    let r = if pins == 6 { 0.8 } else { 1.35 };
                    f.fill(&canvas::Path::circle(p(x, y), r), ui.white);
                    if !electric {
                        f.fill(&canvas::Path::circle(p(15., y), r), ui.white);
                    }
                }
            }
            None => {
                f.fill(&canvas::Path::circle(p(6., 14.), 3.), ui.white);
                f.stroke(&canvas::Path::line(p(8., 14.), p(8., 3.)), stroke);
                f.stroke(&canvas::Path::line(p(8., 3.), p(14., 6.)), stroke);
            }
        }
        vec![f.into_geometry()]
    }
}

struct Eye(bool, Color);
impl canvas::Program<Msg> for Eye {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let ui = colors(theme);
        let mut f = Frame::new(renderer, bounds.size());
        let ink = if !self.0 {
            ui.muted
        } else if self.1 == ui.active {
            ui.selected
        } else {
            ui.white
        };
        let stroke = canvas::Stroke::default().with_color(ink).with_width(1.5);
        f.stroke(
            &canvas::Path::new(|p| {
                p.move_to(Point::new(3., 12.));
                p.bezier_curve_to(
                    Point::new(7., 5.),
                    Point::new(17., 5.),
                    Point::new(21., 12.),
                );
                p.bezier_curve_to(
                    Point::new(17., 19.),
                    Point::new(7., 19.),
                    Point::new(3., 12.),
                );
            }),
            stroke,
        );
        f.fill(&canvas::Path::circle(Point::new(12., 12.), 3.), ink);
        vec![f.into_geometry()]
    }
}

fn eye(on: bool, action: Msg, bg: Color, tip: &'static str) -> El<'static> {
    tooltip(
        button(canvas(Eye(on, bg)).width(24).height(24))
            .padding(0)
            .style(paint(bg, 2.))
            .on_press(action),
        text(tip).size(12),
        Position::FollowCursor,
    )
    .style(|t| container::background(colors(t).black))
    .into()
}

struct Monitor(bool, Color);
impl canvas::Program<Msg> for Monitor {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        theme: &Theme,
        b: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let ui = colors(theme);
        let mut f = Frame::new(renderer, b.size());
        let ink = self.1;
        let stroke = canvas::Stroke::default().with_width(2.).with_color(ink);
        if self.0 {
            f.stroke(
                &canvas::Path::new(|p| {
                    p.move_to(Point::new(5., 13.));
                    p.bezier_curve_to(
                        Point::new(5., 0.),
                        Point::new(19., 0.),
                        Point::new(19., 13.),
                    );
                }),
                stroke,
            );
            for x in [3.5, 15.5] {
                f.fill_rectangle(Point::new(x, 11.), Size::new(5., 8.), ink);
            }
        } else {
            f.fill(
                &canvas::Path::new(|p| {
                    for (i, (x, y)) in [
                        (4., 9.),
                        (8., 9.),
                        (15., 4.),
                        (15., 20.),
                        (8., 15.),
                        (4., 15.),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        if i == 0 {
                            p.move_to(Point::new(x, y))
                        } else {
                            p.line_to(Point::new(x, y))
                        }
                    }
                    p.close();
                }),
                ink,
            );
            f.stroke(
                &canvas::Path::line(Point::new(5., 21.), Point::new(21., 5.)),
                stroke.with_width(4.).with_color(ui.base),
            );
            f.stroke(
                &canvas::Path::line(Point::new(5., 21.), Point::new(21., 5.)),
                stroke.with_width(1.6),
            );
        }
        vec![f.into_geometry()]
    }
}

pub(super) fn audio_mix(ui: Ui, a: &App) -> El<'_> {
    use crate::backing::Action as B;
    let b = &a.backing;
    row![
        monitor(ui, Msg::Backing(B::Mute), false, b.mute, ui.base),
        monitor(ui, Msg::Backing(B::Solo), true, b.solo, ui.base),
        tooltip(
            container(fader(ui, b.volume, 150, |v| Msg::Backing(B::Volume(v))))
                .padding([0, 5])
                .width(Fill),
            text(
                ui.lang
                    .format("Audio volume {}%", &[format_args!("{}", b.volume)])
            )
            .size(12),
            Position::FollowCursor
        )
        .style(|t| container::background(colors(t).black)),
        Dial(Control::Audio, i16::from(b.pan)).view(ui, 36.)
    ]
    .align_y(Center)
    .into()
}

fn monitor(ui: Ui, action: Msg, solo: bool, on: bool, bg: Color) -> El<'static> {
    let ink = if !on {
        ui.muted
    } else if solo {
        color!(0xff705f)
    } else {
        color!(0xfac653)
    };
    let tip = match action {
        Msg::ResetSolo => ui.tr("Clear solos"),
        Msg::ResetMute => ui.tr("Unmute all"),
        _ if solo => ui.tr("Solo"),
        _ => ui.tr("Mute"),
    };
    tooltip(
        button(canvas(Monitor(solo, ink)).width(24).height(24))
            .padding(0)
            .style(paint(bg, 2.))
            .on_press(action),
        text(tip).size(12),
        Position::FollowCursor,
    )
    .style(|t| container::background(colors(t).black))
    .into()
}

impl App {
    pub(super) fn mixer(&self, ui: Ui, w: f32, h: f32, scroll: f32, eq: Option<usize>) -> El<'_> {
        let left = timeline::left(w);
        let score = &self.doc.score;
        let bar = self.bar();
        let count = score.master_bars.len();
        let std::ops::Range { start, end } = self.timeline_range(timeline::capacity(w));
        let visible = end - start;
        let mut ticks = row![].spacing(1);
        let mut markers = row![].spacing(1);
        for i in start..end {
            let number = if i == bar || i == start || (i + 1) % 4 == 0 {
                (i + 1).to_string()
            } else {
                String::new()
            };
            ticks = ticks.push(
                button(text(number).center().width(Fill).size(11))
                    .padding([3, 0])
                    .height(22)
                    .width(Fill)
                    .on_press(Msg::Timeline(crate::timeline::Action::Locate {
                        track: None,
                        bar: i,
                        start,
                    }))
                    .style(paint(if bar == i { ui.active } else { ui.dark }, 0.)),
            );
            markers = markers.push(
                button(space())
                    .clip(true)
                    .width(Fill)
                    .padding(3)
                    .height(21)
                    .on_press(Msg::Timeline(crate::timeline::Action::Locate {
                        track: None,
                        bar: i,
                        start,
                    }))
                    .style(paint(ui.dark, 0.)),
            );
        }
        // Labels can extend to the next section. The buttons beneath still seek by bar.
        let mut sections = row![];
        let mut from = start;
        for to in (start + 1..=end).filter(|&i| i == end || score.master_bars[i].marker.is_some()) {
            let mut label = row![].spacing(6).align_y(Center);
            if let Some(m) = &score.master_bars[from].marker {
                if !m.letter.is_empty() {
                    label = label.push(container(text(&m.letter).size(11)).padding([0, 3]).style(
                        move |_| container::Style {
                            border: border::rounded(2).color(ui.white).width(1.),
                            ..Default::default()
                        },
                    ));
                }
                label = label.push(text(&m.title).size(11).wrapping(text::Wrapping::None));
            }
            sections = sections.push(
                container(label)
                    .padding([0, 4])
                    .clip(true)
                    .width(iced::Length::FillPortion((to - from) as u16))
                    .center_y(21),
            );
            from = to;
        }
        let name_width = (left * 0.438).round();
        let eq_width = if left < 400. { 22. } else { 32. };
        let pan_width = if left < 400. { 24. } else { 44. };
        use crate::tempo::Kind::{Pan, Volume};
        let compact = left < 400.;
        let auto = if compact { 16. } else { 20. };
        let mix_width = left - name_width - 48. - pan_width - eq_width;
        let fader_width = mix_width - if compact { 2. * auto } else { auto };
        let dial_width = if compact { pan_width } else { pan_width - auto };
        let at = self.doc.sequence.written_position(self.display_time());
        let head = row![
            row![
                key("+", Some(Msg::AddTrack), 24., ui.dark, ui.tr("Add track")),
                text(ui.tr("Track")).width(Fill).size(13).center(),
                key(
                    "▼",
                    (self.doc.track + 1 < score.tracks.len())
                        .then_some(Msg::Manage(None, crate::tracks::Action::Down)),
                    22.,
                    ui.dark,
                    ui.tr("Move track down")
                ),
                key(
                    "▲",
                    (self.doc.track > 0).then_some(Msg::Manage(None, crate::tracks::Action::Up)),
                    22.,
                    ui.dark,
                    ui.tr("Move track up")
                ),
                eye(
                    self.doc.multitrack,
                    Msg::Multitrack,
                    if self.doc.multitrack {
                        ui.active
                    } else {
                        ui.dark
                    },
                    ui.tr("Multitrack  F3")
                )
            ]
            .width(name_width)
            .align_y(Center),
            monitor(
                ui,
                Msg::ResetMute,
                false,
                score.tracks.iter().any(|t| t.mute),
                ui.dark
            ),
            monitor(
                ui,
                Msg::ResetSolo,
                true,
                score.tracks.iter().any(|t| t.solo),
                ui.dark
            ),
            text(ui.tr("Volume")).width(mix_width).center().size(12),
            text(ui.tr("Pan")).width(pan_width).center().size(11),
            text("EQ").width(eq_width).center().size(11),
            ticks
        ]
        .align_y(Center);
        let mut tracks = column![].spacing(1);
        let total = score.tracks.len() as f32 * 25.;
        let height = self.tracks_height(h);
        let scroll = scroll.min((total - 1. - height).max(0.)).round();
        for (i, t) in score.tracks.iter().enumerate() {
            let bg = if self.doc.track == i { ui.btn } else { ui.base };
            let color = track_color(t);
            let mut grid = row![].spacing(1);
            for j in start..end {
                let active = t.bars.get(j).is_some_and(|b| {
                    b.voices
                        .iter()
                        .any(|v| v.beats.iter().any(cecilia_core::Beat::has_event))
                });
                let block = if j == bar && i == self.doc.track {
                    "■"
                } else {
                    ""
                };
                grid = grid.push(
                    button(text(block).color(ui.black).center().width(Fill).size(15))
                        .padding(2)
                        .height(24)
                        .width(Fill)
                        .style(paint(if active { color } else { ui.desk }, 0.))
                        .on_press(Msg::Timeline(crate::timeline::Action::Locate {
                            track: Some(i),
                            bar: j,
                            start,
                        })),
                );
            }
            let label_width = name_width - if self.doc.multitrack { 24. } else { 0. };
            let name = button(
                row![
                    canvas(TrackIcon(Instrument::identify(t)))
                        .width(18)
                        .height(18),
                    text(format!("{}.", i + 1)).color(ui.dim).size(12),
                    text(clip(&t.name, ((label_width - 42.) / 6.6) as usize))
                        .size(13)
                        .wrapping(text::Wrapping::None)
                ]
                .align_y(Center)
                .spacing(4),
            )
            .clip(true)
            .style(paint(bg, 0.))
            .height(24)
            .width(label_width - 4.)
            .padding([3, 6])
            .on_press_maybe((crate::tracks::editable(t)).then_some(Msg::Track(i)));
            let controls = row![
                container(space())
                    .width(4)
                    .height(24)
                    .style(move |_| container::background(color)),
                tooltip(
                    mouse_area(name)
                        .on_right_press(Msg::Manage(Some(i), crate::tracks::Action::Menu)),
                    text(t.name.clone()).size(12),
                    Position::FollowCursor
                )
                .style(|t| container::background(colors(t).black)),
                if self.doc.multitrack {
                    let visible = !self.doc.hidden_tracks.contains(&i);
                    eye(
                        visible,
                        Msg::Visibility(i),
                        bg,
                        if visible {
                            ui.tr("Hide track")
                        } else {
                            ui.tr("Show track")
                        },
                    )
                } else {
                    space().width(0).into()
                },
                monitor(ui, Msg::Mute(i), false, t.mute, bg),
                monitor(ui, Msg::Solo(i), true, t.solo, bg),
                {
                    let volume = cecilia_core::MixPoint::sample(&t.automation.volume, at);
                    let pan = cecilia_core::MixPoint::sample(&t.automation.pan, at);
                    let value = volume.map_or(t.midi.volume, |v| (v * 1.27).round() as u8);
                    let slider = tooltip(
                        container(fader(ui, value, 127, move |v| {
                            if volume.is_some() {
                                Msg::Automation(Volume, Some(i))
                            } else {
                                Msg::Volume(i, v)
                            }
                        }))
                        .width(fader_width)
                        .padding([0, 5]),
                        text(volume.map_or_else(
                            || {
                                ui.lang
                                    .format("Volume {value}", &[format_args!("{}", value)])
                            },
                            |v| {
                                ui.lang.format(
                                    "Volume automation {v:.0}%",
                                    &[format_args!("{:.0}", v)],
                                )
                            },
                        ))
                        .size(12),
                        Position::FollowCursor,
                    )
                    .style(|t| container::background(colors(t).black));
                    let pan_value =
                        pan.map_or(i16::from(t.midi.pan) - 64, |v| (v * 0.64).round() as i16);
                    let dial = Dial(Control::Pan(i, scroll), pan_value).view(ui, dial_width);
                    let dial: El = if pan.is_some() {
                        iced::widget::stack![
                            dial,
                            mouse_area(space().width(dial_width).height(24))
                                .on_press(Msg::Automation(Pan, Some(i)))
                        ]
                        .into()
                    } else {
                        dial
                    };
                    let pan_button = automation_button(ui, Some(i), Pan, pan.is_some(), bg, auto);
                    let r = row![
                        slider,
                        automation_button(ui, Some(i), Volume, volume.is_some(), bg, auto)
                    ]
                    .align_y(Center);
                    if compact {
                        r.push(pan_button).push(dial)
                    } else {
                        r.push(dial).push(pan_button)
                    }
                },
                equalizer::button_for(
                    ui,
                    i,
                    t.equalizer.enabled,
                    if eq == Some(i) { color!(0xf59479) } else { bg },
                    eq_width
                )
            ]
            .align_y(Center)
            .width(left);
            tracks = tracks.push(row![
                container(controls).style(move |_| container::background(bg)),
                grid
            ]);
        }
        let master = row![
            row![
                text(ui.tr("Master")).size(13).center().width(Fill),
                key(
                    "‹",
                    (start > 0).then_some(Msg::Timeline(crate::timeline::Action::Scroll(
                        start.saturating_sub(visible)
                    ))),
                    22.,
                    ui.dark,
                    ui.tr("Previous bars")
                ),
                key(
                    "›",
                    (end < count).then_some(Msg::Timeline(crate::timeline::Action::Scroll(
                        end.min(count - visible)
                    ))),
                    22.,
                    ui.dark,
                    ui.tr("Next bars")
                ),
            ]
            .width(name_width)
            .align_y(Center),
            Dial(Control::Focus, i16::from(self.focus)).view(ui, 48.),
            container(fader(ui, self.master, 100, Msg::Master))
                .padding([0, 4])
                .width(fader_width)
                .style(move |_| container::Style {
                    border: border::rounded(5).color(color!(0xa4cd78)).width(1.),
                    ..Default::default()
                }),
            automation_button(
                ui,
                None,
                Volume,
                !score.automation.volume.is_empty(),
                ui.dark,
                auto
            ),
            {
                let pan = automation_button(
                    ui,
                    None,
                    Pan,
                    !score.automation.pan.is_empty(),
                    ui.dark,
                    auto,
                );
                let dial = Dial(Control::Master, i16::from(self.master_pan)).view(ui, dial_width);
                if compact {
                    row![pan, dial]
                } else {
                    row![dial, pan]
                }
            }
            .align_y(Center),
            space().width(eq_width),
            iced::widget::stack![markers, sections]
        ]
        .align_y(Center);
        let tracks = slim(tracks)
            .id("mixer-tracks")
            .height(height)
            .on_scroll(|v| Msg::MixerScroll(v.absolute_offset().y));
        let mixer =
            container(column![head, tracks, master]).style(move |_| container::background(ui.dark));
        let timeline = timeline::Timeline {
            app: self,
            left,
            start,
            end,
            scroll,
        };
        iced::widget::stack![mixer, canvas(timeline).width(Fill).height(Fill)].into()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TrackLabel(usize, String);

impl std::fmt::Display for TrackLabel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}. {}", self.0 + 1, self.1)
    }
}

pub fn track_picker(ui: Ui, a: &App) -> El<'static> {
    let labels = a
        .doc
        .score
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| crate::tracks::editable(t))
        .map(|(i, t)| TrackLabel(i, clip(&t.name, 18)))
        .collect::<Vec<_>>();
    let selected = labels.iter().find(|l| l.0 == a.doc.track).cloned();
    pick_list(labels, selected, |l| Msg::Track(l.0))
        .font(BOLD)
        .width(Fill)
        .text_size(14)
        .padding([0, 2])
        .style(move |theme, status| pick_list::Style {
            background: ui.black.into(),
            text_color: ui.white,
            handle_color: ui.dim,
            border: border::rounded(0),
            ..pick_list::default(theme, status)
        })
        .into()
}

pub fn color_picker(ui: Ui, current: cecilia_core::Color) -> El<'static> {
    use cecilia_core::Color as Rgb;
    let mut colors = row![].spacing(6);
    for i in 0..crate::tracks::PALETTE.len() {
        let c @ Rgb { r, g, b } = crate::tracks::palette_color(i);
        let selected = current == c;
        colors = colors.push(
            button(space())
                .width(36)
                .height(30)
                .style(move |_, status| button::Style {
                    background: Some(Color::from_rgb8(r, g, b).into()),
                    border: border::rounded(5).color(ui.white).width(if selected {
                        3.
                    } else if status == button::Status::Hovered {
                        1.
                    } else {
                        0.
                    }),
                    ..Default::default()
                })
                .on_press(Msg::TrackColor(c)),
        );
    }
    colors.into()
}

pub(super) fn track_names<'a>(ui: Ui, name: &'a str, short: &'a str, placeholder: &str) -> El<'a> {
    let input = |title: &'static str, hint: &str, value: &'a str, edit: fn(String) -> Msg| {
        column![
            label(ui.tr(title)),
            text_input(hint, value)
                .on_input(edit)
                .on_submit(Msg::Create)
                .size(14)
                .padding(7)
        ]
        .spacing(8)
    };
    row![
        input("Full name", placeholder, name, Msg::TrackName).width(iced::Length::FillPortion(2)),
        input("Short name", ui.tr("Auto"), short, Msg::ShortName).width(Fill)
    ]
    .spacing(10)
    .into()
}

pub fn track_info(ui: Ui, info: &crate::tracks::Info) -> El<'_> {
    column![
        track_names(ui, &info.name, &info.short_name, ui.tr("Track name")),
        if info.name.trim().is_empty() {
            text(ui.tr("Enter a track name"))
                .color(color!(0xff956d))
                .size(13)
        } else {
            text(ui.tr("Track color")).color(ui.dim).size(13)
        },
        color_picker(ui, info.display.unwrap_or(info.color))
    ]
    .spacing(10)
    .into()
}

pub fn track_menu(ui: Ui, a: &App, i: usize, h: f32, scroll: f32) -> El<'static> {
    use crate::tracks::Action::*;
    let tracks = &a.doc.score.tracks;
    let track = &tracks[i];
    let mut menu = column![
        container(
            text(format!("{}. {}", i + 1, clip(&track.name, 19)))
                .size(13)
                .font(BOLD)
        )
        .padding([6, 10]),
        rule::horizontal(1)
    ]
    .spacing(2);
    for (label, action, enabled) in [
        (ui.tr("Track info…"), Info, true),
        (ui.tr("Move up"), Up, i > 0),
        (ui.tr("Move down"), Down, i + 1 < tracks.len()),
        (
            ui.tr("Duplicate track"),
            Duplicate,
            crate::tracks::editable(track),
        ),
        (ui.tr("Delete track…"), Delete, true),
    ] {
        menu = menu.push(
            button(text(label).size(13))
                .padding([5, 10])
                .width(Fill)
                .style(paint(ui.base, 4.))
                .on_press_maybe(enabled.then_some(Msg::Manage(Some(i), action))),
        );
    }
    let height = a.tracks_height(h);
    let bottom = 24. + height - (i as f32 * 25. - scroll).clamp(0., height);
    let panel = container(menu)
        .width(192)
        .padding(5)
        .style(move |_| container::Style {
            background: Some(ui.base.into()),
            text_color: Some(ui.white),
            border: border::rounded(6).width(1).color(ui.tab),
            ..Default::default()
        });
    let dismiss = mouse_area(space().width(Fill).height(Fill))
        .on_press(Msg::Cancel)
        .on_right_press(Msg::Cancel);
    iced::widget::stack![
        dismiss,
        container(opaque(panel))
            .align_bottom(Fill)
            .padding(iced::Padding::new(0.).bottom(bottom).left(40.))
    ]
    .into()
}

// Scroll only when the selected row would be clipped. Scrolling by hand can still
// leave the selected track offscreen while mixing another part.
struct RevealTrack(usize);

impl iced::advanced::widget::Operation<Msg> for RevealTrack {
    fn traverse(&mut self, apply: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation<Msg>)) {
        apply(self)
    }
    fn scrollable(
        &mut self,
        id: Option<&iced::advanced::widget::Id>,
        bounds: Rectangle,
        content: Rectangle,
        offset: iced::Vector,
        state: &mut dyn iced::advanced::widget::operation::Scrollable,
    ) {
        if id != Some(&iced::advanced::widget::Id::new("mixer-tracks")) {
            return;
        }
        let top = self.0 as f32 * 25.;
        let bottom = top + 24.;
        let y = if top < offset.y {
            top
        } else if bottom > offset.y + bounds.height {
            bottom - bounds.height
        } else {
            return;
        };
        state.scroll_to(
            iced::advanced::widget::operation::scrollable::AbsoluteOffset {
                x: 0.,
                y: y.clamp(0., (content.height - bounds.height).max(0.)),
            }
            .into(),
        );
    }
}

impl App {
    pub fn reveal_track(&self) -> iced::Task<Msg> {
        iced::advanced::widget::operate(RevealTrack(self.doc.track))
    }
}
