use super::*;
use cecilia_core::{DurationValue, TripletFeel as Feel};
use iced::{
    Rectangle, Renderer, mouse,
    widget::{canvas::Frame, column},
};

pub(super) fn panel<'a>(
    ui: Ui,
    title: &'static str,
    width: f32,
    body: El<'a>,
    remove: Option<Msg>,
    valid: bool,
) -> El<'a> {
    let mut buttons = row![].spacing(12);
    if let Some(msg) = remove {
        buttons = buttons.push(key(
            ui.tr("Remove"),
            Some(msg),
            46.,
            ui.btn,
            ui.tr("Remove"),
        ));
    }
    let buttons = buttons
        .push(space().width(Fill))
        .push(key(
            ui.tr("Cancel"),
            Some(Msg::Cancel),
            46.,
            ui.btn,
            ui.tr("Cancel  Esc"),
        ))
        .push(key(
            ui.tr("OK"),
            valid.then_some(Msg::Create),
            46.,
            ui.active,
            ui.tr("OK  Return"),
        ));
    let content = container(column![text(title).font(BOLD).size(18), body, buttons].spacing(24))
        .width(width)
        .padding(14)
        .style(move |_| container::Style {
            background: Some(ui.base.into()),
            text_color: Some(ui.white),
            border: border::rounded(13).color(ui.btn).width(1),
            ..Default::default()
        });
    container(content)
        .center(Fill)
        .style(move |_| container::background(Color::from_rgba(0., 0., 0., 0.5)))
        .into()
}

pub(super) fn tuplet(ui: Ui, values: &[String; 2]) -> El<'_> {
    let field = |i: usize| {
        let value = &values[i];
        let n = value.parse::<u8>().unwrap_or(0);
        let arrow = |label: &'static str, v: Option<u8>| {
            button(text(label).size(9).center().width(Fill))
                .width(18)
                .height(13)
                .padding(0)
                .style(paint(ui.btn, 2.))
                .on_press_maybe(v.filter(|n| *n > 0).map(|n| Msg::Ratio(i, n.to_string())))
        };
        row![
            text_input("", value)
                .id(if i == 0 { "enters" } else { "times" })
                .on_input(move |s| Msg::Ratio(i, s))
                .on_submit(Msg::Create)
                .width(40)
                .size(14)
                .padding(4),
            column![arrow("▲", n.checked_add(1)), arrow("▼", n.checked_sub(1))].spacing(1)
        ]
        .align_y(Center)
    };
    let valid = crate::rhythm::ratio(values).is_some();
    let preview = if valid {
        format!("{}:{}", values[0], values[1])
    } else {
        ui.tr("Enter two different values from 1 to 255").into()
    };
    let body = column![
        row![
            text("┌────").size(13),
            text(preview)
                .font(SERIF)
                .size(if valid { 20 } else { 12 })
                .color(if valid { ui.white } else { color!(0xff956d) })
                .center()
                .width(Fill),
            text("────┐").size(13)
        ]
        .align_y(Center),
        row![
            field(0),
            text(ui.tr("notes equal")).size(13),
            field(1),
            text(ui.tr("Note")).size(13)
        ]
        .spacing(6)
        .align_y(Center)
    ]
    .spacing(22);
    panel(
        ui,
        ui.tr("Custom tuplet"),
        248.,
        body.into(),
        Some(Msg::RemoveTuplet),
        valid,
    )
}

fn label_for(feel: Feel) -> &'static str {
    match feel {
        Feel::None => "Straight",
        Feel::Eighth => "Swing eighths",
        Feel::Sixteenth => "Swing sixteenths",
        Feel::DottedEighth => "Dotted eighths",
        Feel::DottedSixteenth => "Dotted sixteenths",
        Feel::ScottishEighth => "Scotch eighths",
        Feel::ScottishSixteenth => "Scotch sixteenths",
    }
}

