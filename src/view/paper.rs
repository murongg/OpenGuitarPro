use super::*;
use crate::paper::{Action, Editor, FORMATS, Field, SPACES, Tab, millimetres};
use cecilia_core::PageSetup;
use iced::widget::column;

pub(super) fn panel<'a>(ui: Ui, ed: &'a Editor, doc: &crate::Document) -> El<'a> {
    let base = &doc.score.page;
    let control = |title: &'static str, msg: Option<Msg>, active: bool| {
        button(text(ui.tr(title)).size(13).width(Fill).center())
            .padding([7, 3])
            .width(Fill)
            .style(paint(if active { ui.active } else { ui.btn }, 6.))
            .on_press_maybe(msg)
    };
    let choice = |title, action, selected| control(title, Some(Msg::Paper(action)), selected);
    let page = ed.page(base);
    let tab = |key: &'static str, t: Tab| {
        let title = ui.tr(key);
        button(
            text(title)
                .size(if title.chars().count() >= 10 { 11 } else { 12 })
                .width(Fill)
                .center(),
        )
        .padding([8, 1])
        .width(Fill)
        .style(paint(if ed.tab == t { ui.active } else { ui.btn }, 6.))
        .on_press(Msg::Paper(Action::Tab(t)))
    };
    let tabs = row![
        tab("Page format", Tab::Paper),
        tab("Score size", Tab::Sizes),
        tab("Staves", Tab::Staves),
        tab("Brackets", Tab::Groups),
        tab("Names", Tab::Names),
        tab("Page text", Tab::Captions),
        tab("Text styles", Tab::Texts),
        tab("Fingering", Tab::Fingers)
    ]
    .spacing(3);
    let body: El<'_> = if ed.tab == Tab::Sizes {
        sizes(ui, ed)
    } else if ed.tab == Tab::Staves {
        staves(ui, ed.systems)
    } else if ed.tab == Tab::Groups {
        groups(ui, ed)
    } else if ed.tab == Tab::Names {
        names(ui, ed.systems.names)
    } else if ed.tab == Tab::Captions {
        captions(ui, ed, doc)
    } else if ed.tab == Tab::Texts {
        use cecilia_core::{BarNumbers, TextStyle};
        let style = ed.texts;
        let heading = |key: &'static str| text(ui.tr(key)).font(BOLD).size(14);
        let numbers = |title, bars| {
            choice(
                title,
                Action::Texts(TextStyle { bars, ..style }),
                style.bars == bars,
            )
        };
        let lyrics = |title, lyrics_above, hide_lyrics| {
            choice(
                title,
                Action::Texts(TextStyle {
                    lyrics_above,
                    hide_lyrics,
                    ..style
                }),
                style.hide_lyrics == hide_lyrics
                    && (hide_lyrics || style.lyrics_above == lyrics_above),
            )
        };
        use cecilia_core::captions::Slot::*;
        let fonts = [
            (BarIndex, "Bar numbers"),
            (Lyric, "Lyrics"),
            (Tempo, "Tempo markings"),
            (Section, "Section"),
            (HorizontalTrackName, "Horizontal track names"),
            (VerticalTrackName, "Vertical track names"),
        ]
        .map(|(value, key)| Choice {
            value,
            label: ui.tr(key).into(),
        });
        let selected = fonts.iter().find(|e| e.value == ed.font_slot).cloned();
        let face = &ed.captions[ed.font_slot];
        let mark = crate::tempo::initial_mark(doc, style.tempo_decimals);
        let sample = match ed.font_slot {
            BarIndex => "1     2     3     4",
            Tempo => &mark,
            Section => "A   Intro",
            Lyric => "La   la   la",
            _ => &doc.score.tracks[doc.track].name,
        };
        let preview = super::song::caption_text(
            face,
            sample.into(),
            (f32::from(face.size) * 0.18).clamp(10., 32.),
        )
        .width(Fill)
        .color(Color::BLACK);
        column![
            heading("Bar numbers"),
            row![
                numbers("All bars", BarNumbers::All),
                numbers("Start of each system", BarNumbers::System),
                numbers("Hide", BarNumbers::Hidden)
            ]
            .spacing(4),
            rule::horizontal(1),
            heading("Lyrics position"),
            row![
                lyrics("Above the staff", true, false),
                lyrics("Below the staff", false, false),
                lyrics("Hide", false, true)
            ]
            .spacing(4),
            rule::horizontal(1),
            row![
                heading("Tempo markings").width(Fill),
                text(ui.tr("Show decimal places")).size(13),
                text(mark).size(15).color(ui.dim),
                toggler(style.tempo_decimals)
                    .size(18)
                    .on_toggle(move |tempo_decimals| Msg::Paper(Action::Texts(TextStyle {
                        tempo_decimals,
                        ..style
                    })))
            ]
            .align_y(Center)
            .spacing(12),
            rule::horizontal(1),
            row![
                heading("Score font"),
                pick_list(fonts, selected, |c| Msg::Paper(Action::FontSlot(c.value)))
                    .width(242)
                    .padding(7)
                    .text_size(14),
                space().width(Fill),
                control("Defaults", Some(Msg::Paper(Action::Reset)), false).width(134)
            ]
            .spacing(12)
            .align_y(Center),
            font_controls(ui, face),
            container(slim(preview))
                .width(Fill)
                .padding(7)
                .center_y(60)
                .style(|_| container::background(PAPER).border(border::rounded(6)))
        ]
        .spacing(9)
        .into()
    } else if ed.tab == Tab::Fingers {
        super::fingering::settings(ui, ed.fingers)
    } else {
        let field = |field: Field| {
            text_input("", &ed.fields[field as usize])
                .width(64)
                .size(14)
                .padding(7)
                .align_x(Center)
                .on_input(move |s| Msg::Paper(Action::Input(field, s)))
                .on_submit(Msg::Create)
        };
        let caption = |key: &'static str| text(ui.tr(key)).size(13).color(ui.dim);
        let mut formats = FORMATS
            .iter()
            .map(|&(name, size)| Choice {
                value: Some(size),
                label: name.to_string(),
            })
            .collect::<Vec<_>>();
        formats.push(Choice {
            value: None,
            label: ui.tr("Custom").to_owned(),
        });
        let selected = formats.iter().find(|f| f.value == ed.preset).cloned();
        let preset = pick_list(formats, selected, |v| Msg::Paper(Action::Preset(v.value)))
            .width(166)
            .text_size(14)
            .padding(7);
        let preview = canvas(Preview {
            page: page.clone().ok(),
            ink: ui.active,
        })
        .width(142)
        .height(116);
        let vertical = |label, side| {
            row![
                caption(label).width(105).align_x(iced::Right),
                field(side),
                space().width(105)
            ]
            .spacing(10)
            .align_y(Center)
        };
        let middle = column![
            vertical("Top", Field::Top),
            row![
                caption("Left").width(90).align_x(iced::Right),
                field(Field::Left),
                preview,
                field(Field::Right),
                caption("Right").width(90)
            ]
            .spacing(10)
            .align_y(Center),
            vertical("Bottom", Field::Bottom)
        ]
        .spacing(5)
        .align_x(Center);
        let settings = column![
            row![
                caption("Paper").width(96),
                preset,
                space().width(Fill),
                field(Field::Width),
                text("×"),
                field(Field::Height),
                text("mm").size(13).color(ui.dim)
            ]
            .spacing(8)
            .align_y(Center),
            row![
                caption("Orientation").width(96),
                choice("Portrait", Action::Landscape(false), !ed.landscape),
                choice("Landscape", Action::Landscape(true), ed.landscape)
            ]
            .spacing(7)
            .align_y(Center),
            rule::horizontal(1),
            row![
                caption("Margins"),
                text("mm").color(ui.dim).size(12),
                space().width(Fill),
                control("Defaults", Some(Msg::Paper(Action::Reset)), false).width(134)
            ]
            .spacing(7)
            .align_y(Center),
            container(middle).center_x(Fill)
        ]
        .spacing(11);
        settings.into()
    };
    let mut content = column![body].spacing(7);
    if let Err(error) = page {
        content = content.push(text(ui.tr(error)).size(13).color(ui.voice));
    }
    let actions = row![
        space().width(Fill),
        control(
            "Apply",
            page.is_ok().then_some(Msg::Paper(Action::Apply)),
            false
        )
        .width(110),
        control("Cancel", Some(Msg::Cancel), false).width(104),
        control("OK", page.is_ok().then_some(Msg::Create), true).width(104)
    ]
    .spacing(9);
    let card = container(
        column![
            text(ui.tr("Stylesheet")).font(BOLD).size(20),
            tabs,
            container(content).height(375),
            actions
        ]
        .spacing(14),
    )
    .width(Fill)
    .max_width(576)
    .padding(22)
    .style(move |_| container::Style {
        background: Some(ui.base.into()),
        text_color: Some(ui.white),
        border: border::rounded(16).width(1).color(ui.btn),
        ..Default::default()
    });
    container(card)
        .padding(12)
        .center(Fill)
        .style(|_| container::background(Color::BLACK.scale_alpha(0.48)))
        .into()
}

