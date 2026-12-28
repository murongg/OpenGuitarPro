use super::*;
use crate::song::{Field, Inspector};
use iced::widget::column;
use iced::{
    Task,
    keyboard::{Key, key::Named},
    widget::operation::{AbsoluteOffset, focus, scroll_to},
};

impl Inspector {
    fn height(&self, field: Field) -> f32 {
        10. + 17. * self.content(field).line_count().clamp(1, 4) as f32
    }

    pub fn focus(&self, field: Field) -> Task<Msg> {
        // Keep the focused row in view even in the smallest window with the mixer open.
        let y = Field::ALL
            .iter()
            .take_while(|&&f| f != field)
            .map(|&f| self.height(f) + 35.)
            .sum::<f32>();
        Task::batch([
            scroll_to("inspector", AbsoluteOffset { x: 0., y }),
            focus(field.label()),
        ])
    }

    pub(super) fn form(&self, ui: Ui) -> Column<'_, Msg> {
        let mut rows = column![heading(ui.tr("Info"))];
        for field in Field::ALL.into_iter().take(if self.more { 10 } else { 2 }) {
            rows = rows.push(label(ui.tr(field.label()))).push(
                text_editor(self.content(field))
                    .id(field.label())
                    .height(self.height(field))
                    .size(13)
                    .line_height(text::LineHeight::Absolute(iced::Pixels(17.)))
                    .padding(5)
                    .key_binding(|event| {
                        use text_editor::{Binding, Status};
                        if matches!(event.status, Status::Focused { .. }) {
                            match event.key.as_ref() {
                                Key::Named(Named::Enter) if event.modifiers.control() => {
                                    return Some(Binding::Enter);
                                }
                                Key::Named(Named::Enter | Named::Escape) => {
                                    return Some(Binding::Sequence(vec![Binding::Unfocus]));
                                }
                                Key::Character("z" | "Z") if event.modifiers.command() => {
                                    return Some(Binding::Custom(if event.modifiers.shift() {
                                        Msg::Redo
                                    } else {
                                        Msg::Undo
                                    }));
                                }
                                Key::Character("p" | "P")
                                    if event.modifiers.command() && !event.modifiers.alt() =>
                                {
                                    return Some(Binding::Custom(if event.modifiers.shift() {
                                        Msg::ExportPdf
                                    } else {
                                        Msg::Print
                                    }));
                                }
                                Key::Character("s" | "S") if event.modifiers.command() => {
                                    return Some(Binding::Custom(if event.modifiers.shift() {
                                        Msg::SaveAs
                                    } else {
                                        Msg::Save
                                    }));
                                }
                                _ => {}
                            }
                        }
                        Binding::from_key_press(event)
                    })
                    .on_action(move |a| Msg::Info(field, a))
                    .style(move |_, status| text_editor::Style {
                        background: ui.dark.into(),
                        value: ui.white,
                        placeholder: ui.dim,
                        selection: ui.tab,
                        border: border::rounded(5).width(1).color(
                            if matches!(status, text_editor::Status::Focused { .. }) {
                                ui.accent
                            } else {
                                ui.btn
                            },
                        ),
                    }),
            );
        }
        rows.push(
            row![
                tooltip(
                    text(ui.tr("Ctrl+↵ New line")).size(12).color(ui.dim),
                    text(ui.tr("Ctrl+Return for a new line, Return to finish")).size(12),
                    Position::FollowCursor
                )
                .style(|t| container::background(colors(t).black)),
                space().width(Fill),
                button(
                    text(if self.more {
                        ui.tr("Less ▴")
                    } else {
                        ui.tr("More ▾")
                    })
                    .size(12)
                )
                .padding([4, 7])
                .style(paint(ui.btn, 5.))
                .on_press(Msg::MoreInfo)
            ]
            .align_y(Center),
        )
    }
}

use cecilia_core::captions::{self, Caption, Slot};

