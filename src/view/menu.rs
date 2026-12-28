use super::{App, Choice, El, Msg, Ui, border, pick_list};
use iced::{
    Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{Tree, tree},
    },
    widget::PickList,
};

type Dropdown<T> = PickList<'static, Choice<T>, Vec<Choice<T>>, Choice<T>, Msg>;

pub(super) fn dropdown<T: Clone + PartialEq + 'static>(
    ui: Ui,
    compact: bool,
    title: &'static str,
    items: Vec<Choice<T>>,
    action: impl Fn(T) -> Msg + 'static,
) -> Dropdown<T> {
    pick_list(items, None::<Choice<T>>, move |choice| action(choice.value))
        .placeholder(ui.tr(title))
        .width(if compact { 76 } else { 99 })
        .padding(if compact { [5, 5] } else { [4, 10] })
        .text_size(if compact { 12 } else { 13 })
        .style(move |theme, status| pick_list::Style {
            background: match status {
                pick_list::Status::Active => ui.desk,
                pick_list::Status::Hovered => ui.btn,
                pick_list::Status::Opened { .. } => ui.active,
            }
            .into(),
            handle_color: if matches!(status, pick_list::Status::Opened { .. }) {
                ui.selected
            } else {
                ui.dim
            },
            placeholder_color: if matches!(status, pick_list::Status::Opened { .. }) {
                ui.selected
            } else {
                ui.white
            },
            border: border::rounded(0),
            ..pick_list::default(theme, status)
        })
}

pub(super) fn caption(ui: Ui, key: &'static str) -> String {
    let (mac, other) = match key {
        "Previous section" => ("⌥⌘←", "Ctrl+Alt+←"),
        "Next section" => ("⌥⌘→", "Ctrl+Alt+→"),
        "Go to bar…" => ("⌘G", "Ctrl+G"),
        "Tool panel" => ("F2", "F2"),
        "Overview" => ("F8", "F8"),
        "Inspector" => ("F5 / F6", "F5 / F6"),
        "Track inspector" => ("F6", "F6"),
        "Previous track" => ("⌘↑", "Ctrl+↑"),
        "Next track" => ("⌘↓", "Ctrl+↓"),
        _ => return ui.tr(key).into(),
    };
    let shortcut = if cfg!(target_os = "macos") {
        mac
    } else {
        other
    };
    format!("{}  {shortcut}", ui.tr(key))
}

#[derive(Clone, PartialEq)]
pub(super) enum Section {
    Edit,
    Previous,
    Next,
    Start(usize),
}

pub(super) fn sections(ui: Ui, compact: bool, app: &App) -> Dropdown<Section> {
    use Section::*;
    let mut choices = vec![
        Choice {
            value: Edit,
            label: ui.tr("Add / edit…  ⌥⌘+").into(),
        },
        Choice {
            value: Previous,
            label: caption(ui, "Previous section"),
        },
        Choice {
            value: Next,
            label: caption(ui, "Next section"),
        },
    ];
    // The same title and letter may occur repeatedly. Jump by absolute bar, even during playback.
    for (i, bar) in app.doc.score.master_bars.iter().enumerate() {
        if let Some(marker) = &bar.marker {
            let name =
                format!("{} {}", marker.letter, marker.title).replace(['\r', '\n', '\t'], " ");
            choices.push(Choice {
                value: Start(i),
                label: format!("{}    {}", i + 1, name.trim()),
            });
        }
    }
    dropdown(ui, compact, "Section", choices, |entry| match entry {
        Edit => Msg::Marker,
        Previous => Msg::NextMarker(false),
        Next => Msg::NextMarker(true),
        Start(i) => Msg::GoToBar(i),
    })
}

// Iced sizes a pick list's overlay from its button. Keep the toolbar compact and widen only the popup.
pub(super) fn wide(content: impl Into<El<'static>>) -> El<'static> {
    Element::new(Menu {
        picker: content.into(),
        anchor: layout::Node::default(),
    })
}

struct Menu {
    picker: El<'static>,
    anchor: layout::Node,
}

impl Widget<Msg, Theme, Renderer> for Menu {
    fn tag(&self) -> tree::Tag {
        self.picker.as_widget().tag()
    }
    fn state(&self) -> tree::State {
        self.picker.as_widget().state()
    }
    fn size(&self) -> Size<Length> {
        self.picker.as_widget().size()
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.picker.as_widget_mut().layout(tree, renderer, limits)
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.picker
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport)
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        viewport: &Rectangle,
    ) {
        self.picker.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        )
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.picker
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }
    fn overlay<'a>(
        &'a mut self,
        tree: &'a mut Tree,
        layout: Layout<'a>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'a, Msg, Theme, Renderer>> {
        let bounds = layout.bounds();
        let width = viewport.width.min(300.);
        let x = bounds
            .x
            .min(viewport.x + viewport.width - width - translation.x);
        self.anchor = layout::Node::new(Size::new(width, bounds.height)).move_to([x, bounds.y]);
        self.picker.as_widget_mut().overlay(
            tree,
            Layout::new(&self.anchor),
            renderer,
            viewport,
            translation,
        )
    }
}
