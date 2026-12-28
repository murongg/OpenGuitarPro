use super::*;
use iced::widget::column;

struct House;

impl canvas::Program<Msg> for House {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &iced::Renderer,
        theme: &Theme,
        bounds: iced::Rectangle,
        _: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let ui = colors(theme);
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let house = canvas::Path::new(|p| {
            p.move_to([1., 8.].into());
            for point in [
                [9., 1.],
                [17., 8.],
                [16., 9.5],
                [15., 8.7],
                [15., 16.],
                [10.5, 16.],
                [10.5, 11.],
                [7.5, 11.],
                [7.5, 16.],
                [3., 16.],
                [3., 8.7],
                [2., 9.5],
            ] {
                p.line_to(point.into());
            }
            p.close();
        });
        frame.fill(&house, ui.white);
        vec![frame.into_geometry()]
    }
}

pub(super) fn button(ui: Ui) -> El<'static> {
    tooltip(
        iced::widget::button(canvas(House).width(18).height(18))
            .padding([3, 9])
            .on_press(Msg::Home)
            .style(paint(ui.btn, 5.)),
        text(ui.tr("Home  ⌘B")).size(12),
        Position::FollowCursor,
    )
    .style(|t| container::background(colors(t).black))
    .into()
}

pub(super) fn view<'a>(ui: Ui, s: &'a Studio, search: &'a str, size: iced::Size) -> El<'a> {
    use iced::widget::button;
    let action = |name, shortcut, msg| {
        button(
            row![
                text(name).size(15),
                space().width(Fill),
                text(shortcut).size(13).color(ui.dim)
            ]
            .align_y(Center),
        )
        .width(212)
        .padding([8, 14])
        .on_press(msg)
        .style(paint(ui.base, 5.))
    };
    let query = search.trim().to_lowercase();
    let mut list = column![].spacing(3);
    let mut count = 0;
    for (i, a) in s.tabs.iter().enumerate() {
        let artist = &a.doc.score.meta.artist;
        if !query.is_empty()
            && !a.title(ui.lang).to_lowercase().contains(&query)
            && !artist.to_lowercase().contains(&query)
        {
            continue;
        }
        count += 1;
        let title = format!(
            "{}{}",
            if a.dirty() { "•  " } else { "" },
            clip(a.title(ui.lang), 32)
        );
        list = list.push(
            button(
                row![
                    text(title).size(14),
                    space().width(Fill),
                    text(ui.lang.format(
                        "{} bars",
                        &[format_args!("{}", a.doc.score.master_bars.len())]
                    ))
                    .size(12)
                ]
                .align_y(Center)
                .spacing(8),
            )
            .width(Fill)
            .padding([10, 12])
            .on_press(Msg::Tab(i))
            .style(paint(if s.active == i { ui.active } else { ui.dark }, 4.)),
        );
    }
    if count == 0 {
        list = list.push(container(label(ui.tr("No matching scores"))).padding(16));
    }
    let app = s.current();
    let page = &app.doc.layout.pages[0];
    let height = (size.height - 381.).clamp(160., 500.);
    let width = (height * page.width as f32 / page.height as f32).min(340.);
    let preview = column![
        text(clip(app.title(ui.lang), 28))
            .size(17)
            .font(SERIF)
            .color(Color::BLACK),
        container(Element::new(app.sheet(0)))
            .width(width)
            .height(height)
    ]
    .align_x(Center);
    let preview = button(
        container(preview)
            .padding(12)
            .style(move |_| container::background(PAPER)),
    )
    .padding(0)
    .style(paint(PAPER, 2.))
    .on_press(Msg::Home);
    let panels = row![
        column![
            text(ui.tr("Open scores")).size(15).font(BOLD),
            container(slim(list))
                .padding(6)
                .height(Fill)
                .width(Fill)
                .style(move |_| container::background(ui.dark).border(border::rounded(7)))
        ]
        .spacing(12)
        .width(Fill),
        column![
            text(ui.tr("Current score")).size(15).font(BOLD),
            container(preview)
                .center(Fill)
                .style(move |_| container::background(ui.dark).border(border::rounded(7)))
        ]
        .spacing(12)
        .width(Fill)
    ]
    .spacing(16)
    .width((size.width - 72.).min(920.))
    .height(Fill);
    let content = column![
        row![
            button(text(ui.tr("←   Back to score  ⌘B")).size(14))
                .on_press(Msg::Home)
                .style(paint(ui.base, 4.)),
            space().width(Fill),
            key(
                ui.tr("Settings  ⌘,"),
                Some(Msg::Settings),
                130.,
                ui.btn,
                ui.tr("Settings")
            )
        ]
        .align_y(Center),
        row![
            text("Open").size(36),
            text("Guitar").size(36).font(BOLD),
            text("Pro").size(36).font(BOLD).color(ui.accent)
        ],
        column![
            action(ui.tr("New document"), "⌘N", Msg::New),
            action(ui.tr("Open score…"), "⌘O", Msg::Open)
        ],
        text_input(ui.tr("Search open scores or artists"), search)
            .on_input(Msg::HomeSearch)
            .width(340)
            .size(14)
            .padding([8, 12]),
        space().height(4),
        panels
    ]
    .align_x(Center)
    .spacing(14)
    .padding(22);
    container(content)
        .center(Fill)
        .style(move |_| container::background(ui.base).color(ui.white))
        .into()
}