pub(super) fn feel(ui: Ui, selected: Feel) -> El<'static> {
    let choice = |f: Feel| {
        let contents = column![
            canvas(Mark(f)).width(70).height(36),
            text(ui.tr(label_for(f))).size(13)
        ]
        .align_x(Center)
        .spacing(6);
        button(container(contents).center(Fill))
            .width(if f == Feel::None { 112. } else { 168. })
            .height(81)
            .padding(0)
            .style(paint(if f == selected { ui.active } else { ui.btn }, 4.))
            .on_press(Msg::SetFeel(f))
    };
    let body = column![
        row![choice(Feel::Eighth), choice(Feel::Sixteenth)].spacing(2),
        row![choice(Feel::DottedEighth), choice(Feel::DottedSixteenth)].spacing(2),
        row![
            choice(Feel::ScottishEighth),
            choice(Feel::ScottishSixteenth)
        ]
        .spacing(2),
        choice(Feel::None)
    ]
    .align_x(Center)
    .spacing(2);
    panel(ui, ui.tr("Triplet"), 366., body.into(), None, true)
}

pub(super) fn indicator(ui: Ui, value: Feel) -> El<'static> {
    let icon = button(canvas(Mark(value)).width(34).height(18))
        .padding([0, 3])
        .on_press(Msg::Feel)
        .style(paint(ui.black, 3.));
    tooltip(
        icon,
        text(format!("{}  ⌘/", ui.tr(label_for(value)))).size(12),
        Position::FollowCursor,
    )
    .style(|t| container::background(colors(t).black))
    .into()
}

struct Mark(Feel);
impl canvas::Program<Msg> for Mark {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let ui = colors(theme);
        let mut frame = Frame::new(renderer, bounds.size());
        draw_mark(&mut frame, self.0, ui.white, bounds.width);
        vec![frame.into_geometry()]
    }
}

fn draw_mark(f: &mut Frame, feel: Feel, color: Color, width: f32) {
    f.fill(
        &crate::sheet::path(&crate::rhythm::mark(feel, width)),
        color,
    );
}

fn duration_button(ui: Ui, denominator: u32, active: bool, action: Msg) -> El<'static> {
    use super::palette::Glyph;
    use cecilia_engrave::symbols::{Icon, palette_icon};
    let Icon::Row(chars) = palette_icon(&format!("duration {}", denominator)) else {
        unreachable!()
    };
    button(canvas(Glyph(chars, ui.white)).width(24).height(24))
        .padding(0)
        .style(paint(if active { ui.btn } else { ui.base }, 4.))
        .on_press(action)
        .into()
}

fn rate_control<'a>(
    ui: Ui,
    rates: &[u32],
    selected: u32,
    msg: impl Fn(u32) -> Msg + Copy + 'a,
) -> El<'a> {
    let mut presets = row![];
    let mut right = 0.;
    for &rate in rates {
        let x = 246. * (rate - rates[0]) as f32 / (rates[rates.len() - 1] - rates[0]).max(1) as f32;
        let btn = duration_button(ui, 3840 / rate, selected == rate, msg(rate));
        presets = presets.push(space().width(x - right)).push(btn);
        right = x + 24.;
    }
    column![
        presets,
        slider(rates[0]..=rates[rates.len() - 1], selected, msg).style(rate_style)
    ]
    .spacing(5)
    .into()
}

fn rate_style(theme: &Theme, s: slider::Status) -> slider::Style {
    let ui = colors(theme);
    let mut style = slider::default(theme, s).with_circular_handle(7.);
    style.handle.background = ui.white.into();
    style.rail.backgrounds = (ui.accent.into(), ui.btn.into());
    style.rail.width = 4.;
    style
}

