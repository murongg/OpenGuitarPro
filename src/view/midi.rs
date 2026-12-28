use super::*;
use crate::midi::{Action, Editor};
use cecilia_core::DurationValue;
use cecilia_formats::midi::Options;
use iced::widget::column;

pub(super) fn panel(ui: Ui, ed: &Editor, track_count: usize) -> El<'_> {
    let heading = |s: &'static str| text(ui.tr(s)).size(15).font(BOLD);
    let action = |s: &'static str, msg: Option<Msg>, active: bool| {
        button(text(ui.tr(s)).size(13))
            .padding([7, 13])
            .style(paint(if active { ui.active } else { ui.btn }, 6.))
            .on_press_maybe(msg)
    };
    let parts = &ed.file.parts;
    let mut number = if ed.current { track_count } else { 0 };
    let mut rows = column![].spacing(3);
    for (i, p) in parts.iter().enumerate() {
        if p.enabled {
            number += 1;
        }
        let bg = if ed.focus == i { ui.btn } else { ui.dark };
        let select = checkbox(p.enabled)
            .size(16)
            .on_toggle(move |on| Msg::Midi(Action::Select(i, on)));
        let name = button(row![
            text(if p.enabled {
                format!("{number}.")
            } else {
                String::new()
            })
            .width(26)
            .size(13)
            .color(ui.dim),
            text(&p.name)
                .width(Fill)
                .size(13)
                .wrapping(text::Wrapping::None)
        ])
        .width(Fill)
        .clip(true)
        .style(paint(bg, 4.))
        .on_press(Msg::Midi(Action::Focus(i)));
        let instrument = match p.program {
            _ if p.drums => "Drums",
            24 => "Nylon Guitar",
            25 => "Acoustic guitar",
            26..=31 => "Electric Guitar",
            32..=39 => "Bass",
            _ => "Auto",
        };
        let instruments = [
            (None, "Auto"),
            (Some(Instrument::Nylon), "Nylon Guitar"),
            (Some(Instrument::Steel), "Acoustic guitar"),
            (Some(Instrument::Electric), "Electric Guitar"),
            (Some(Instrument::Bass), "Bass"),
            (Some(Instrument::Drums), "Drums"),
        ]
        .map(|(value, key)| Choice {
            value,
            label: ui.tr(key).to_owned(),
        });
        let selected = Choice {
            value: None,
            label: format!("{:03}   {}", p.program, ui.tr(instrument)),
        };
        let picker = pick_list(instruments.to_vec(), Some(selected), move |c| {
            Msg::Midi(Action::Instrument(i, c.value))
        })
        .width(196)
        .text_size(12)
        .padding(6);
        let custom = p.options.is_some();
        let settings = key(
            if custom { "●" } else { "⋮" },
            Some(Msg::Midi(Action::Individual(i))),
            24.,
            if ed.individual && ed.focus == i {
                ui.active
            } else if custom {
                ui.btn
            } else {
                bg
            },
            ui.tr(if custom {
                "Custom track settings"
            } else {
                "Track settings"
            }),
        );
        rows = rows.push(
            container(
                row![select, name, picker, settings]
                    .spacing(5)
                    .align_y(Center),
            )
            .padding([4, 9])
            .style(move |_| container::background(bg)),
        );
    }
    let all = checkbox(parts.iter().all(|p| p.enabled))
        .size(16)
        .label(ui.tr("All tracks"))
        .text_size(13)
        .on_toggle(|on| Msg::Midi(Action::All(on)));
    let list = container(column![
        container(all).padding([10, 9]),
        slim(rows).height(Fill)
    ])
    .padding(4)
    .height(Fill)
    .style(move |_| container::Style {
        background: Some(ui.dark.into()),
        border: border::rounded(9),
        ..Default::default()
    });
    let header = row![
        text(ui.tr("MIDI import")).font(BOLD).size(21).width(Fill),
        action(
            "New score",
            Some(Msg::Midi(Action::Current(false))),
            !ed.current
        ),
        action(
            "Current score",
            Some(Msg::Midi(Action::Current(true))),
            ed.current
        )
    ]
    .spacing(4)
    .align_y(Center);
    let opts = ed.track_options();
    let global = ed.options;
    let switch = |key: &'static str, on: bool, conductor: bool, set: fn(&mut Options, bool)| {
        let enabled = !conductor || !ed.current;
        let mut toggle = toggler(enabled && on).size(17);
        if enabled {
            toggle = toggle.on_toggle(move |v| {
                let mut o = if conductor { global } else { opts };
                set(&mut o, v);
                Msg::Midi(if conductor {
                    Action::Conductor(o)
                } else {
                    Action::Options(o)
                })
            });
        }
        row![
            text(ui.tr(key))
                .size(13)
                .width(Fill)
                .color(if enabled { ui.white } else { ui.muted }),
            toggle
        ]
        .align_y(Center)
        .height(24)
    };
    use DurationValue::*;
    let grid = |value: DurationValue| Choice {
        value,
        label: format!("1/{}", value.denominator()),
    };
    let grids = [Quarter, Eighth, Sixteenth, ThirtySecond, SixtyFourth].map(grid);
    let quantize = pick_list(grids.to_vec(), Some(grid(opts.grid)), move |c| {
        Msg::Midi(Action::Options(Options {
            grid: c.value,
            ..opts
        }))
    })
    .text_size(12)
    .width(80)
    .padding(5);
    let scope = |label: &'static str, selected: bool, action: Action| {
        button(text(ui.tr(label)).size(12).width(Fill).center())
            .padding([5, 2])
            .width(Fill)
            .style(paint(if selected { ui.active } else { ui.btn }, 5.))
            .on_press(Msg::Midi(action))
    };
    let notes = column![
        row![
            scope("All tracks", !ed.individual, Action::Global),
            scope("This track", ed.individual, Action::Individual(ed.focus))
        ]
        .spacing(3),
        row![text(ui.tr("Quantization")).size(13).width(Fill), quantize].align_y(Center),
        switch("Extend notes", opts.extend, false, |o, b| o.extend = b),
        switch("Dot", opts.dotted, false, |o, b| o.dotted = b),
        switch("Multiple voices", opts.voices, false, |o, b| o.voices = b),
        switch("Triplet", opts.triplets, false, |o, b| o.triplets = b),
        switch("Bends and whammy", opts.bends, false, |o, b| o.bends = b)
    ]
    .spacing(6)
    .width(Fill);
    let score = column![
        container(heading("Score options"))
            .height(26)
            .align_y(Center),
        switch("Time signature", global.meter, true, |o, b| o.meter = b),
        switch("Key", global.key, true, |o, b| o.key = b),
        switch("Tempo", global.tempo, true, |o, b| o.tempo = b)
    ]
    .spacing(6)
    .width(Fill);
    let left = column![
        header,
        text(clip(&ed.name, 42)).size(13).color(ui.dim),
        list,
        row![notes, score].spacing(32)
    ]
    .spacing(14)
    .width(iced::Length::FillPortion(3));
    let mut right = column![heading("Preview")]
        .spacing(12)
        .width(iced::Length::FillPortion(2))
        .height(Fill);
    if let Some(page) = &ed.preview {
        right = right.push(canvas(ScorePreview(page)).width(Fill).height(Fill));
    }
    let mut footer = row![
        action(
            if ed.individual {
                "Reset track"
            } else {
                "Reset"
            },
            Some(Msg::Midi(Action::Reset)),
            false
        ),
        space().width(Fill)
    ]
    .align_y(Center)
    .spacing(10);
    if let Some(s) = &ed.warning {
        footer = footer.push(text(ui.tr(s)).color(ui.voice).size(13));
    }
    let enabled = parts.iter().any(|p| p.enabled);
    footer = footer
        .push(action("Cancel", Some(Msg::Cancel), false))
        .push(action("Import", enabled.then_some(Msg::Create), enabled));
    let panel = container(
        column![
            row![left, right].spacing(26).height(Fill),
            rule::horizontal(1),
            footer
        ]
        .spacing(16),
    )
    .width(Fill)
    .height(Fill)
    .max_width(1000)
    .max_height(675)
    .padding(24)
    .style(move |_| container::Style {
        background: Some(ui.base.into()),
        text_color: Some(ui.white),
        border: border::rounded(16).width(1).color(ui.btn),
        ..Default::default()
    });
    container(panel)
        .padding(14)
        .center(Fill)
        .style(|_| container::background(Color::BLACK.scale_alpha(0.48)))
        .into()
}
