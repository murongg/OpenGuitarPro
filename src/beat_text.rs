//! Free text belongs to one beat, independently of its chord, lyrics or section marker.
use crate::{App, Change, Selection};
use iced::widget::text_editor::{Action, Content, Cursor};

pub struct Editor {
    pub selected: Selection,
    pub content: Content,
    pub existing: bool,
    pub empty: bool,
    history: Vec<(String, Cursor)>,
    redo: Vec<(String, Cursor)>,
}

impl Editor {
    pub fn open(app: &App, selected: Selection) -> Self {
        let b = app.doc.beat(selected);
        let value = b.text.as_deref().unwrap_or_default();
        Self {
            selected,
            content: Content::with_text(value),
            existing: b.text.is_some(),
            empty: b.empty,
            history: vec![],
            redo: vec![],
        }
    }

    pub fn input(&mut self, action: Action) {
        if action.is_edit() {
            if self.history.len() == 80 {
                self.history.remove(0);
            }
            self.history
                .push((self.content.text(), self.content.cursor()));
            self.redo.clear();
        }
        self.content.perform(action);
    }

    pub fn restore(&mut self, redo: bool) {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.history)
        } else {
            (&mut self.history, &mut self.redo)
        };
        if let Some((value, cursor)) = from.pop() {
            to.push((self.content.text(), self.content.cursor()));
            self.content = Content::with_text(&value);
            self.content.move_to(cursor);
        }
    }

    pub fn commit(&self, app: &mut App, remove: bool) {
        let n = self.selected;
        let before = app.doc.beat(n);
        let value = self.content.text();
        let text = (!remove && !value.trim().is_empty())
            .then(|| value.trim_matches(['\n', '\r', '\t']).to_owned());
        if before.text == text {
            return;
        }
        if before.empty {
            // An empty slot is not serialized. Make a rest only on confirmation.
            let mut b = before.clone();
            b.empty = false;
            b.text = text;
            app.edit(Change::Note(n, Box::new(b)));
        } else {
            app.edit(Change::BeatText(n.beat, text));
        }
    }
}
