use super::instruments::label;
use super::*;
use crate::scales::{Action::*, Browser, SCALES, TAGS, names};
use iced::{
    Point, Rectangle, Renderer, Size, mouse,
    widget::{
        canvas::{Frame, Geometry, Path},
        column,
    },
};

struct Intervals<'a>(&'a Browser);
impl canvas::Program<Msg> for Intervals<'_> {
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
        let ed = self.0;
        let mut f = Frame::new(renderer, b.size());
        let names = names(ed.flats);
        let intervals = [
            "P1", "m2", "M2", "m3", "M3", "P4", "TT", "P5", "m6", "M6", "m7", "M7", "P8",
        ];
        let step = (b.width - 48.) / 12.;
        f.fill_rectangle(Point::new(24., 34.), Size::new(step * 12., 1.), ui.btn);
        let mut prev = 0;
        for d in SCALES[ed.pattern].1.iter().copied().chain([12]) {
            let x = 24. + step * d as f32;
            let color = if d % 12 == 0 { ui.accent } else { ui.white };
            label(
                &mut f,
                x,
                15.,
                names[((ed.root + d) % 12) as usize],
                14.,
                color,
            );
            f.fill(&Path::circle(Point::new(x, 34.), 3.5), color);
            label(&mut f, x, 73., intervals[d as usize], 12., ui.dim);
            if d > 0 {
                let delta = d - prev;
                let units = if delta == 1 {
                    "½".into()
                } else if delta % 2 == 1 {
                    format!("{}½", delta / 2)
                } else {
                    (delta / 2).to_string()
                };
                let gap = step * delta as f32;
                f.fill_rectangle(
                    Point::new(x - gap + 6., 34.),
                    Size::new(gap - 12., 1.5),
                    ui.accent,
                );
                label(&mut f, x - gap / 2., 51., units, 12., ui.accent);
            }
            prev = d;
        }
        vec![f.into_geometry()]
    }
}

