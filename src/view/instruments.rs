use super::*;
use crate::instruments::{Action as Input, Mark, Scope, Views, fret_for};
use crate::scales::SCALES;
use cecilia_core::Track;
use iced::{
    Point, Rectangle, Renderer, Size, mouse,
    widget::{
        canvas::{Event, Frame, Geometry, Path},
        column,
    },
};

const LEFT: f32 = 118.;
const FOOT: f32 = 16.;
const GOLD: Color = color!(0xf5c666);
const GHOST: Color = color!(0x78bbef);

fn rect(f: &mut Frame, x: f32, y: f32, w: f32, h: f32, c: Color) {
    f.fill_rectangle(Point::new(x, y), Size::new(w, h), c);
}
pub(super) fn label(f: &mut Frame, x: f32, y: f32, s: impl Into<String>, size: f32, color: Color) {
    f.fill_text(canvas::Text {
        content: s.into(),
        position: Point::new(x, y),
        align_x: Center.into(),
        align_y: Center.into(),
        font: BOLD,
        size: size.into(),
        color,
        ..Default::default()
    });
}

struct Icon(bool);
impl canvas::Program<Msg> for Icon {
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
        if self.0 {
            for i in 0..5 {
                rect(&mut f, 1. + i as f32 * 4., 1., 3.4, 14., ui.white);
            }
            for x in [4., 8., 16.] {
                rect(&mut f, x, 1., 2.6, 8., ui.dark);
            }
        } else {
            for y in [2., 6., 10., 14.] {
                rect(&mut f, 0., y, 22., 1., ui.white);
            }
            for x in [1., 8., 14., 20.] {
                rect(&mut f, x, 1., 1., 15., ui.white);
            }
            f.fill(&Path::circle(Point::new(11., 8.), 1.4), ui.white);
        }
        vec![f.into_geometry()]
    }
}

pub fn buttons(ui: Ui, a: &App) -> El<'static> {
    if a.drums() {
        return drum_button(ui, a);
    }
    let button_for = |piano, on, tip: &'static str| {
        tooltip(
            button(canvas(Icon(piano)).width(22).height(16))
                .padding([4, 6])
                .style(paint(if on { ui.active } else { ui.btn }, 4.))
                .on_press(Msg::Instrument(if piano {
                    Input::Keyboard
                } else {
                    Input::Fretboard
                })),
            text(tip).size(12),
            Position::Bottom,
        )
        .style(|t| container::background(colors(t).black))
    };
    row![
        button_for(false, a.instruments.fretboard, ui.tr("Fretboard  ⌘F6")),
        button_for(true, a.instruments.keyboard, ui.tr("Piano keyboard"))
    ]
    .spacing(1)
    .into()
}

const SCALE_HEIGHT: f32 = 34.;

impl App {
    fn board_height(&self, piano: bool, height: f32) -> f32 {
        let compact = height < 760.;
        if piano {
            return if compact { 86. } else { 104. };
        }
        let strings = self.doc.score.tracks[self.doc.track].strings.len();
        (FOOT + strings as f32 * if compact { 15. } else { 19. }).clamp(96., 190.)
    }

    pub fn instrument_height(&self, height: f32) -> f32 {
        let v = &self.instruments;
        if self.drums() {
            return if v.drums { DRUM_HEIGHT } else { 0. };
        }
        let mut h = 0.;
        if v.fretboard {
            h += self.board_height(false, height);
        }
        if v.keyboard {
            h += self.board_height(true, height);
        }
        if h > 0. && v.scale {
            h += SCALE_HEIGHT;
        }
        h
    }
}