pub(super) fn caption_text(c: &Caption, value: String, size: f32) -> text::Rich<'static, (), Msg> {
    use iced::font::Style;
    let face = Font {
        weight: if c.bold { Weight::Bold } else { Weight::Normal },
        family: if c.sans() {
            Family::Name("Arial")
        } else {
            SERIF.family
        },
        ..Font::DEFAULT
    };
    // The system CJK fallback has no italic face. Keep real glyphs for these
    // runs while allowing the Latin text alongside them to use italics.
    let mut spans = Vec::new();
    if c.italic {
        let italic = Font {
            style: Style::Italic,
            ..face
        };
        let mut start = 0;
        let mut current = italic;
        for (i, ch) in value.char_indices() {
            let next = if cecilia_engrave::fonts::fonts()
                .has(cecilia_engrave::display::FontKind::Text, ch)
            {
                italic
            } else {
                face
            };
            if next != current {
                if i > start {
                    spans.push(span(value[start..i].to_owned()).font(current));
                }
                current = next;
                start = i;
            }
        }
        spans.push(span(value[start..].to_owned()).font(current));
    } else {
        spans.push(span(value).font(face));
    }
    rich_text(spans).size(size).align_x(alignment(c))
}

fn alignment(c: &Caption) -> iced::alignment::Horizontal {
    use iced::alignment::Horizontal::*;
    match c.align {
        0 => Left,
        2 => Right,
        _ => Center,
    }
}

fn line(ui: Ui, app: &App, id: Slot, number: usize, scale: f32) -> Option<El<'static>> {
    use Slot::*;
    let doc = &app.doc;
    let captions = &doc.score.page.captions;
    let c = &captions[id];
    let mut value = captions.render(id, &doc.score.meta, number, doc.layout.pages.len());
    if id == Title && value.is_empty() && c.visible && c.template == "%TITLE%" {
        value = app.title(ui.lang).to_owned();
    }
    if value.is_empty() {
        return None;
    }
    let field = match id {
        Title | OddHeader | EvenHeader => Some(Field::Title),
        Subtitle => Some(Field::Subtitle),
        Artist => Some(Field::Artist),
        Album => Some(Field::Album),
        Words => Some(Field::Words),
        Music | WordsAndMusic => Some(Field::Music),
        Tabber => Some(Field::Transcriber),
        PageNumber | EvenFooter | OddFooter => None,
        _ => Some(Field::Copyright),
    };
    let align = alignment(c);
    let label = caption_text(c, value, f32::from(c.size) * 0.144 * scale);
    let content: El<'static> = if let Some(field) = field {
        button(label)
            .padding(0)
            .style(move |_, status| score_link(ui.palette, status))
            .on_press(Msg::FocusInfo(field))
            .into()
    } else {
        label.color(Color::BLACK).into()
    };
    Some(container(content).width(Fill).align_x(align).into())
}

pub fn header(ui: Ui, a: &App, size: iced::Size, number: usize) -> El<'static> {
    let (z, top, inset, limit) = if a.doc.view.uses_design() {
        let z = a.doc.page_zoom();
        (
            z,
            if number == 1 { 52. * z } else { 8. * z },
            24. * z,
            300. * z,
        )
    } else {
        (
            (size.width / 1456.).clamp(0.78, 1.),
            (size.height * 0.055).min(56.),
            24.,
            size.height * 0.32,
        )
    };
    let scale = z * a.doc.score.page.spacing.font_factor() as f32;
    let mut visible = captions::headers(number)
        .iter()
        .filter_map(|&id| line(ui, a, id, number, scale))
        .peekable();
    if visible.peek().is_none() {
        return space().height(0).into();
    }
    let rows = Column::with_children(visible).width(Fill);
    container(slim(container(rows).width(Fill).padding(
        iced::Padding::new(0.).top(top).left(inset).right(inset),
    )))
    .max_height(limit)
    .width(Fill)
    .into()
}

pub fn footer(ui: Ui, a: &App, number: usize, zoom: f32) -> El<'static> {
    let scale = zoom * a.doc.score.page.spacing.font_factor() as f32;
    let mut rows = column![].width(Fill);
    for &id in captions::footers(number) {
        if !a.doc.view.paged()
            && matches!(id, Slot::PageNumber | Slot::OddFooter | Slot::EvenFooter)
        {
            continue;
        }
        if let Some(row) = line(ui, a, id, number, scale) {
            rows = rows.push(row);
        }
    }
    container(slim(rows))
        .padding([0., 24. * zoom])
        .max_height(80. * zoom)
        .width(Fill)
        .into()
}