struct Preview {
    page: Option<PageSetup>,
    ink: Color,
}
impl canvas::Program<Msg> for Preview {
    type State = ();
    fn draw(
        &self,
        _: &(),
        r: &iced::Renderer,
        _: &Theme,
        b: iced::Rectangle,
        _: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let Some(p) = &self.page else {
            return vec![];
        };
        let mut f = canvas::Frame::new(r, b.size());
        let [w, h, l, r, t, d] = crate::paper::dimensions(p).map(|v| v as f32);
        let k = ((b.width - 4.) / w).min((b.height - 4.) / h);
        f.translate(iced::Vector::new(
            (b.width - w * k) / 2.,
            (b.height - h * k) / 2.,
        ));
        f.fill_rectangle(
            iced::Point::ORIGIN,
            iced::Size::new(w * k, h * k),
            Color::WHITE,
        );
        f.stroke_rectangle(
            iced::Point::new(l * k, t * k),
            iced::Size::new((w - l - r) * k, (h - t - d) * k),
            canvas::Stroke::default()
                .with_width(1.3)
                .with_color(self.ink),
        );
        vec![f.into_geometry()]
    }
}

fn sizes(ui: Ui, ed: &Editor) -> El<'_> {
    let label = |key: &'static str| text(ui.tr(key)).size(14).width(Fill);
    let presets = pick_list(SPACES.map(millimetres).to_vec(), None::<String>, |v| {
        Msg::Paper(Action::Space(v))
    })
    .placeholder(ui.tr("Presets"))
    .width(130)
    .padding(7)
    .text_size(13);
    let input = text_input("", &ed.space)
        .width(80)
        .align_x(Center)
        .padding(7)
        .size(14)
        .on_input(|s| Msg::Paper(Action::Space(s)))
        .on_submit(Msg::Create);
    let link = toggler(ed.link)
        .size(19)
        .on_toggle(|on| Msg::Paper(Action::Link(on)));
    let step = |name: &'static str, n: Option<u8>| {
        button(text(name).size(16).center().width(Fill))
            .padding(4)
            .width(30)
            .style(paint(ui.btn, 5.))
            .on_press_maybe(
                n.filter(|n| *n <= 10)
                    .map(|n| Msg::Paper(Action::Rhythm(n))),
            )
    };
    let mut body = column![
        row![
            label("Staff line spacing"),
            presets,
            input,
            text("mm").size(13).color(ui.dim)
        ]
        .spacing(9)
        .align_y(Center),
        row![label("Scale fonts and chord diagrams"), link]
            .spacing(7)
            .align_y(Center),
        row![
            label("Rhythmic spacing"),
            slider(0..=10, ed.rhythm, |n| Msg::Paper(Action::Rhythm(n))).width(126),
            step("−", ed.rhythm.checked_sub(1)),
            text(format!("{:.1}", f32::from(ed.rhythm) / 10.))
                .size(14)
                .width(32)
                .center(),
            step("+", ed.rhythm.checked_add(1))
        ]
        .spacing(8)
        .align_y(Center),
        rule::horizontal(1),
        row![
            text(ui.tr("Current measure")).size(13).color(ui.dim),
            space().width(Fill),
            button(text(ui.tr("Defaults")).size(13).center().width(Fill))
                .padding(6)
                .width(134)
                .on_press(Msg::Paper(Action::Reset))
                .style(paint(ui.btn, 6.))
        ]
        .align_y(Center),
    ]
    .spacing(12);
    if let Some(page) = &ed.preview {
        let preview = canvas(ScorePreview(page))
            .width(page.width.min(500.) as f32)
            .height(page.height as f32);
        body = body.push(
            container(slim(container(preview).center_x(Fill)))
                .height(182)
                .padding(5)
                .style(|_| container::Style {
                    background: Some(Color::WHITE.into()),
                    border: border::rounded(7),
                    ..Default::default()
                }),
        );
    }
    body.into()
}