pub fn scale(ui: Ui, v: &Views) -> El<'static> {
    let roots = v.names();
    let root = pick_list(roots.to_vec(), Some(roots[v.root as usize]), move |n| {
        Msg::Instrument(Input::Root(
            roots.iter().position(|&r| r == n).unwrap() as u8
        ))
    })
    .text_size(13)
    .width(62)
    .padding([4, 8]);
    let patterns = SCALES.iter().map(|s| ui.choice(s.0)).collect::<Vec<_>>();
    let pattern = pick_list(patterns, Some(ui.choice(SCALES[v.pattern].0)), |name| {
        Msg::Instrument(Input::Pattern(
            SCALES.iter().position(|s| s.0 == name.value).unwrap(),
        ))
    })
    .width(140)
    .text_size(13)
    .padding([4, 8]);
    let tones = SCALES[v.pattern]
        .1
        .iter()
        .map(|&d| roots[((d + v.root) % 12) as usize])
        .collect::<Vec<_>>()
        .join("   ");
    container(
        row![
            key(
                ui.tr("Scales…"),
                Some(Msg::Scales),
                96.,
                ui.btn,
                ui.tr("Scales…")
            ),
            root,
            pattern,
            checkbox(!v.plain_root)
                .label(ui.tr("Highlight root"))
                .text_size(13)
                .size(15)
                .on_toggle(|_| Msg::Instrument(Input::Highlight)),
            text(tones).size(13).color(GHOST),
            space().width(Fill),
            key(
                "×",
                Some(Msg::Instrument(Input::Scale)),
                28.,
                ui.btn,
                ui.tr("Hide scale")
            )
        ]
        .spacing(12)
        .align_y(Center),
    )
    .padding([0, 10])
    .center_y(SCALE_HEIGHT)
    .style(move |_| container::background(ui.dark))
    .into()
}

pub fn panel(ui: Ui, a: &App, piano: bool, height: f32) -> El<'_> {
    let v = &a.instruments;
    let track = &a.doc.score.tracks[a.doc.track];
    let h = a.board_height(piano, height);
    let mut options = vec![
        "Beat",
        "Beat + bar",
        "Beat + next",
        if v.scale { "Hide scale" } else { "Show scale" },
        if v.hide_hover {
            "Show note names on hover"
        } else {
            "Hide note names on hover"
        },
    ];
    if !piano {
        options.push(if v.left {
            "Right-handed"
        } else {
            "Left-handed"
        });
    }
    let menu = pick_list(
        options
            .into_iter()
            .map(|v| ui.choice(v))
            .collect::<Vec<_>>(),
        None::<Choice<&str>>,
        |s| {
            Msg::Instrument(match s.value {
                "Beat" => Input::Display(Scope::Beat),
                "Beat + bar" => Input::Display(Scope::Bar),
                "Beat + next" => Input::Display(Scope::Next),
                "Left-handed" | "Right-handed" => Input::LeftHanded,
                "Show scale" | "Hide scale" => Input::Scale,
                _ => Input::Hover,
            })
        },
    )
    .placeholder(match v.scope {
        Scope::Beat => ui.tr("Beat"),
        Scope::Bar => ui.tr("Beat + bar"),
        Scope::Next => ui.tr("Beat + next"),
    })
    .text_size(12)
    .padding([4, 6])
    .width(104)
    .style(move |theme, status| pick_list::Style {
        background: ui.dark.into(),
        placeholder_color: ui.white,
        border: border::rounded(4),
        ..pick_list::default(theme, status)
    });
    let close = if piano {
        Input::Keyboard
    } else {
        Input::Fretboard
    };
    let controls = column![
        row![
            key(
                "‹",
                (!a.playing).then_some(Msg::Step(false)),
                32.,
                ui.btn,
                ui.tr("Previous beat")
            ),
            key(
                "›",
                (!a.playing).then_some(Msg::Step(true)),
                32.,
                ui.btn,
                ui.tr("Next beat")
            ),
            key(
                "×",
                Some(Msg::Instrument(close)),
                32.,
                ui.dark,
                ui.tr("Close instrument")
            )
        ]
        .spacing(4),
        menu
    ]
    .spacing(5)
    .padding([6, 7]);
    let board = Board {
        ui,
        track,
        views: v,
        notes: a.instrument_notes(),
        piano,
        playing: a.playing,
    };
    iced::widget::stack![canvas(board).height(h).width(Fill), controls].into()
}

struct Board<'a> {
    ui: Ui,
    track: &'a Track,
    views: &'a Views,
    notes: Vec<Mark>,
    piano: bool,
    playing: bool,
}

fn black(n: u8) -> bool {
    matches!(n % 12, 1 | 3 | 6 | 8 | 10)
}

