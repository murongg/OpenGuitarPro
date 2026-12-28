use super::*;
use crate::{
    appearance::THEMES,
    preferences::{Page, Preferences},
    preview::Mode,
};
use iced::{Point, Rectangle, Renderer, Size, mouse, widget::column};

fn themes(p: Preferences) -> El<'static> {
    let ui = Ui::new(p);
    let mut choices = column![].spacing(16);
    for group in THEMES.chunks(3) {
        let mut line = row![].spacing(14);
        for scheme in group {
            let selected = ui.id == scheme.id;
            let preview = container(canvas(Sample(scheme)).width(Fill).height(98))
                .padding(5)
                .style(move |_| container::Style {
                    border: border::rounded(11).width(2).color(if selected {
                        ui.accent
                    } else {
                        Color::TRANSPARENT
                    }),
                    ..Default::default()
                });
            let caption = row![
                text(ui.tr(scheme.name)).size(14).color(if selected {
                    ui.accent
                } else {
                    ui.white
                }),
                space().width(Fill),
                text(if selected { "✓" } else { "" })
                    .size(16)
                    .font(BOLD)
                    .color(ui.accent)
            ]
            .align_y(Center);
            line = line.push(
                button(column![preview, container(caption).padding([4, 9])])
                    .on_press(Msg::Preferences(Preferences { theme: scheme, ..p }))
                    .padding(0)
                    .width(Fill)
                    .style(move |_, status| button::Style {
                        background: match status {
                            button::Status::Hovered => Some(ui.btn.into()),
                            button::Status::Pressed => Some(ui.dark.into()),
                            _ => None,
                        },
                        border: border::rounded(11),
                        ..Default::default()
                    }),
            );
        }
        choices = choices.push(line);
    }
    choices.into()
}

fn line(title: &'static str, control: impl Into<El<'static>>) -> El<'static> {
    row![text(title).size(14), space().width(Fill), control.into()]
        .padding([0, 16])
        .align_y(Center)
        .height(57)
        .into()
}

fn options<T: Copy + PartialEq>(
    p: Preferences,
    selected: T,
    values: impl IntoIterator<Item = T>,
    label: impl Fn(T) -> String,
    change: impl Fn(&mut Preferences, T),
) -> El<'static> {
    let ui = p.theme;
    let mut buttons = row![].padding(3).spacing(2);
    for value in values {
        let mut next = p;
        change(&mut next, value);
        buttons = buttons.push(
            button(text(label(value)).size(13).center().width(Fill))
                .width(58)
                .padding([5, 0])
                .style(paint(
                    if value == selected {
                        ui.active
                    } else {
                        ui.dark
                    },
                    5.,
                ))
                .on_press(Msg::Preferences(next)),
        );
    }
    container(buttons)
        .style(move |_| container::background(ui.dark).border(border::rounded(8)))
        .into()
}

fn toggle(
    p: Preferences,
    title: &'static str,
    value: bool,
    change: fn(&mut Preferences, bool),
) -> El<'static> {
    line(
        title,
        toggler(value)
            .size(20)
            .style(move |theme, status| {
                let ui = p.theme;
                let hover = matches!(status, toggler::Status::Hovered { .. });
                toggler::Style {
                    foreground: if value {
                        ui.dark
                    } else if hover {
                        ui.white
                    } else {
                        ui.dim
                    }
                    .into(),
                    background: if value {
                        ui.accent
                    } else if hover {
                        ui.tab
                    } else {
                        ui.dark
                    }
                    .into(),
                    ..toggler::default(theme, status)
                }
            })
            .on_toggle(move |v| {
                let mut next = p;
                change(&mut next, v);
                Msg::Preferences(next)
            }),
    )
}

fn group(ui: Scheme, rows: impl IntoIterator<Item = El<'static>>) -> El<'static> {
    let mut list = column![];
    for (i, item) in rows.into_iter().enumerate() {
        if i > 0 {
            list = list.push(divider(ui));
        }
        list = list.push(item);
    }
    container(list)
        .style(move |_| container::background(ui.desk).border(border::rounded(11)))
        .into()
}

fn divider(ui: Scheme) -> El<'static> {
    container(
        container(space())
            .width(Fill)
            .height(1)
            .style(move |_| container::background(ui.white.scale_alpha(0.09))),
    )
    .padding([0, 16])
    .into()
}