pub(super) fn panel(ui: Ui, ed: &Browser) -> El<'_> {
    let names = names(ed.flats);
    let root = ed.root;
    let pattern = ed.pattern;
    let heading = |s: &'static str| text(ui.tr(s)).size(13).font(BOLD);
    let choice = |r, i| Msg::Scale(Choose(r, i));
    let mut list = Column::new().spacing(1);
    let filtered = ed.filtered(ui.lang);
    for &i in &filtered {
        let (name, tones, _) = SCALES[i];
        let row = row![
            text(ui.tr(name)).size(13).width(Fill),
            text(
                tones
                    .iter()
                    .map(|d| names[((root + d) % 12) as usize])
                    .collect::<Vec<_>>()
                    .join("  ")
            )
            .size(12)
            .color(if pattern == i { ui.selected } else { ui.dim })
        ]
        .align_y(Center);
        list = list.push(
            button(row)
                .padding(iced::Padding::from([5, 10]).right(22.))
                .width(Fill)
                .style(paint(if pattern == i { ui.active } else { ui.dark }, 4.))
                .on_press(choice(root, i)),
        );
    }
    if filtered.is_empty() {
        list = list.push(text(ui.tr("No matching scales")).size(13).color(ui.dim));
    }
    let mut tags = Column::new().spacing(5);
    for &tag in TAGS {
        tags = tags.push(
            checkbox(ed.tags.contains(&tag))
                .label(ui.tr(tag))
                .size(14)
                .text_size(13)
                .on_toggle(move |_| Msg::Scale(Tag(tag))),
        );
    }
    let search = column![
        text_input(ui.tr("Scale name"), &ed.query)
            .size(13)
            .padding(7)
            .on_input(|v| Msg::Scale(Query(v))),
        row![
            heading("Tags"),
            space().width(Fill),
            key(
                ui.tr("Reset"),
                Some(Msg::Scale(Reset)),
                70.,
                ui.btn,
                ui.tr("Reset")
            )
        ]
        .align_y(Center),
        scrollable(tags.width(Fill)).height(iced::Length::Fill)
    ]
    .spacing(10)
    .width(188);
    let pitch = pick_list(names.to_vec(), Some(names[root as usize]), move |s| {
        Msg::Scale(Choose(
            names.iter().position(|&n| n == s).unwrap() as u8,
            pattern,
        ))
    })
    .text_size(13)
    .padding(5)
    .width(70);
    let mut controls = row![heading("Tonic"), pitch].spacing(7).align_y(Center);
    for (sign, flats) in [("♭", true), ("♯", false)] {
        controls = controls.push(key(
            sign,
            Some(Msg::Scale(Flats(flats))),
            30.,
            if ed.flats == flats { ui.active } else { ui.btn },
            ui.tr("Accidentals"),
        ));
    }
    controls = controls
        .push(space().width(Fill))
        .push(heading("Interval"))
        .push(key(
            "▶",
            Some(Msg::Scale(Play)),
            32.,
            ui.active,
            ui.tr("Listen"),
        ))
        .push(key(
            "■",
            Some(Msg::Scale(Stop)),
            32.,
            ui.btn,
            ui.tr("Stop preview"),
        ));
    let box_style = move |_: &Theme| container::Style {
        background: Some(ui.dark.into()),
        border: border::rounded(6),
        ..Default::default()
    };
    let library = column![
        container(scrollable(list.width(Fill)).height(Fill))
            .padding(5)
            .style(box_style),
        controls,
        container(canvas(Intervals(ed)).width(Fill).height(90)).style(box_style)
    ]
    .width(Fill)
    .spacing(10);
    let title = row![
        text(ui.tr("Scale")).size(18).font(BOLD),
        text(format!(
            "{}   {}",
            names[root as usize],
            ui.tr(SCALES[pattern].0)
        ))
        .color(ui.accent)
        .size(15)
        .font(BOLD),
        space().width(Fill),
        key("×", Some(Msg::Cancel), 28., ui.base, ui.tr("Close  Esc"))
    ]
    .align_y(Center)
    .spacing(16);
    let select = |value| Msg::Scale(AllRoots(value));
    let find = if ed.matches.is_some() {
        "Hide results"
    } else {
        "Find scales"
    };
    let find_row = row![
        key(
            ui.tr(find),
            Some(Msg::Scale(Find)),
            160.,
            ui.btn,
            ui.tr("Find scales for selection")
        ),
        radio(ui.tr("All roots"), true, Some(ed.all_roots), select)
            .size(15)
            .text_size(13),
        radio(ui.tr("Selected root"), false, Some(ed.all_roots), select)
            .size(15)
            .text_size(13),
    ]
    .spacing(18)
    .align_y(Center);
    let mut body = column![
        title,
        row![library, search].spacing(16).height(320),
        find_row
    ]
    .spacing(14);
    if let Some(results) = &ed.matches {
        if results.is_empty() {
            body = body.push(
                text(ui.tr("Select pitched notes in the score first"))
                    .size(13)
                    .color(ui.accent),
            );
        } else {
            let mut rows = Column::new();
            for m in results {
                let active = m.root == root && m.pattern == pattern;
                let row = row![
                    text(names[m.root as usize]).width(80).size(13),
                    text(ui.tr(SCALES[m.pattern].0)).size(13).width(Fill),
                    text(format!("{}%", m.percent)).size(13).width(80)
                ]
                .align_y(Center);
                rows = rows.push(
                    button(row)
                        .width(Fill)
                        .padding([4, 10])
                        .on_press(choice(m.root, m.pattern))
                        .style(paint(if active { ui.active } else { ui.dark }, 4.)),
                );
            }
            body = body
                .push(
                    row![
                        heading("Tonic").width(80),
                        heading("Scale").width(Fill),
                        text(ui.tr("Shared tones ÷ all distinct tones"))
                            .size(12)
                            .color(ui.dim),
                        space().width(20),
                        heading("Match").width(80)
                    ]
                    .padding([0, 10]),
                )
                .push(
                    container(scrollable(rows.width(Fill)).height(Fill))
                        .height(143)
                        .style(box_style),
                );
        }
    }
    if !ed.error.is_empty() {
        body = body.push(text(ui.lang.message(&ed.error)).size(12));
    }
    let footer = row![
        heading("Show on"),
        space().width(Fill),
        key(
            ui.tr("Piano keyboard"),
            Some(Msg::Scale(Show(true))),
            158.,
            ui.btn,
            ui.tr("Piano keyboard")
        ),
        key(
            ui.tr("Fretboard"),
            Some(Msg::Scale(Show(false))),
            158.,
            ui.active,
            ui.tr("Fretboard")
        )
    ]
    .spacing(10)
    .align_y(Center);
    let panel = container(scrollable(body.push(footer).padding(18)))
        .width(732)
        .style(move |_| container::Style {
            background: Some(ui.base.into()),
            text_color: Some(ui.white),
            border: border::rounded(10).color(ui.btn).width(1),
            ..Default::default()
        });
    container(panel)
        .center(Fill)
        .padding(12)
        .style(|_| container::background(Color::from_rgba(0., 0., 0., 0.5)))
        .into()
}