impl Board<'_> {
    fn playable(&self, pitch: u8) -> bool {
        (0..self.track.strings.len() as u8).any(|s| fret_for(self.track, s, pitch).is_some())
    }
    fn keys(&self, b: Rectangle) -> Vec<(u8, Rectangle)> {
        // Keep the familiar 88 keys, expanding by octaves for unusual tunings.
        let mut lo = 21;
        let mut hi = 108;
        for &open in &self.track.strings {
            let start = open.saturating_add(self.track.capo);
            let end = start.saturating_add(self.track.available_frets()).min(127);
            if start < lo {
                lo = start / 12 * 12;
            }
            if end > hi {
                hi = (end / 12 * 12 + 11).min(127);
            }
        }
        let step = (b.width - LEFT - 8.) / (lo..=hi).filter(|&p| !black(p)).count() as f32;
        let mut keys = Vec::new();
        let mut x = LEFT;
        for p in lo..=hi {
            if black(p) {
                keys.push((
                    p,
                    Rectangle {
                        x: x - step * 0.32,
                        y: 2.,
                        width: step * 0.64,
                        height: b.height * 0.57,
                    },
                ));
            } else {
                keys.push((
                    p,
                    Rectangle {
                        x,
                        y: 2.,
                        width: step,
                        height: b.height - 5.,
                    },
                ));
                x += step;
            }
        }
        keys
    }
    fn columns(&self) -> f32 {
        1. + f32::from(self.track.available_frets()) + f32::from(self.track.capo)
    }
    fn hit(&self, b: Rectangle, cursor: mouse::Cursor) -> Option<Input> {
        let pos = cursor.position_in(b)?;
        let x = pos.x - LEFT;
        let width = b.width - LEFT - 8.;
        if x < 0. || x >= width {
            return None;
        }
        if self.piano {
            // Black keys are above the white key rectangles in both painting and picking.
            let (p, _) = self
                .keys(b)
                .into_iter()
                .filter(|(_, r)| r.contains(pos))
                .max_by_key(|(p, _)| black(*p))?;
            return self.playable(p).then_some(Input::Key(p));
        }
        if pos.y >= b.height - FOOT {
            return None;
        }
        let string = (pos.y * self.track.strings.len() as f32 / (b.height - FOOT)) as u8;
        let col = (x / width * self.columns()).floor();
        let physical = if self.views.left {
            self.columns() - 1. - col
        } else {
            col
        } as u8;
        let fret = self
            .track
            .partial
            .tab(string as usize, physical.checked_sub(self.track.capo)?)?;
        let pitch = self
            .track
            .strings
            .get(string as usize)?
            .checked_add(physical)?;
        (pitch <= 127).then_some(Input::Fret(string, fret))
    }

    fn scale_dot(&self, f: &mut Frame, x: f32, y: f32, pitch: u8) {
        match self.views.scale_mark(pitch) {
            Some(true) => rect(f, x - 4., y - 4., 8., 8., color!(0x29c492)),
            Some(false) => f.fill(&Path::circle(Point::new(x, y), 3.3), color!(0x449be0)),
            None => (),
        }
    }

    fn neck(&self, ui: Scheme, f: &mut Frame, b: Rectangle, hover: Option<Input>) {
        let h = b.height - FOOT;
        let w = b.width - LEFT - 8.;
        let dx = w / self.columns();
        let dy = h / self.track.strings.len() as f32;
        let at = |i: u8| {
            LEFT + if self.views.left {
                w - (i as f32 + 0.5) * dx
            } else {
                (i as f32 + 0.5) * dx
            }
        };
        let t = self.track;
        rect(f, LEFT, 0., w, h, color!(0x483735));
        for i in 0..self.columns() as u16 {
            let fret = i as u8;
            let x = at(fret);
            if fret < t.capo {
                rect(f, x - dx / 2., 0., dx, h, ui.base);
            }
            if fret == t.capo {
                rect(f, x - dx / 2., 0., dx, h, ui.dark);
            }
            let edge = x + if self.views.left { -dx / 2. } else { dx / 2. };
            let (weight, ink) = match fret {
                0 => (3., color!(0xe5dcc9)),
                p if p == t.capo => (4., ui.accent),
                _ => (1.5, color!(0x908c8a)),
            };
            rect(f, edge - weight / 2., 0., weight, h, ink);
            if fret > t.capo && !self.views.scale && matches!(fret % 12, 0 | 3 | 5 | 7 | 9) {
                let dots: &[f32] = if fret.is_multiple_of(12) {
                    &[0.28, 0.72]
                } else {
                    &[0.5]
                };
                for &r in dots {
                    f.fill(&Path::circle(Point::new(x, h * r), 3.8), color!(0xa99683));
                }
            }
            if dx > 18. || fret.is_multiple_of(3) {
                label(
                    f,
                    x,
                    h + 8.,
                    i.to_string(),
                    11.,
                    if fret == t.capo { GOLD } else { ui.dim },
                );
            }
        }
        for (s, &open) in t.strings.iter().enumerate() {
            let y = (s as f32 + 0.5) * dy;
            let thick = 0.9 + s as f32 * 0.23;
            rect(f, LEFT, y + 0.7, w, thick, color!(0x241c1a));
            rect(f, LEFT, y - thick / 2., w, thick, color!(0xd3c8b7));
            let floor = t.partial.open(s).min(t.available_frets());
            let nut = t.capo + floor;
            let pitch = open.saturating_add(nut);
            if floor > 0 {
                let left = at(t.capo).min(at(nut));
                rect(
                    f,
                    left - dx * 0.5,
                    y - dy * 0.5,
                    dx * (f32::from(floor) + 1.),
                    dy,
                    ui.dark.scale_alpha(0.78),
                );
                rect(
                    f,
                    at(nut) - dx * 0.46,
                    y - dy * 0.48,
                    dx * 0.92,
                    dy * 0.96,
                    ui.active,
                );
            }
            // Canvas text is painted last. Don't leave the open-string label under a marker.
            let marked = self
                .notes
                .iter()
                .any(|m| m.string as usize == s && m.fret == 0)
                || matches!(hover,Some(Input::Fret(i,0)) if i as usize==s);
            if !marked {
                rect(
                    f,
                    at(nut) - dx * 0.45,
                    y - dy * 0.42,
                    dx * 0.9,
                    dy * 0.84,
                    ui.dark,
                );
                label(
                    f,
                    at(nut),
                    y,
                    self.views.names()[(pitch % 12) as usize],
                    11.,
                    ui.white,
                );
            }
            if self.views.scale {
                for i in 0..=(t.available_frets() - floor).min(127u8.saturating_sub(pitch)) {
                    let x = at(nut + i) + if i == 0 { dx * 0.32 } else { 0. };
                    self.scale_dot(f, x, y, pitch + i);
                }
            }
        }
        let radius = (dy * 0.44).min(9.).min(dx * 0.45);
        for m in self.notes.iter().rev() {
            if m.fret > t.available_frets()
                || matches!(hover,Some(Input::Fret(s,n)) if s==m.string && n==m.fret)
            {
                continue;
            }
            let x = at(t
                .partial
                .sounding(m.string as usize, m.fret)
                .saturating_add(t.capo));
            let y = (m.string as f32 + 0.5) * dy;
            f.fill(
                &Path::circle(Point::new(x, y), radius),
                if m.current { GOLD } else { GHOST },
            );
            if m.current {
                label(f, x, y, m.fret.to_string(), 10., ui.black);
            }
        }
        if let Some(Input::Fret(s, n)) = hover {
            let x = at(t.partial.sounding(s as usize, n).saturating_add(t.capo));
            let y = (s as f32 + 0.5) * dy;
            f.fill(&Path::circle(Point::new(x, y), radius), ui.accent);
            if !self.views.hide_hover {
                label(
                    f,
                    x,
                    y,
                    self.views.names()
                        [((t.pitch_of(&cecilia_core::Note::new(s, n))) % 12) as usize],
                    10.,
                    ui.black,
                );
            }
        }
    }

    fn keyboard(&self, ui: Scheme, f: &mut Frame, b: Rectangle, hover: Option<Input>) {
        let keys = self.keys(b);
        for dark in [false, true] {
            for &(p, r) in &keys {
                if black(p) != dark {
                    continue;
                }
                let on = self.playable(p);
                let over = matches!(hover, Some(Input::Key(n)) if p == n);
                let color = if over {
                    ui.accent
                } else if let Some(m) = self.notes.iter().find(|m| m.pitch == p) {
                    if m.current { GOLD } else { GHOST }
                } else {
                    match (dark, on) {
                        (true, true) => ui.black,
                        (true, false) => ui.btn,
                        (false, true) => PAPER,
                        (false, false) => ui.muted,
                    }
                };
                rect(f, r.x, r.y, r.width - 0.95, r.height, color);
                if on && !over && !self.notes.iter().any(|m| m.pitch == p) {
                    self.scale_dot(f, r.center_x(), r.height - if dark { 8. } else { 21. }, p);
                }
                if over && !self.views.hide_hover || p.is_multiple_of(12) {
                    label(
                        f,
                        r.center_x(),
                        r.height - 7.,
                        tuning::pitch(p),
                        10.,
                        if over {
                            ui.black
                        } else if dark {
                            ui.white
                        } else {
                            ui.btn
                        },
                    );
                }
            }
        }
    }
}

