use super::*;
use crate::picture::{Action, Editor, Format, Scope};
use iced::widget::column;

pub(super) fn panel(ui: Ui, ed: &Editor) -> El<'_> {
    let label = |s: &'static str| text(ui.tr(s)).size(13).color(ui.dim);
    let control = |s: &'static str, action: Option<Msg>, selected: bool| {
        button(text(ui.tr(s)).size(13).center().width(Fill))
            .padding([7, 9])
            .width(Fill)
            .on_press_maybe(action.filter(|_| !ed.busy))
            .style(paint(if selected { ui.active } else { ui.btn }, 6.))
    };
    let input = |value: &str, action: fn(String) -> Action| {
        text_input("", value)
            .size(14)
            .padding(7)
            .on_input_maybe((!ed.busy).then_some(move |v| Msg::Picture(action(v))))
            .on_submit(Msg::Create)
    };
    let tip = [
        ("f", "File name"),
        ("T", "Title"),
        ("t", "Track name"),
        ("n", "Track number"),
        ("N", "Track count"),
        ("d", "Date"),
        ("h", "Time"),
    ]
    .map(|(key, desc)| format!("%{key}    {}", ui.tr(desc)))
    .join("\n");
    let title = match ed.format {
        Format::Png => "Export PNG…",
        Format::Svg => "Export SVG…",
    };
    let folder = ed.folder.display().to_string();
    let dest = tooltip(
        button(text(folder.clone()).size(13).wrapping(text::Wrapping::None))
            .padding(8)
            .width(Fill)
            .clip(true)
            .style(paint(ui.btn, 6.))
            .on_press_maybe((!ed.busy).then_some(Msg::Picture(Action::Folder))),
        text(folder).size(12),
        Position::Bottom,
    )
    .style(move |_| container::background(ui.black));
    let pages = ed.scope == Scope::Pages;
    let scope = row![
        control(
            "Page numbers",
            Some(Msg::Picture(Action::Scope(Scope::Pages))),
            pages
        ),
        control(
            "Selection",
            ed.has_selection()
                .then_some(Msg::Picture(Action::Scope(Scope::Selection))),
            !pages
        )
    ]
    .spacing(3);
    let mut fields = column![
        row![
            label("File name"),
            tooltip(
                text("ⓘ").color(ui.dim).size(15),
                text(tip).size(13),
                Position::Bottom
            )
            .padding(10)
            .style(move |_| container::background(ui.black))
        ]
        .spacing(7)
        .align_y(Center),
        input(&ed.name, Action::Name).id("picture-name"),
        label("Folder"),
        dest,
        row![
            label("Resolution"),
            input(&ed.dpi, Action::Dpi).width(68),
            label("DPI"),
            space().width(Fill),
            checkbox(ed.transparent)
                .size(16)
                .text_size(13)
                .label(ui.tr("Transparent background"))
                .on_toggle(|v| Msg::Picture(Action::Transparent(v)))
        ]
        .spacing(9)
        .align_y(Center),
        label("Range"),
        scope
    ]
    .spacing(10);
    if pages {
        fields = fields.push(
            row![
                input(&ed.first, Action::First).width(56),
                label("to"),
                input(&ed.last, Action::Last).width(56),
                text(format!("/ {}", ed.total())).size(13).color(ui.dim),
                control("All pages", Some(Msg::Picture(Action::All)), false)
            ]
            .spacing(9)
            .align_y(Center),
        );
    }
    let name = ed.preview_name();
    let dpi = ed.resolution();
    let valid = name.is_ok() && dpi.is_ok();
    let error = ed
        .error
        .as_ref()
        .or(name.as_ref().err())
        .or(dpi.as_ref().err());
    let mut preview = column![].align_x(Center).spacing(8);
    if let Ok([page, ..]) = ed.pages() {
        preview = preview.push(canvas(ScorePreview(page)).width(Fill).height(Fill));
        if let Ok(d) = dpi {
            let scale = f64::from(d) / 72.;
            preview = preview.push(
                text(format!(
                    "{:.0} × {:.0} px",
                    page.width * scale,
                    page.height * scale
                ))
                .size(12)
                .color(ui.dim),
            );
        }
    }
    let preview = container(preview)
        .width(232)
        .height(Fill)
        .padding(14)
        .style(move |_| container::Style {
            background: Some(ui.dark.into()),
            border: border::rounded(10),
            ..Default::default()
        });
    let status = if let Some(e) = error {
        text(ui.lang.message(e)).color(ui.voice)
    } else {
        text(name.unwrap_or_default()).color(ui.dim)
    };
    let panel = container(
        column![
            text(ui.tr(title).trim_end_matches('…')).size(21).font(BOLD),
            row![fields.width(Fill), preview].spacing(24).height(321),
            container(status.size(13).wrapping(text::Wrapping::None))
                .clip(true)
                .width(Fill),
            row![
                checkbox(ed.reveal)
                    .size(16)
                    .text_size(13)
                    .label(ui.tr("Open folder after export"))
                    .on_toggle(|v| Msg::Picture(Action::Reveal(v))),
                space().width(Fill),
                control("Cancel", Some(Msg::Cancel), false).width(90),
                control(
                    if ed.busy { "Exporting…" } else { "Export" },
                    valid.then_some(Msg::Create),
                    true
                )
                .width(116)
            ]
            .spacing(10)
            .align_y(Center)
        ]
        .spacing(15),
    )
    .width(Fill)
    .max_width(700)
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