fn general(p: Preferences) -> El<'static> {
    let ui = Ui::new(p);
    group(
        p.theme,
        [
            toggle(p, ui.tr("Show Home at startup"), p.home, |p, v| p.home = v),
            line(
                ui.tr("Draft interval"),
                options(
                    p,
                    p.autosave_seconds,
                    Preferences::INTERVALS,
                    |v| ui.lang.format("{v} s", &[format_args!("{}", v)]),
                    |p, v| p.autosave_seconds = v,
                ),
            ),
            line(
                ui.tr("Fret input delay"),
                options(
                    p,
                    p.fret_ms,
                    Preferences::FRET_TIMES,
                    |v| format!("{v} ms"),
                    |p, v| p.fret_ms = v,
                ),
            ),
            toggle(p, ui.tr("Smooth zoom"), p.smooth_zoom, |p, v| {
                p.smooth_zoom = v;
            }),
            toggle(
                p,
                ui.tr("Use + to lengthen notes and − to shorten"),
                p.reverse_duration,
                |p, v| {
                    p.reverse_duration = v;
                },
            ),
        ],
    )
}

fn score(p: Preferences) -> El<'static> {
    let ui = Ui::new(p);
    use ScoreView::*;
    let view = pick_list(
        [Page, PageRow, Grid, PageScroll, Vertical, Horizontal].map(|v| ui.choice(v)),
        Some(ui.choice(p.view)),
        move |v| Msg::Preferences(Preferences { view: v.value, ..p }),
    )
    .width(150)
    .text_size(14);
    let zoom = pick_list(Preferences::ZOOMS, Some(p.zoom), move |zoom| {
        Msg::Preferences(Preferences { zoom, ..p })
    })
    .width(150)
    .text_size(14);
    let mut panels = row![].spacing(16);
    for (i, title) in [ui.tr("Tool panel"), ui.tr("Overview"), ui.tr("Inspector")]
        .into_iter()
        .enumerate()
    {
        panels = panels.push(
            checkbox(p.panels[i])
                .label(title)
                .size(16)
                .text_size(13)
                .on_toggle(move |value| {
                    let mut next = p;
                    next.panels[i] = value;
                    Msg::Preferences(next)
                }),
        );
    }
    group(
        p.theme,
        [
            line(ui.tr("Default view"), view),
            line(ui.tr("Zoom (%)"), zoom),
            line(ui.tr("Panels"), panels),
            toggle(
                p,
                ui.tr("Highlight incomplete bars"),
                p.bar_errors,
                |p, v| {
                    p.bar_errors = v;
                },
            ),
            container(
                text(ui.tr("Bar warnings are hidden while editing the bar."))
                    .size(13)
                    .color(p.theme.dim),
            )
            .padding(16)
            .into(),
        ],
    )
}

fn sound(p: Preferences) -> El<'static> {
    let ui = Ui::new(p);
    group(
        p.theme,
        [
            line(
                ui.tr("Note preview"),
                options(
                    p,
                    p.monitor,
                    [Mode::Off, Mode::Note, Mode::Chord],
                    |m| {
                        match m {
                            Mode::Off => ui.tr("Disabled"),
                            Mode::Note => ui.tr("Note only"),
                            Mode::Chord => ui.tr("Chord"),
                        }
                        .into()
                    },
                    |p, v| p.monitor = v,
                ),
            ),
            toggle(
                p,
                ui.tr("Metronome during playback"),
                p.metronome,
                |p, v| {
                    p.metronome = v;
                },
            ),
            toggle(
                p,
                ui.tr("Visual metronome and count-in"),
                p.visual,
                |p, v| {
                    p.visual = v;
                },
            ),
            line(
                ui.tr("Click level"),
                options(
                    p,
                    p.volume,
                    [0, 25, 50, 70, 85, 100],
                    |v| format!("{v}%"),
                    |p, v| p.volume = v,
                ),
            ),
            line(
                ui.tr("Playback count-in"),
                options(
                    p,
                    p.count,
                    0..=4,
                    |v| {
                        if v == 0 {
                            ui.tr("Disabled").into()
                        } else if v == 1 {
                            ui.tr("1 bar").into()
                        } else {
                            ui.lang.format("{v} bars", &[format_args!("{}", v)])
                        }
                    },
                    |p, v| p.count = v,
                ),
            ),
        ],
    )
}