impl canvas::Program<Msg> for Board<'_> {
    type State = bool;
    fn update(
        &self,
        inside: &mut bool,
        event: &Event,
        b: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<iced::widget::Action<Msg>> {
        if let Event::Mouse(e) = event {
            if let mouse::Event::ButtonPressed(button) = e
                && !self.playing
            {
                let input = match (button, self.hit(b, cursor)?) {
                    (mouse::Button::Left, input) => input,
                    (mouse::Button::Right, Input::Fret(s, f)) => Input::Advance(s, f),
                    _ => return None,
                };
                return Some(iced::widget::Action::publish(Msg::Instrument(input)).and_capture());
            }
            let old = std::mem::replace(inside, cursor.is_over(b));
            if old || *inside {
                return Some(iced::widget::Action::request_redraw());
            }
        }
        None
    }
    fn mouse_interaction(
        &self,
        _: &bool,
        b: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if !self.playing && self.hit(b, cursor).is_some() {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
    fn draw(
        &self,
        _: &bool,
        renderer: &Renderer,
        theme: &Theme,
        b: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let ui = colors(theme);
        let mut f = Frame::new(renderer, b.size());
        rect(&mut f, 0., 0., b.width, b.height, ui.dark);
        rect(&mut f, 0., 0., LEFT - 4., b.height, ui.base);
        let hover = self.hit(b, cursor);
        if self.piano {
            self.keyboard(ui, &mut f, b, hover);
        } else {
            self.neck(ui, &mut f, b, hover);
        }
        let ui = self.ui;
        let info = match hover {
            Some(Input::Key(p)) => Some(tuning::pitch(p)),
            Some(Input::Fret(s, n)) => Some(ui.lang.format(
                "{}   String {} Fret {}",
                &[
                    format_args!(
                        "{}",
                        tuning::pitch(self.track.pitch_of(&cecilia_core::Note::new(s, n)))
                    ),
                    format_args!("{}", s + 1),
                    format_args!("{}", n),
                ],
            )),
            _ => None,
        };
        let name = if self.piano {
            ui.tr("Piano keyboard")
        } else if self.views.left {
            ui.tr("Left-handed")
        } else {
            ui.tr("Fretboard")
        };
        label(
            &mut f,
            LEFT / 2.,
            (b.height + 58.) * 0.5,
            info.as_deref().unwrap_or(name),
            13.,
            if info.is_some() { GOLD } else { ui.dim },
        );
        vec![f.into_geometry()]
    }
}

const DRUM_HEIGHT: f32 = 102.;
const GROUPS: [(&str, &[u8]); 6] = [
    (
        "Basic kit",
        &[36, 38, 37, 42, 46, 44, 43, 47, 50, 49, 51, 53],
    ),
    (
        "More drums",
        &[35, 40, 39, 41, 45, 48, 52, 55, 57, 59, 54, 56],
    ),
    (
        "Percussion I",
        &[58, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70],
    ),
    (
        "Percussion II",
        &[71, 72, 73, 74, 75, 76, 77, 78, 79, 80, 81],
    ),
    ("Extended I", &[27, 28, 29, 30, 31, 32, 33, 34]),
    ("Extended II", &[82, 83, 84, 85, 86, 87]),
];

pub fn drum_button(ui: Ui, a: &App) -> El<'static> {
    key(
        ui.tr("Drums"),
        Some(Msg::Instrument(Input::Fretboard)),
        58.,
        if a.instruments.drums {
            ui.active
        } else {
            ui.btn
        },
        ui.tr("Drum kit  ⌘F6"),
    )
}

pub fn kit(ui: Ui, a: &App) -> El<'static> {
    let names = GROUPS.map(|(name, _)| name);
    let (name, keys) = GROUPS.get(a.instruments.drum_group).unwrap_or(&GROUPS[0]);
    let groups = pick_list(
        names.map(|v| ui.choice(v)),
        Some(ui.choice(*name)),
        move |group| {
            Msg::Instrument(Input::DrumGroup(
                names.iter().position(|&s| s == group.value).unwrap_or(0),
            ))
        },
    )
    .width(104)
    .padding([4, 6])
    .text_size(12);
    let notes = a.instrument_notes();
    let voice = ui.voices()[a.doc.active_voice];
    let selected = a
        .selected
        .filter(|_| !a.playing && a.listening.is_none())
        .map(crate::drums::key);
    let controls = column![
        row![
            key(
                "‹",
                (!a.playing).then_some(Msg::Step(false)),
                32.,
                ui.btn,
                ui.tr("Previous beat")
            ),
            key(
                "›",
                (!a.playing).then_some(Msg::Step(true)),
                32.,
                ui.btn,
                ui.tr("Next beat")
            ),
            key(
                "×",
                Some(Msg::Instrument(Input::Fretboard)),
                32.,
                ui.dark,
                ui.tr("Close drums")
            )
        ]
        .spacing(4),
        groups,
        text(ui.lang.format(
            "Voice {} · MIDI",
            &[format_args!("{}", a.doc.active_voice + 1)]
        ))
        .size(12)
        .color(voice)
        .center()
        .width(104)
    ]
    .spacing(8)
    .padding([8, 7]);
    let mut pads = row![controls].align_y(Center);
    for &k in *keys {
        let active = notes.iter().any(|q| q.current && q.pitch == k);
        let focus = selected == Some(k);
        let color = if focus {
            ui.selected
        } else if active {
            voice
        } else {
            ui.white
        };
        let content = column![
            text(ui.tr(crate::drums::name(k)))
                .width(Fill)
                .center()
                .color(color)
                .size(12),
            canvas(DrumHead(k, color)).height(52).width(Fill),
            text(k.to_string())
                .font(BOLD)
                .size(12)
                .width(Fill)
                .center()
                .color(if focus {
                    ui.selected
                } else if active {
                    voice
                } else {
                    ui.dim
                })
        ]
        .spacing(3);
        let pad = button(content)
            .padding([5, 0])
            .width(Fill)
            .height(DRUM_HEIGHT)
            .style(move |_, state| button::Style {
                background: Some(
                    if focus {
                        ui.active
                    } else if matches!(state, button::Status::Hovered | button::Status::Pressed) {
                        ui.btn
                    } else {
                        ui.base
                    }
                    .into(),
                ),
                ..Default::default()
            })
            .on_press_maybe((!a.playing).then_some(Msg::Instrument(Input::Drum(k))));
        pads = pads.push(pad);
    }
    container(pads)
        .height(DRUM_HEIGHT)
        .style(move |_| container::background(ui.dark))
        .into()
}

struct DrumHead(u8, Color);
impl canvas::Program<Msg> for DrumHead {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        b: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        use cecilia_core::drums::{is_cymbal, position};
        let mut f = Frame::new(renderer, b.size());
        for i in 0..5 {
            rect(
                &mut f,
                0.,
                10. + i as f32 * 8.,
                b.width,
                1.,
                color!(0x696969),
            );
        }
        let x = b.width / 2.;
        let y = 42. - position(self.0) as f32 * 4.;
        if is_cymbal(self.0) {
            for s in [-1., 1.] {
                f.stroke(
                    &Path::line(
                        Point::new(x - 4., y - 4. * s),
                        Point::new(x + 4., y + 4. * s),
                    ),
                    canvas::Stroke::default().with_color(self.1).with_width(2.3),
                );
            }
            if self.0 == 46 {
                f.stroke(
                    &Path::circle(Point::new(x, y), 6.),
                    canvas::Stroke::default().with_color(self.1).with_width(1.),
                );
            }
        } else {
            f.fill(&Path::circle(Point::new(x, y), 4.4), self.1);
        }
        vec![f.into_geometry()]
    }
}
