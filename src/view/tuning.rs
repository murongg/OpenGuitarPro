use super::*;
use crate::tuning::{Action, Editor, Operation};
use iced::{
    Point, Rectangle, Renderer, Size, mouse,
    widget::{
        canvas::{Frame, Geometry, Path},
        column,
    },
};

const PRESETS: [(&str, &str); 12] = [
    ("Standard guitar", "standard"),
    ("Drop D", "drop-d"),
    ("Half step down", "eb"),
    ("Whole step down", "d"),
    ("DADGAD", "dadgad"),
    ("Open G", "open-g"),
    ("Open D", "open-d"),
    ("Open E", "open-e"),
    ("7-string guitar", "7-string"),
    ("4-string bass", "bass"),
    ("5-string bass", "bass5"),
    ("Ukulele", "ukulele"),
];

pub(super) fn pitch(midi: u8) -> String {
    spelled_pitch(midi, false)
}
fn spelled_pitch(midi: u8, flats: bool) -> String {
    format!(
        "{}{}",
        crate::scales::names(flats)[(midi % 12) as usize],
        i16::from(midi / 12) - 1
    )
}

struct Neck<'a>(&'a Editor);
impl Neck<'_> {
    fn frets(&self) -> u8 {
        self.0
            .capo
            .saturating_add(self.0.partial.fret)
            .max(12)
            .min(self.0.neck)
    }
    fn step(&self, width: f32) -> f32 {
        width / (f32::from(self.frets()) + 0.5)
    }
}
impl canvas::Program<Msg> for Neck<'_> {
    type State = ();
    fn update(
        &self,
        _: &mut (),
        event: &canvas::Event,
        b: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<iced::widget::Action<Msg>> {
        if matches!(
            event,
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
        ) {
            let x = cursor.position_in(b)?.x;
            let fret = if x <= 9. {
                0
            } else {
                (((x - 5.) / self.step(b.width)).ceil() as u8).min(self.frets())
            };
            return Some(
                iced::widget::Action::publish(Msg::Tune(Action::Capo(fret))).and_capture(),
            );
        }
        None
    }
    fn mouse_interaction(&self, _: &(), b: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        if cursor.is_over(b) {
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
        b: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let ui = colors(theme);
        let e = self.0;
        let mut f = Frame::new(renderer, b.size());
        let step = self.step(b.width);
        f.fill_rectangle(Point::ORIGIN, b.size(), ui.desk);
        for i in 0..=self.frets() {
            let x = 5. + step * i as f32;
            f.fill_rectangle(
                Point::new(x - 1., 0.),
                Size::new(if i == 0 { 4. } else { 1.5 }, b.height),
                if i == 0 { color!(0xe3daca) } else { ui.muted },
            );
            if [3, 5, 7, 9, 12, 15, 17, 19, 21, 24].contains(&i) {
                for y in if i % 12 == 0 {
                    &[0.3, 0.7][..]
                } else {
                    &[0.5][..]
                } {
                    f.fill(
                        &Path::circle(Point::new(x - step / 2., b.height * y), 3.6),
                        color!(0x918b8d),
                    );
                }
            }
        }
        for i in 0..e.strings.len() {
            let y = (i as f32 + 0.5) * b.height / e.strings.len() as f32;
            let width = 0.9 + 1.65 * i as f32 / e.strings.len() as f32;
            f.fill_rectangle(
                Point::new(0., y - width / 2.),
                Size::new(b.width, width),
                color!(0xd2c6af),
            );
            let partial = e.partial.open(i);
            if partial > 0 {
                let x = 5. + step * (f32::from(e.capo.saturating_add(partial)) - 0.45);
                f.fill(&Path::circle(Point::new(x, y), 6.), ui.active);
                f.fill(&Path::circle(Point::new(x, y), 3.), ui.white);
            }
        }
        if e.capo > 0 {
            let x = 5. + step * (f32::from(e.capo) - 0.32);
            f.fill_rectangle(
                Point::ORIGIN,
                Size::new(x, b.height),
                Color::from_rgba(0., 0., 0., 0.36),
            );
            f.fill_rectangle(Point::new(x - 4., 0.), Size::new(8., b.height), ui.active);
            f.fill_rectangle(Point::new(x - 2., 0.), Size::new(1., b.height), ui.accent);
        }
        vec![f.into_geometry()]
    }
}

pub(super) fn dialog(ui: Ui, e: &Editor) -> El<'_> {
    use Action::*;
    if let Some(op) = e.library.prompt {
        return prompt(ui, e, op);
    }
    let pitch = |midi| spelled_pitch(midi, e.flats);
    let builtins = PRESETS
        .iter()
        .map(|&(label, id)| Choice {
            value: Preset(id),
            label: ui.tr(label).to_string(),
        })
        .collect::<Vec<_>>();
    let mut current = PRESETS
        .iter()
        .position(|(_, id)| cecilia_convert::tuning_preset(id).as_ref() == Some(&e.strings))
        .map(|i| builtins[i].clone());
    let mut options = Vec::new();
    for (i, p) in e.library.saved.iter().enumerate() {
        let choice = Choice {
            value: Recall(i),
            label: format!("★  {}", clip(&p.name, 28)),
        };
        if Some(i) == e.library.selected {
            let mut selected = choice.clone();
            if p.strings != e.strings {
                selected.label.insert_str(0, "• ");
            }
            current = Some(selected);
        }
        options.push(choice);
    }
    options.extend(builtins);
    let library = menu::wide(
        pick_list(options, current, |choice| Msg::Tune(choice.value))
            .placeholder(ui.tr("Custom tuning"))
            .text_size(14)
            .width(196),
    );
    let mut actions = vec![ui.choice("Save tuning…")];
    if e.library.selected.is_some() {
        actions.extend([ui.choice("Edit tuning…"), ui.choice("Delete tuning…")]);
    }
    let more = menu::wide(
        menu::dropdown(ui, true, "•••", actions, |action| {
            Msg::Tune(Manage(match action {
                "Edit tuning…" => Operation::Update,
                "Delete tuning…" => Operation::Delete,
                _ => Operation::Save,
            }))
        })
        .handle(pick_list::Handle::None)
        .width(40)
        .padding([5, 7]),
    );
    let mut strings = column![];
    let mut tones = column![];
    for (i, &p) in e.strings.iter().enumerate() {
        strings = strings.push(
            row![
                key(
                    (i + 1).to_string(),
                    (i < 16).then_some(Msg::Tune(Clamp(i))),
                    20.,
                    if i < 16 && e.partial.strings & (1 << i) != 0 {
                        ui.active
                    } else {
                        ui.dark
                    },
                    ui.tr("Click strings for partial capo")
                ),
                key(
                    "▶",
                    Some(Msg::Tune(Preview(Some(i)))),
                    26.,
                    ui.btn,
                    ui.tr("Play string")
                ),
                key(
                    "−",
                    p.checked_sub(1).map(|v| Msg::Tune(Pitch(i, v))),
                    23.,
                    ui.btn,
                    ui.tr("Lower one semitone")
                ),
                text(pitch(p)).width(42).center().size(14).font(BOLD),
                key(
                    "+",
                    (p < 127u8.saturating_sub(e.neck)).then(|| Msg::Tune(Pitch(i, p + 1))),
                    23.,
                    ui.btn,
                    ui.tr("Raise one semitone")
                ),
            ]
            .height(30)
            .spacing(3)
            .align_y(Center),
        );
        tones = tones.push(
            container(
                text(pitch(
                    p.saturating_add(e.capo).saturating_add(e.partial.open(i)),
                ))
                .size(13)
                .color(if e.capo == 0 && e.partial.open(i) == 0 {
                    ui.dim
                } else {
                    ui.accent
                }),
            )
            .center_y(30),
        );
    }
    let mut content = column![
        row![
            text(ui.tr("Tuning")).size(19).font(BOLD),
            space().width(Fill),
            key(
                ui.tr("Reset"),
                Some(Msg::Tune(Reset)),
                100.,
                ui.btn,
                ui.tr("Restore initial tuning")
            ),
            space().width(8),
            more
        ]
        .align_y(Center),
        row![
            label(ui.tr("String count")),
            pick_list(
                (3usize..=10).collect::<Vec<_>>(),
                Some(e.strings.len()),
                |n| Msg::Tune(Count(n))
            )
            .width(62)
            .text_size(14),
            library,
            space().width(Fill),
            key(
                ui.tr("▶  Play all"),
                Some(Msg::Tune(Preview(None))),
                105.,
                ui.btn,
                ui.tr("Play from the lowest string")
            )
        ]
        .align_y(Center)
        .spacing(10),
        row![
            label(ui.tr("Open pitch")),
            key(
                "−",
                e.can_shift(false).then_some(Msg::Tune(Shift(false))),
                27.,
                ui.btn,
                ui.tr("Lower all strings one semitone")
            ),
            key(
                "+",
                e.can_shift(true).then_some(Msg::Tune(Shift(true))),
                27.,
                ui.btn,
                ui.tr("Raise all strings one semitone")
            ),
            space().width(Fill),
            text(ui.tr("Click strings for partial capo"))
                .size(11)
                .color(ui.dim),
            space().width(Fill),
            key(
                "♭",
                Some(Msg::Tune(Flats(true))),
                27.,
                if e.flats { ui.active } else { ui.btn },
                ui.tr("Accidentals")
            ),
            key(
                "♯",
                Some(Msg::Tune(Flats(false))),
                27.,
                if !e.flats { ui.active } else { ui.btn },
                ui.tr("Accidentals")
            ),
            label(ui.tr("Sounding pitch"))
        ]
        .spacing(6)
        .align_y(Center),
        row![
            strings,
            canvas(Neck(e))
                .width(Fill)
                .height(30. * e.strings.len() as f32),
            tones.width(43)
        ]
        .spacing(14),
        row![
            label(ui.tr("Capo")),
            pick_list((0..=e.neck).collect::<Vec<u8>>(), Some(e.capo), |c| {
                Msg::Tune(Capo(c))
            })
            .width(62)
            .text_size(14),
            space().width(6),
            label(ui.tr("Partial capo")),
            pick_list(
                (0..=e.neck)
                    .filter(|&f| f == 0 || f > e.capo)
                    .collect::<Vec<_>>(),
                Some(if e.partial.fret == 0 {
                    0
                } else {
                    e.capo.saturating_add(e.partial.fret)
                }),
                |c| Msg::Tune(Partial(c))
            )
            .width(62)
            .text_size(14),
            space().width(Fill),
            text(ui.lang.format(
                "Frets 0–{}",
                &[format_args!("{}", e.neck.saturating_sub(e.capo))]
            ))
            .size(13)
            .color(ui.dim)
        ]
        .spacing(8)
        .align_y(Center),
    ]
    .spacing(12);
    if !e.warning.is_empty() {
        content = content.push(
            text(ui.lang.message(&e.warning))
                .size(13)
                .color(color!(0xffb193)),
        );
    }
    content = content.push(
        row![
            key(
                ui.tr("Cancel"),
                Some(Msg::Cancel),
                100.,
                ui.btn,
                ui.tr("Cancel  Esc")
            ),
            space().width(Fill),
            key(
                ui.tr("Adapt fingering"),
                Some(Msg::Tune(Adjust)),
                158.,
                ui.btn,
                ui.tr("Keep pitches and adapt fingering")
            ),
            key(
                ui.tr("Keep fingering"),
                Some(Msg::Tune(Keep)),
                158.,
                ui.active,
                ui.tr("Keep TAB, change pitches  Return")
            )
        ]
        .spacing(10),
    );
    surface(ui, content, 560.)
}