fn sidebar(p: Preferences, page: Page) -> El<'static> {
    let ui = Ui::new(p);
    let title = container(text(ui.tr("Settings")).size(18).font(BOLD))
        .padding([0, 12])
        .height(59);
    let mut nav = column![title].spacing(4);
    for (tab, name) in [
        (Page::Appearance, ui.tr("Appearance")),
        (Page::General, ui.tr("General")),
        (Page::Score, ui.tr("Score")),
        (Page::Sound, ui.tr("Sound")),
    ] {
        let active = page == tab;
        let icon = canvas(Icon(tab, if active { ui.accent } else { ui.dim }))
            .width(20)
            .height(20);
        nav = nav.push(
            button(row![icon, text(name).size(13)].spacing(9).align_y(Center))
                .padding([10, 13])
                .width(Fill)
                .height(40)
                .style(move |_, state| button::Style {
                    text_color: ui.white,
                    background: match state {
                        button::Status::Pressed => Some(ui.btn.into()),
                        _ if active => Some(ui.accent.scale_alpha(0.18).into()),
                        button::Status::Hovered => Some(ui.white.scale_alpha(0.07).into()),
                        _ => None,
                    },
                    border: border::rounded(8),
                    ..Default::default()
                })
                .on_press(Msg::SettingsPage(tab)),
        );
    }
    let languages = pick_list(
        crate::locale::Language::all().collect::<Vec<_>>(),
        Some(p.language),
        move |language| Msg::Preferences(Preferences { language, ..p }),
    )
    .padding([7, 10])
    .text_size(14)
    .width(Fill);
    nav = nav
        .push(space().height(Fill))
        .push(container(text(ui.tr("Language")).size(12).color(ui.dim)).padding([2, 9]))
        .push(languages);
    container(nav)
        .width(164)
        .height(Fill)
        .padding([26, 12])
        .style(move |_| container::background(ui.dark).border(border::rounded(border::left(15))))
        .into()
}

pub(super) fn panel(p: Preferences, page: Page, error: Option<&str>) -> El<'_> {
    let ui = Ui::new(p);
    let (title, hint, content) = match page {
        Page::Appearance => (
            ui.tr("Theme"),
            ui.tr("Themes apply instantly and do not affect printing."),
            themes(p),
        ),
        Page::General => (
            ui.tr("General settings"),
            ui.tr("Changes are saved on this computer."),
            general(p),
        ),
        Page::Score => (
            ui.tr("Score display"),
            ui.tr("Defaults apply to new and newly opened scores."),
            score(p),
        ),
        Page::Sound => (
            ui.tr("Preview and playback"),
            ui.tr("Defaults apply to new and newly opened scores."),
            sound(p),
        ),
    };
    let header = column![
        text(title).size(21).font(BOLD),
        text(hint).size(13).color(ui.dim)
    ]
    .spacing(7)
    .height(76);
    let reset = button(text(ui.tr("Reset this page")).size(13))
        .on_press(Msg::Preferences(p.reset(page)))
        .padding([7, 0])
        .style(move |_, state| button::Style {
            text_color: if state == button::Status::Active {
                ui.dim
            } else {
                ui.accent
            },
            ..Default::default()
        });
    let done = button(text(ui.tr("Done")).size(14).center().width(Fill))
        .on_press(Msg::Create)
        .padding([7, 0])
        .width(88)
        .style(paint(ui.active, 7.));
    let mut footer = row![reset, space().width(Fill)].spacing(14).align_y(Center);
    if let Some(message) = error {
        footer = footer.push(
            text(ui.lang.message(message))
                .size(12)
                .color(color!(0xffaa91))
                .width(318),
        );
    }
    let body = column![
        header,
        content,
        space().height(Fill),
        container(space())
            .height(1)
            .width(Fill)
            .style(move |_| container::background(ui.white.scale_alpha(0.1))),
        space().height(16),
        footer.push(done)
    ]
    .height(Fill)
    .padding(26);
    let panel = container(row![sidebar(p, page), body])
        .width(752)
        .height(482)
        .padding(1)
        .style(move |_| container::Style {
            background: Some(ui.base.into()),
            text_color: Some(ui.white),
            border: border::rounded(16)
                .width(1)
                .color(ui.white.scale_alpha(0.20)),
            shadow: iced::Shadow {
                color: Color::BLACK.scale_alpha(0.42),
                offset: iced::Vector::new(0., 10.),
                blur_radius: 30.,
            },
            ..Default::default()
        });
    container(panel)
        .center(Fill)
        .style(|_| container::background(Color::BLACK.scale_alpha(0.48)))
        .into()
}