fn staves(ui: Ui, style: cecilia_core::SystemStyle) -> El<'static> {
    use cecilia_core::SystemStyle;
    let metric = |title: &'static str,
                  value: u16,
                  range: std::ops::RangeInclusive<u16>,
                  digits: usize,
                  set: fn(&mut SystemStyle, u16)| {
        let update = move |v| {
            let mut next = style;
            set(&mut next, v);
            Msg::Paper(Action::Staves(next))
        };
        let step = |name: &'static str, n: u16| {
            button(text(name).size(16).center().width(Fill))
                .padding(4)
                .width(30)
                .style(paint(ui.btn, 5.))
                .on_press_maybe((range.contains(&n) && n != value).then(|| update(n)))
        };
        let num = f64::from(value) / 10f64.powi(digits as i32);
        row![
            text(ui.tr(title)).size(14).width(Fill),
            slider(range.clone(), value, update).width(130),
            step("−", value.saturating_sub(1)),
            text(format!("{num:.digits$}")).size(14).width(44).center(),
            step("+", value + 1)
        ]
        .align_y(Center)
        .spacing(8)
    };
    let switch = |title: &'static str, flag: fn(&mut SystemStyle) -> &mut bool| {
        let mut next = style;
        let on = *flag(&mut next);
        *flag(&mut next) = !on;
        row![
            text(ui.tr(title)).size(14).width(Fill),
            toggler(on)
                .size(18)
                .on_toggle(move |_| Msg::Paper(Action::Staves(next)))
        ]
        .align_y(Center)
    };
    column![
        metric(
            "Line thickness (spaces)",
            style.thickness.into(),
            1..=100,
            2,
            |s, n| s.thickness = n as u8
        ),
        metric("System spacing (spaces)", style.gap, 0..=500, 1, |s, n| s
            .gap =
            n),
        metric(
            "First system indent (mm)",
            style.indent_mm.into(),
            0..=100,
            0,
            |s, n| s.indent_mm = n as u8
        ),
        rule::horizontal(1),
        switch("Show staff lines in slash notation", |s| &mut s.slash_lines),
        switch("Show barlines in slash notation", |s| &mut s.slash_barlines),
        switch("Extend barlines across the system", |s| &mut s
            .extend_barlines),
        rule::horizontal(1),
        switch("Show clefs at each system start", |s| &mut s.repeat_clef),
        switch("Show time signatures at each system start", |s| &mut s
            .system_time),
        switch("Show time signatures at each section start", |s| &mut s
            .section_time),
        row![
            space().width(Fill),
            button(text(ui.tr("Defaults")).size(13).center().width(Fill))
                .padding(6)
                .width(134)
                .on_press(Msg::Paper(Action::Reset))
                .style(paint(ui.btn, 6.))
        ]
    ]
    .spacing(10)
    .into()
}