fn prompt(ui: Ui, e: &Editor, op: Operation) -> El<'_> {
    let delete = op == Operation::Delete;
    let title = match op {
        Operation::Save => "Save tuning…",
        Operation::Update => "Edit tuning…",
        Operation::Delete => "Delete tuning…",
    };
    let mut body =
        column![text(ui.tr(title).trim_end_matches('…')).size(18).font(BOLD)].spacing(14);
    if delete {
        body = body.push(
            text(ui.lang.format(
                "Delete “{}” from your tuning library?",
                &[format_args!("{}", e.library.name)],
            ))
            .size(14),
        );
    } else {
        let tones = e
            .strings
            .iter()
            .rev()
            .map(|&p| spelled_pitch(p, e.flats))
            .collect::<Vec<_>>()
            .join("  ");
        body = body
            .push(text(tones).size(14).color(ui.accent).font(BOLD))
            .push(
                text_input(ui.tr("Tuning name"), &e.library.name)
                    .id("tuning-name")
                    .on_input(|s| Msg::Tune(Action::Name(s)))
                    .on_submit(Msg::Tune(Action::Confirm))
                    .size(14)
                    .padding(8),
            )
            .push(label(ui.tr(
                "Only open strings are saved. The capo stays on the track.",
            )));
    }
    if !e.warning.is_empty() {
        body = body.push(text(ui.tr(&e.warning)).color(color!(0xffb193)).size(13));
    }
    let confirm = if delete { "Delete" } else { "Save" };
    body = body.push(
        row![
            space().width(Fill),
            key(
                ui.tr("Cancel"),
                Some(Msg::Cancel),
                99.,
                ui.btn,
                ui.tr("Cancel  Esc")
            ),
            key(
                ui.tr(confirm),
                Some(Msg::Tune(Action::Confirm)),
                108.,
                if delete { color!(0xac3635) } else { ui.active },
                ui.tr(confirm)
            )
        ]
        .spacing(10),
    );
    surface(ui, body, 440.)
}

fn surface(ui: Ui, content: Column<'_, Msg>, width: f32) -> El<'_> {
    let panel = container(scrollable(content))
        .width(width)
        .padding(18)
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