struct Icon(Page, Color);
impl canvas::Program<Msg> for Icon {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        b: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        use canvas::{LineCap, Path, Stroke};
        let mut f = canvas::Frame::new(renderer, b.size());
        let stroke = Stroke::default()
            .with_color(self.1)
            .with_width(1.6)
            .with_line_cap(LineCap::Round);
        match self.0 {
            Page::Appearance => {
                f.stroke(&Path::circle([10., 10.].into(), 8.), stroke);
                f.fill(
                    &Path::new(|p| {
                        p.move_to([10., 2.].into());
                        p.bezier_curve_to(
                            [-0.65, 2.].into(),
                            [-0.65, 18.].into(),
                            [10., 18.].into(),
                        );
                        p.close();
                    }),
                    self.1,
                );
            }
            Page::General => {
                for (y, x) in [(4., 7.), (10., 13.), (16., 8.)] {
                    f.stroke(&Path::line([2., y].into(), [18., y].into()), stroke);
                    f.fill(&Path::circle([x, y].into(), 2.4), self.1);
                }
            }
            Page::Score => {
                f.stroke(
                    &Path::new(|p| {
                        p.move_to([7., 15.].into());
                        p.line_to([7., 5.].into());
                        p.line_to([17., 3.].into());
                        p.line_to([17., 13.].into());
                    }),
                    stroke,
                );
                for (x, y) in [(4.8, 15.), (14.8, 13.)] {
                    f.fill(&Path::circle([x, y].into(), 2.9), self.1);
                }
            }
            Page::Sound => {
                for (i, h) in [2., 5., 8., 4., 2.].into_iter().enumerate() {
                    let x = 2. + 4. * i as f32;
                    f.stroke(
                        &Path::line([x, 10. - h].into(), [x, 10. + h].into()),
                        stroke.with_width(2.),
                    );
                }
            }
        }
        vec![f.into_geometry()]
    }
}

// A sample always renders its own palette, even as the surrounding theme changes.
struct Sample(Scheme);
impl canvas::Program<Msg> for Sample {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        b: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        use canvas::Path;
        let p = self.0;
        let mut f = canvas::Frame::new(renderer, b.size());
        let w = b.width;
        let center = w * 0.5;
        let rect = |x, y, w, h, r| {
            Path::rounded_rectangle(Point::new(x, y), Size::new(w, h), border::Radius::from(r))
        };
        f.fill(&rect(0., 0., w, b.height, 7.), p.dark);
        f.fill_rectangle([0., 15.].into(), Size::new(w, 59.), p.base);
        for i in 0..4 {
            f.fill(
                &rect(6. + i as f32 * 9., 5., 7., 6., 1.5),
                if i == 1 { p.active } else { p.btn },
            );
        }
        f.fill(&rect(center - 23., 3., 46., 10., 2.), p.black);
        f.fill(&rect(center - 19., 7., 24., 2., 1.), p.accent);
        f.fill(&rect(w - 24., 5., 18., 6., 1.), p.btn);
        let left = 29.;
        let right = w - 34.;
        f.fill_rectangle([left, 15.].into(), Size::new(right - left, 59.), p.desk);
        f.fill_rectangle(
            [left + 4., 18.].into(),
            Size::new(right - left - 8., 56.),
            PAPER,
        );
        f.fill(&rect(center - 15., 24., 25., 2.5, 1.), p.dark);
        for y in [36., 55.] {
            for j in 0..5 {
                f.fill_rectangle(
                    [left + 9., y + j as f32 * 2.].into(),
                    Size::new(right - left - 18., 1.),
                    color!(0xb0b2b6),
                );
            }
            for j in 0..6 {
                let x = left + 13. + j as f32 * (right - left - 28.) / 5.;
                let y = y + [6., 4., 2., 5., 7., 3.][j];
                f.fill(&Path::circle([x, y].into(), 1.65), p.black);
                f.fill_rectangle([x + 1., y - 6.].into(), Size::new(1., 6.), p.black);
            }
        }
        for i in 0..6 {
            let y = 20. + 9. * i as f32;
            for j in 0..3 {
                f.fill(
                    &rect(5. + j as f32 * 7., y, 4., 4., 1.),
                    if (i, j) == (1, 1) { p.accent } else { p.muted },
                );
            }
            f.fill(
                &rect(
                    right + 5.,
                    y,
                    if i % 2 == 0 { 16. } else { 24. },
                    if i % 2 == 0 { 2. } else { 5. },
                    1.,
                ),
                if i == 0 {
                    p.accent
                } else if i % 2 == 0 {
                    p.dim
                } else {
                    p.btn
                },
            );
        }
        for i in 0..3 {
            let y = 78. + 6. * i as f32;
            f.fill(
                &rect(5., y, 27., 4., 1.),
                if i == 0 { p.active } else { p.btn },
            );
            f.fill(&rect(34., y, w - 39., 4., 1.), p.desk);
            for (start, len) in [(0., 0.28), (0.33, 0.25), (0.61, 0.36)] {
                if i == 2 && start == 0. {
                    continue;
                }
                f.fill(
                    &rect(34. + (w - 39.) * start, y, (w - 39.) * len, 4., 1.),
                    if i == 0 {
                        p.accent
                    } else if i == 1 {
                        p.edge
                    } else {
                        p.tab
                    },
                );
            }
        }
        vec![f.into_geometry()]
    }
}