pub(super) fn ornament(ui: Ui, e: &crate::ornament::Editor) -> El<'_> {
    let mut body = column![].spacing(8);
    let title = if let Some(f) = &e.trill {
        let arrow = |label: &'static str, by| {
            button(text(label).size(9).center().width(Fill))
                .width(18)
                .height(13)
                .padding(0)
                .style(paint(ui.btn, 2.))
                .on_press(Msg::TrillFret(f.step(by).to_string()))
        };
        let label = |s: &'static str| {
            text(s)
                .width(137)
                .align_x(iced::alignment::Horizontal::Right)
                .size(14)
        };
        body = body
            .push(text(ui.tr("Fret space")).font(BOLD).size(15))
            .push(row![label(ui.tr("Main fret")), text(f.main.to_string()).size(14)].spacing(8))
            .push(
                row![
                    label(ui.tr("Select alternate fret")),
                    row![
                        text_input("", &f.value)
                            .id("trill-fret")
                            .on_input(Msg::TrillFret)
                            .on_submit(Msg::Create)
                            .size(14)
                            .padding(4)
                            .width(42),
                        column![arrow("▲", 1), arrow("▼", -1)].spacing(1)
                    ]
                ]
                .spacing(8)
                .align_y(Center),
            );
        if !e.valid() {
            body = body.push(
                text(ui.lang.format(
                    "Choose a different fret from 0 to {}",
                    &[format_args!("{}", f.max)],
                ))
                .color(color!(0xff956d))
                .size(12),
            );
        }
        body = body.push(space().height(6));
        ui.tr("Trill")
    } else {
        ui.tr("Tremolo picking")
    };
    let speeds = e.speeds();
    let rates = speeds.map(|d| d.ticks());
    body = body
        .push(text(ui.tr("Tempo")).font(BOLD).size(15))
        .push(rate_control(ui, &rates, e.speed.ticks(), move |t| {
            Msg::OrnamentSpeed(
                speeds
                    .into_iter()
                    .min_by_key(|v| v.ticks().abs_diff(t))
                    .unwrap(),
            )
        }));
    if e.trill.is_some() && e.speed != DurationValue::Sixteenth {
        body = body.push(
            text(ui.tr("Save as .gp5 for this trill speed"))
                .size(12)
                .color(ui.dim),
        );
    }
    panel(
        ui,
        title,
        298.,
        body.into(),
        e.existing.then_some(Msg::RemoveOrnament),
        e.valid(),
    )
}

pub(super) fn stroke(ui: Ui, ed: &crate::stroke::Editor) -> El<'static> {
    let mut presets = row![];
    let mut right = 0.;
    for t in [30, ed.limit / 4, ed.limit / 2, ed.limit] {
        if t < 30 || (right > 0. && t == 30) {
            continue;
        }
        let x = if ed.limit == 30 {
            246.
        } else {
            246. * (t - 30) as f32 / (ed.limit - 30) as f32
        };
        presets = presets.push(space().width(x - right)).push(duration_button(
            ui,
            1920 / t,
            ed.ticks == t,
            Msg::StrokeTicks(t),
        ));
        right = x + 24.;
    }
    let body = column![
        text(ui.tr("Duration")).font(BOLD).size(14),
        presets,
        slider(
            30..=ed.limit.max(31),
            if ed.limit == 30 { 31 } else { ed.ticks },
            Msg::StrokeTicks
        )
        .style(rate_style),
        space().height(4),
        text(ui.tr("Start")).font(BOLD).size(14),
        row![
            text(ui.tr("End on time")).size(13),
            slider(0..=100, ed.start, Msg::StrokeStart).style(rate_style),
            text(ui.tr("Start on time")).size(13)
        ]
        .spacing(6)
        .align_y(Center)
    ]
    .spacing(6);
    panel(
        ui,
        ui.tr(ed.gesture.title()),
        298.,
        body.into(),
        ed.existing.then_some(Msg::RemoveStroke),
        true,
    )
}

pub(super) fn hold(ui: Ui, ed: &crate::fermata::Editor) -> El<'static> {
    use cecilia_core::FermataKind::*;
    let mut choices = row![].spacing(6);
    for (k, name) in [
        (Short, ui.tr("Short")),
        (Medium, ui.tr("Medium")),
        (Long, ui.tr("Long")),
    ] {
        choices = choices.push(key(
            name,
            Some(Msg::HoldKind(k)),
            94.,
            if k == ed.mark.kind { ui.active } else { ui.btn },
            ui.tr("Fermata type"),
        ));
    }
    let v = (ed.mark.length.clamp(0., 1.) * 100.).round() as u16;
    panel(
        ui,
        ui.tr("Fermata"),
        332.,
        column![
            choices,
            text(ui.lang.format("Length {v}%", &[format_args!("{}", v)])).size(14),
            slider(0..=100, v, Msg::HoldPercent)
        ]
        .spacing(12)
        .into(),
        ed.existing.then_some(Msg::RemoveFermata),
        true,
    )
}