fn font_button(
    ui: Ui,
    key: &'static str,
    active: bool,
    action: Action,
) -> iced::widget::Button<'static, Msg> {
    button(text(ui.tr(key)).size(13).width(Fill).center())
        .padding(7)
        .width(Fill)
        .style(paint(if active { ui.active } else { ui.btn }, 6.))
        .on_press(Msg::Paper(action))
}

fn font_controls(ui: Ui, c: &cecilia_core::captions::Caption) -> El<'_> {
    let btn = |key, active, action| font_button(ui, key, active, action);
    let pt = c.size.div_ceil(10);
    row![
        pick_list(["Times New Roman", "Arial"], Some(c.family.as_str()), |v| {
            Msg::Paper(Action::Family(if v == "Arial" {
                "Arial"
            } else {
                "Times New Roman"
            }))
        })
        .width(196)
        .padding(7)
        .text_size(14),
        btn("−", false, Action::Size(pt.saturating_sub(1))).width(32),
        text(format!("{} pt", f32::from(c.size) / 10.))
            .center()
            .width(67)
            .size(13),
        btn("+", false, Action::Size(pt + 1)).width(32),
        space().width(Fill),
        btn("B", c.bold, Action::Bold).width(44),
        btn("I", c.italic, Action::Italic).width(44)
    ]
    .align_y(Center)
    .spacing(8)
    .into()
}

