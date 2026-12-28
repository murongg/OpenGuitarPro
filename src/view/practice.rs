use super::*;
use crate::practice::{Mode, Settings};
use iced::widget::column;

pub fn clock_controls(ui: Ui, a: &App) -> El<'static> {
    let light = match a.beat_light() {
        Some(true) => color!(0x31886a),
        Some(false) => color!(0x976121),
        None => ui.black,
    };
    let toggle = |title: &'static str, tip: &'static str, active, action| {
        tooltip(
            button(text(title).size(13).font(BOLD).center().width(Fill))
                .width(24)
                .height(20)
                .padding(1)
                .style(paint(
                    if light != ui.black {
                        light
                    } else if active {
                        ui.active
                    } else {
                        ui.dark
                    },
                    3.,
                ))
                .on_press(action),
            text(tip).size(12),
            Position::Bottom,
        )
        .style(|t| container::background(colors(t).black))
    };
    row![
        toggle(
            "1·2",
            ui.tr("Playback count-in"),
            a.practice.count > 0,
            Msg::Countdown
        ),
        toggle(
            "♩",
            ui.tr("Metronome"),
            a.practice.metronome,
            Msg::Metronome
        )
    ]
    .spacing(2)
    .into()
}

fn number(value: u16, update: impl Fn(u16) -> Settings + 'static) -> El<'static> {
    let value = if value == 0 {
        String::new()
    } else {
        value.to_string()
    };
    text_input("—", &value)
        .on_input(move |s| Msg::PracticeSettings(update(s.trim().parse().unwrap_or(0))))
        .on_submit(Msg::Create)
        .width(61)
        .padding([5, 7])
        .size(14)
        .into()
}

pub fn settings(
    ui: Ui,
    s: Settings,
    warning: Option<&'static str>,
    score: &cecilia_core::Score,
) -> El<'static> {
    use Mode::*;
    let written_bpm = score.tempo;
    let mut modes = row![].spacing(3);
    for (mode, name) in [
        (Original, ui.tr("Original speed")),
        (Relative, ui.tr("Relative")),
        (Fixed, ui.tr("Fixed BPM")),
        (Progressive, ui.tr("Speed trainer")),
    ] {
        if !mode.supported(score) {
            continue;
        }
        modes = modes.push(key(
            name,
            Some(Msg::PracticeSettings(Settings { mode, ..s })),
            if Fixed.supported(score) { 103. } else { 138. },
            if mode == s.mode { ui.active } else { ui.btn },
            name,
        ));
    }
    let speed: El = match s.mode {
        Original => text(ui.tr("Follow the score tempo and automation."))
            .size(14)
            .color(ui.dim)
            .into(),
        Progressive => column![
            row![
                label(ui.tr("From")),
                number(s.start, move |start| Settings { start, ..s }),
                label(ui.tr("% to")),
                number(s.end, move |end| Settings { end, ..s }),
                label("%")
            ]
            .spacing(9)
            .align_y(Center),
            row![
                label(ui.tr("Every")),
                number(s.repetitions, move |repetitions| Settings {
                    repetitions,
                    ..s
                }),
                label(ui.tr("loops add")),
                number(s.step, move |step| Settings { step, ..s }),
                label(ui.tr("points"))
            ]
            .spacing(9)
            .align_y(Center),
            text(ui.tr("F9 enables looping. Hold the target tempo until restarting."))
                .size(12)
                .color(ui.dim)
        ]
        .spacing(9)
        .into(),
        Relative | Fixed => {
            let fixed = s.mode == Fixed;
            let (v, values): (u16, &[u16]) = if fixed {
                (s.bpm, &[60, 80, 100, 120, 140])
            } else {
                (s.relative, &[25, 40, 50, 60, 75, 90, 100])
            };
            let change = move |v| {
                if fixed {
                    Settings { bpm: v, ..s }
                } else {
                    Settings { relative: v, ..s }
                }
            };
            let mut choices = row![].spacing(4);
            for &n in values {
                choices = choices.push(key(
                    if fixed {
                        n.to_string()
                    } else {
                        format!("{n}%")
                    },
                    Some(Msg::PracticeSettings(change(n))),
                    if fixed { 81. } else { 56. },
                    if n == v { ui.active } else { ui.btn },
                    ui.tr("Speed"),
                ));
            }
            let mut custom = row![
                label(ui.tr("Custom")),
                number(v, change),
                label(if fixed { "BPM" } else { "%" }),
                text("10 – 300").color(ui.dim).size(12)
            ]
            .spacing(10)
            .align_y(Center);
            if fixed && (10..=300).contains(&written_bpm) {
                custom = custom.push(key(
                    ui.lang
                        .format("Original {written_bpm}", &[format_args!("{}", written_bpm)]),
                    Some(Msg::PracticeSettings(change(written_bpm as u16))),
                    84.,
                    ui.btn,
                    ui.tr("Use original tempo"),
                ));
            }
            column![
                choices,
                custom,
                text(if fixed {
                    ui.tr("Ignore tempo changes, keep meters and repeats.")
                } else {
                    ui.tr("Scale all tempos proportionally.")
                })
                .size(13)
                .color(ui.dim)
            ]
            .spacing(9)
            .into()
        }
    };
    let mut counts = row![container(label(ui.tr("Count-in"))).width(73)]
        .spacing(4)
        .align_y(Center);
    for count in 0..=4 {
        counts = counts.push(key(
            if count == 0 {
                ui.tr("Off").into()
            } else {
                ui.lang.format("{count} bars", &[format_args!("{}", count)])
            },
            Some(Msg::PracticeSettings(Settings { count, ..s })),
            65.,
            if s.count == count { ui.active } else { ui.btn },
            ui.tr("Count-in before playback"),
        ));
    }
    let mut between = checkbox(s.between)
        .label(ui.tr("Count in on each loop"))
        .size(15)
        .text_size(13);
    if s.count > 0 {
        between =
            between.on_toggle(move |between| Msg::PracticeSettings(Settings { between, ..s }));
    }
    let mut panel = column![
        modes,
        container(speed).center_y(114),
        rule::horizontal(1),
        row![
            checkbox(s.metronome)
                .label(ui.tr("Metronome"))
                .size(16)
                .text_size(14)
                .on_toggle(move |metronome| Msg::PracticeSettings(Settings { metronome, ..s })),
            checkbox(s.visual)
                .label(ui.tr("Visual beat"))
                .size(16)
                .text_size(14)
                .on_toggle(move |visual| Msg::PracticeSettings(Settings { visual, ..s })),
            between
        ]
        .spacing(18)
        .align_y(Center),
        row![
            container(label(ui.tr("Volume"))).width(63),
            slider(0..=100, s.volume, move |volume| Msg::PracticeSettings(
                Settings { volume, ..s }
            )),
            text(format!("{}%", s.volume)).width(44).size(13)
        ]
        .spacing(10)
        .align_y(Center),
        counts,
        text(
            ui.tr("Set volume to zero for visual beats only. Practice settings apply to this tab.")
        )
        .size(12)
        .color(ui.dim)
    ]
    .spacing(12);
    if let Some(msg) = warning {
        panel = panel.push(text(msg).color(color!(0xff956d)).size(13));
    }
    panel.into()
}
