//! Per-tab song inspector. Only text changes enter the score's undo history.
use crate::{App, Change};
use cecilia_core::Metadata;
use iced::widget::text_editor::{Action, Content, Cursor};
use std::mem::replace;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Title,
    Artist,
    Subtitle,
    Album,
    Words,
    Music,
    Copyright,
    Transcriber,
    Notice,
    Instructions,
}

impl Field {
    pub const ALL: [Self; 10] = [
        Self::Title,
        Self::Artist,
        Self::Subtitle,
        Self::Album,
        Self::Words,
        Self::Music,
        Self::Copyright,
        Self::Transcriber,
        Self::Notice,
        Self::Instructions,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::Artist => "Artist",
            Self::Subtitle => "Subtitle",
            Self::Album => "Album",
            Self::Words => "Lyrics by",
            Self::Music => "Music by",
            Self::Copyright => "Copyright",
            Self::Transcriber => "Transcribed by",
            Self::Notice => "Notes",
            Self::Instructions => "Instructions",
        }
    }

    fn swap(self, m: &mut Metadata, value: String) -> String {
        let slot = match self {
            Self::Title => &mut m.title,
            Self::Artist => &mut m.artist,
            Self::Subtitle => &mut m.subtitle,
            Self::Album => &mut m.album,
            Self::Words => &mut m.words,
            Self::Music => &mut m.music,
            Self::Copyright => &mut m.copyright,
            Self::Transcriber => &mut m.tab_author,
            Self::Instructions => &mut m.instructions,
            Self::Notice => {
                let lines = if value.is_empty() {
                    vec![]
                } else {
                    value.split('\n').map(str::to_owned).collect()
                };
                return replace(&mut m.notices, lines).join("\n");
            }
        };
        replace(slot, value)
    }
}

pub fn shared_credit(m: &Metadata) -> bool {
    !m.music.is_empty() && m.music == m.words
}

pub struct Inspector {
    pub more: bool,
    fields: [Content; 10],
}

impl Inspector {
    pub fn new(m: &Metadata) -> Self {
        let fields = [
            &m.title,
            &m.artist,
            &m.subtitle,
            &m.album,
            &m.words,
            &m.music,
            &m.copyright,
            &m.tab_author,
            &m.notices.join("\n"),
            &m.instructions,
        ]
        .map(|s| Content::with_text(s));
        Self {
            more: false,
            fields,
        }
    }

    pub fn content(&self, f: Field) -> &Content {
        &self.fields[f as usize]
    }
}

pub struct Edit {
    field: Field,
    value: String,
    cursor: Cursor,
}

impl Edit {
    pub fn exchange(self, app: &mut App) -> Self {
        let editor = &mut app.info.fields[self.field as usize];
        let cursor = editor.cursor();
        *editor = Content::with_text(&self.value);
        editor.move_to(self.cursor);
        let value = self.field.swap(&mut app.doc.score.meta, self.value);
        Self {
            field: self.field,
            value,
            cursor,
        }
    }
}

impl App {
    pub fn edit_info(&mut self, field: Field, action: Action) {
        let editor = &mut self.info.fields[field as usize];
        let cursor = editor.cursor();
        let editing = action.is_edit();
        editor.perform(action);
        if editing {
            let next = editor.text();
            let value = field.swap(&mut self.doc.score.meta, next.clone());
            if next != value {
                self.record(Change::Info(Edit {
                    field,
                    value,
                    cursor,
                }));
            }
        }
    }
}