fn captions<'a>(ui: Ui, ed: &'a Editor, doc: &crate::Document) -> El<'a> {
    use cecilia_core::captions::{EVEN, FIRST, ODD, Slot::*, TOKENS};
    let page = if FIRST.contains(&ed.slot) {
        1
    } else if EVEN.contains(&ed.slot) {
        2
    } else {
        3
    };
    let pages = [
        (FIRST, "First page"),
        (EVEN, "Even pages"),
        (ODD, "Other odd pages"),
    ]
    .map(|(slots, label)| Choice {
        value: slots[0],
        label: ui.tr(label).into(),
    });
    let elements = cecilia_core::captions::slots(page)
        .iter()
        .map(|&value| Choice {
            value,
            label: ui
                .tr(match value {
                    Title => "Title",
                    Subtitle => "Subtitle",
                    Artist => "Artist",
                    Album => "Album",
                    Words => "Lyrics by",
                    Music => "Music by",
                    WordsAndMusic => "Words and music",
                    Tabber => "Transcribed by",
                    Copyright | EvenCopyright | OddCopyright => "Copyright",
                    Copyright2 | EvenCopyright2 | OddCopyright2 => "Copyright line 2",
                    PageNumber | EvenFooter | OddFooter => "Page number",
                    EvenHeader | OddHeader => "Header",
                    _ => unreachable!("score labels are not page templates"),
                })
                .to_owned(),
        })
        .collect::<Vec<_>>();
    let selected = elements.iter().find(|e| e.value == ed.slot).cloned();
    let c = &ed.captions[ed.slot];
    let select = |v: Choice<_>| Msg::Paper(Action::Slot(v.value));
    let line = row![
        pick_list(pages.clone(), Some(pages[page - 1].clone()), select)
            .width(188)
            .padding(7)
            .text_size(14),
        pick_list(elements, selected, select)
            .width(Fill)
            .padding(7)
            .text_size(14),
        toggler(c.visible)
            .size(19)
            .on_toggle(|v| Msg::Paper(Action::Visible(v)))
    ]
    .spacing(14)
    .align_y(Center);
    let input = row![
        text_input("", &c.template)
            .on_input(|v| Msg::Paper(Action::Template(v)))
            .on_submit(Msg::Create)
            .size(14)
            .padding(8),
        pick_list(TOKENS, None::<&'static str>, |v| Msg::Paper(
            Action::Append(v)
        ))
        .placeholder(ui.tr("Append field"))
        .text_size(13)
        .padding(8)
        .width(160)
    ]
    .spacing(10)
    .align_y(Center);
    let btn = |key, active, action| font_button(ui, key, active, action);
    let format = font_controls(ui, c);
    let align = row![
        btn("Align left", c.align == 0, Action::Align(0)),
        btn("Center", c.align == 1, Action::Align(1)),
        btn("Align right", c.align == 2, Action::Align(2)),
    ]
    .spacing(4);
    let value = ed.captions.render(
        ed.slot,
        &doc.score.meta,
        page,
        doc.layout.pages.len().max(page),
    );
    let preview: El<'_> = if value.is_empty() {
        text(ui.tr(if c.visible {
            "No text to display"
        } else {
            "Do not show"
        }))
        .size(13)
        .color(color!(0x64676d))
        .width(Fill)
        .center()
        .into()
    } else {
        super::song::caption_text(c, value, (f32::from(c.size) * 0.144).clamp(10., 42.))
            .width(Fill)
            .color(Color::BLACK)
            .into()
    };
    let preview = container(slim(preview))
        .width(Fill)
        .height(90)
        .padding(14)
        .center_y(90)
        .style(|_| container::background(PAPER).border(border::rounded(6)));
    column![
        line,
        input,
        format,
        align,
        rule::horizontal(1),
        preview,
        row![
            space().width(Fill),
            btn("Defaults", false, Action::Reset).width(134)
        ]
    ]
    .spacing(13)
    .into()
}

