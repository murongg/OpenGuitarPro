use super::*;
use iced::widget::column;

struct Icon(Color);

impl canvas::Program<Msg> for Icon {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        b: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut f = Frame::new(renderer, b.size());
        for (x, y) in [
            (b.width / 2. - 5., 8.),
            (b.width / 2., 15.),
            (b.width / 2. + 5., 10.),
        ] {
            f.fill_rectangle(Point::new(x - 0.75, 5.), Size::new(1.5, 14.), self.0);
            f.fill_rectangle(Point::new(x - 2., y), Size::new(4., 3.), self.0);
        }
        vec![f.into_geometry()]
    }
}

pub(super) fn button_for(ui: Ui, i: usize, on: bool, bg: Color, width: f32) -> El<'static> {
    tooltip(
        button(
            canvas(Icon(if on { ui.white } else { ui.muted }))
                .width(width)
                .height(24),
        )
        .padding(0)
        .style(paint(bg, 2.))
        .on_press(Msg::Equalizer(i)),
        text(if on {
            ui.tr("Track EQ · On")
        } else {
            ui.tr("Track EQ · Off")
        })
        .size(12),
        Position::FollowCursor,
    )
    .style(|t| container::background(colors(t).black))
    .into()
}

const PRESETS: [(&str, [i16; 9]); 6] = [
    ("Flat", [0; 9]),
    (
        "Acoustic guitar",
        [-180, -160, 120, 0, 100, 80, 240, 0, 140],
    ),
    (
        "Electric Guitar",
        [-280, 120, 0, 140, 250, -50, 120, -180, -200],
    ),
    ("Bass", [260, 120, -180, 0, -120, -230, 100, -280, -120]),
    ("Drums", [200, -250, 180, 80, 0, 0, 200, 80, 140]),
    ("Bright", [-100, 0, 0, 0, 0, 0, 120, 0, 250]),
];

fn band(
    ui: Ui,
    eq: Equalizer,
    label: &'static str,
    indices: std::ops::Range<usize>,
) -> El<'static> {
    let mut knobs = row![].align_y(Center);
    let width = indices.len() as f32 * 42.;
    for i in indices {
        let value = eq.value(i);
        let (unit, reading) = match i {
            2 | 5 | 7 => ("Hz", format!("{value:.0}")),
            3 => ("Q", format!("{value:.2}")),
            _ => ("dB", format!("{value:+.1}")),
        };
        knobs = knobs.push(
            column![
                text(unit).color(ui.dim).size(11),
                Dial(Control::Band(i, eq), eq.knobs[i]).view(ui, 42.),
                text(reading)
                    .size(11)
                    .color(if eq.enabled && eq.knobs[i] != 0 {
                        ui.accent
                    } else {
                        ui.dim
                    }),
            ]
            .align_x(Center),
        );
    }
    column![knobs, text(label).size(12)]
        .spacing(5)
        .width(width)
        .align_x(Center)
        .into()
}

pub(in crate::view) fn panel(ui: Ui, a: &App, i: usize, size: Size, scroll: f32) -> El<'static> {
    let track = &a.doc.score.tracks[i];
    let eq = track.equalizer;
    let selected = PRESETS
        .iter()
        .find(|(_, values)| *values == eq.knobs)
        .map(|(name, _)| *name);
    let presets = pick_list(
        PRESETS.map(|p| ui.choice(p.0)),
        selected.map(|v| ui.choice(v)),
        |name| {
            let (_, knobs) = PRESETS
                .iter()
                .find(|(label, _)| *label == name.value)
                .unwrap();
            Msg::SetEqualizer(Equalizer {
                enabled: true,
                knobs: *knobs,
            })
        },
    )
    .placeholder(ui.tr("Custom"))
    .width(116)
    .text_size(12)
    .padding([4, 9])
    .style(move |_, _| pick_list::Style {
        background: ui.btn.into(),
        text_color: ui.white,
        placeholder_color: ui.white,
        handle_color: ui.white,
        border: border::rounded(5),
    });
    let header = row![
        toggler(eq.enabled)
            .size(18)
            .on_toggle(move |enabled| Msg::SetEqualizer(Equalizer { enabled, ..eq })),
        text(format!("{}. {}", i + 1, clip(&track.name, 16)))
            .size(13)
            .width(Fill)
            .wrapping(text::Wrapping::None),
        presets,
        key(
            "×",
            Some(Msg::Create),
            22.,
            ui.base,
            ui.tr("Close and keep changes")
        )
    ]
    .align_y(Center)
    .spacing(8);
    let bands = row![
        band(ui, eq, ui.tr("Lows"), 0..1),
        band(ui, eq, ui.tr("Low mid"), 1..3),
        band(ui, eq, ui.tr("Mid"), 3..6),
        band(ui, eq, ui.tr("High mid"), 6..8),
        band(ui, eq, ui.tr("Highs"), 8..9)
    ]
    .spacing(6);
    let popup = container(column![header, rule::horizontal(1), bands].spacing(10))
        .padding(12)
        .width(428)
        .style(move |_| container::Style {
            background: Some(ui.base.into()),
            text_color: Some(ui.white),
            border: border::rounded(7).color(ui.btn).width(1.),
            shadow: iced::Shadow {
                color: Color::BLACK.scale_alpha(0.32),
                offset: iced::Vector::new(0., 4.),
                blur_radius: 14.,
            },
            ..Default::default()
        });
    let height = a.tracks_height(size.height);
    let max_scroll = (a.doc.score.tracks.len() as f32 * 25. - 1. - height).max(0.);
    let above = 24. + height - (i as f32 * 25. - scroll.min(max_scroll)).clamp(0., height) + 4.;
    let x = (timeline::left(size.width) - 228.).max(6.);
    let dismiss = mouse_area(space().width(Fill).height(Fill))
        .on_press(Msg::Create)
        .on_right_press(Msg::Create);
    iced::widget::stack![
        dismiss,
        container(opaque(popup)).align_bottom(Fill).padding(
            iced::Padding::new(0.)
                .bottom(above.min((size.height - 150.).max(0.)))
                .left(x)
        )
    ]
    .into()
}