fn names(ui: Ui, style: cecilia_core::TrackNameStyle) -> El<'static> {
    use cecilia_core::TrackNameStyle;
    let placement = |title: &'static str, multi: bool| {
        let (visible, mode) = if multi {
            (style.multi, style.multi_mode)
        } else {
            (style.single, style.single_mode)
        };
        let options = [
            "Hide names",
            "First system only",
            "First system on each page",
            "Every system",
        ]
        .into_iter()
        .enumerate()
        .map(|(value, key)| Choice {
            value,
            label: ui.tr(key).to_owned(),
        })
        .collect::<Vec<_>>();
        let selected = options
            .get(if visible { usize::from(mode) + 1 } else { 0 })
            .cloned();
        row![
            text(ui.tr(title)).size(14).width(Fill),
            pick_list(options, selected, move |choice| {
                let mut next = style;
                let (show, mode) = if multi {
                    (&mut next.multi, &mut next.multi_mode)
                } else {
                    (&mut next.single, &mut next.single_mode)
                };
                *show = choice.value != 0;
                if *show {
                    *mode = (choice.value - 1) as u8;
                }
                Msg::Paper(Action::Names(next))
            })
            .width(260)
            .padding(7)
            .text_size(14)
        ]
        .align_y(Center)
    };
    let pair = |a: &'static str, b: &'static str, field: fn(&mut TrackNameStyle) -> &mut bool| {
        let option = |key, value| {
            let mut next = style;
            let selected = *field(&mut next) == value;
            *field(&mut next) = value;
            button(text(ui.tr(key)).size(13).width(Fill).center())
                .padding(7)
                .width(Fill)
                .style(paint(if selected { ui.active } else { ui.btn }, 6.))
                .on_press(Msg::Paper(Action::Names(next)))
        };
        row![option(a, true), option(b, false)]
            .spacing(3)
            .width(Fill)
    };
    column![
        placement("Single track", false),
        placement("Multitrack", true),
        rule::horizontal(1),
        text(ui.tr("First system")).font(BOLD).size(14),
        row![
            pair("Short name", "Full name", |s| &mut s.first_short),
            pair("Horizontal", "Vertical", |s| &mut s.first_horizontal)
        ]
        .spacing(20),
        text(ui.tr("Following systems")).font(BOLD).size(14),
        row![
            pair("Short name", "Full name", |s| &mut s.other_short),
            pair("Horizontal", "Vertical", |s| &mut s.other_horizontal)
        ]
        .spacing(20),
        row![
            space().width(Fill),
            button(text(ui.tr("Defaults")).size(13).center().width(Fill))
                .padding(6)
                .width(134)
                .on_press(Msg::Paper(Action::Reset))
                .style(paint(ui.btn, 6.))
        ]
    ]
    .spacing(15)
    .into()
}

fn groups(ui: Ui, ed: &Editor) -> El<'_> {
    use cecilia_core::StaffGroups;
    let groups = ed.systems.groups;
    let option =
        |name: &'static str, hint: &'static str, field: fn(&mut StaffGroups) -> &mut bool| {
            let mut next = groups;
            let on = *field(&mut next);
            *field(&mut next) = !on;
            column![
                row![
                    text(ui.tr(name)).font(BOLD).size(14).width(Fill),
                    toggler(on)
                        .size(19)
                        .on_toggle(move |_| Msg::Paper(Action::Groups(next)))
                ]
                .align_y(Center),
                text(ui.tr(hint)).size(13).color(ui.dim)
            ]
            .spacing(7)
            .height(88)
        };
    let fields = column![
        space().height(8),
        option(
            "Staff and TAB",
            "Link standard notation and tablature on the same track.",
            |g| &mut g.tab
        ),
        option(
            "Group by instrument family",
            "Add an outer bracket to adjacent tracks in the same instrument family.",
            |g| &mut g.families
        ),
        option(
            "System divider",
            "Show two slashes between systems on the same page.",
            |g| &mut g.separator
        ),
        rule::horizontal(1),
        space().height(25),
        button(text(ui.tr("Defaults")).size(13).center().width(Fill))
            .padding(6)
            .width(134)
            .on_press(Msg::Paper(Action::Reset))
            .style(paint(ui.btn, 6.))
    ]
    .width(292);
    let mut body = row![fields].spacing(20);
    if let Some(page) = &ed.preview {
        body = body.push(
            container(canvas(ScorePreview(page)).width(Fill).height(Fill))
                .width(Fill)
                .height(350)
                .padding(9)
                .style(|_| container::Style {
                    background: Some(Color::WHITE.into()),
                    border: border::rounded(8),
                    ..Default::default()
                }),
        );
    }
    body.into()
}
