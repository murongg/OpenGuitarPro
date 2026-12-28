use crate::{App, Msg};
use cecilia_core::FingeringStyle;
use iced::keyboard::{Key, Modifiers};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hand {
    Left,
    Right,
}

impl Hand {
    pub fn symbols(self, style: FingeringStyle) -> [char; 5] {
        match self {
            Self::Left => style.left(),
            Self::Right => style.right(),
        }
    }

    fn index(self, c: char, style: FingeringStyle) -> Option<u8> {
        // A style switch must keep saved commands in the default alphabet usable.
        [style, FingeringStyle::default()]
            .into_iter()
            .find_map(|s| {
                self.symbols(s)
                    .iter()
                    .position(|f| f.eq_ignore_ascii_case(&c))
                    .map(|i| i as u8)
            })
    }

    pub fn shortcut(self, key: &Key, mods: Modifiers, style: FingeringStyle) -> Option<Msg> {
        let Key::Character(c) = key else { return None };
        if !mods.difference(Modifiers::SHIFT).is_empty() || c.len() != 1 {
            return None;
        }
        self.index(c.as_bytes()[0] as char, style).map(Msg::Finger)
    }

    fn set(self, n: &mut cecilia_core::Note, value: Option<u8>) {
        match self {
            Self::Left => n.effects.left_finger = value,
            Self::Right => n.effects.right_finger = value,
        }
    }

    pub fn pattern(self, app: &mut App, input: &str) -> Result<(), &'static str> {
        enum Step {
            Skip,
            NextBeat,
            Set(Option<u8>),
        }
        let (first, last) = app.pattern_span(false).ok_or("Select a note")?;
        let mut steps = vec![];
        for c in input.chars() {
            steps.push(match c {
                '-' => Step::Skip,
                ' ' => Step::NextBeat,
                '0' if self == Self::Left => Step::Set(None),
                _ => {
                    let finger = self
                        .index(c, app.doc.score.fingerings)
                        .ok_or("Invalid fingering characters")?;
                    Step::Set(Some(finger))
                }
            });
        }
        if steps.is_empty() {
            return Err("Enter fingering");
        }
        let mut pattern = steps.iter().cycle();
        app.edit_through(first, last, |b| {
            // Bass to treble, independent of the note order stored by each file format.
            let mut notes: Vec<_> = b.notes.iter_mut().filter(|n| !n.tie).collect();
            notes.sort_unstable_by_key(|n| std::cmp::Reverse(n.string));
            for n in notes {
                match pattern.next().unwrap() {
                    Step::Skip => {}
                    Step::NextBeat => break,
                    Step::Set(value) => self.set(n, *value),
                }
            }
        });
        Ok(())
    }

    pub fn open(self, app: &App) -> Option<Editor> {
        let string = app.selected?.string;
        let mut values = app
            .selected_beats()
            .filter_map(|b| b.note_on_string(string))
            .map(|n| match self {
                Self::Left => n.effects.left_finger,
                Self::Right => n.effects.right_finger,
            });
        let value = values.next()?;
        let mut editor = Editor {
            hand: self,
            string,
            count: 1,
            value,
            mixed: false,
        };
        for v in values {
            editor.count += 1;
            editor.mixed |= v != value;
        }
        Some(editor)
    }
}

pub struct Editor {
    pub hand: Hand,
    pub string: u8,
    pub count: usize,
    pub value: Option<u8>,
    pub mixed: bool,
}

impl Editor {
    pub fn select(&mut self, value: Option<u8>) {
        if value.is_none_or(|i| i < 5) {
            self.value = value;
            self.mixed = false;
        }
    }

    pub fn commit(&self, app: &mut App) {
        // Return on a mixed selection must not copy the first note across the range.
        if self.mixed {
            return;
        }
        app.edit_beats(|b| {
            if let Some(n) = b.notes.iter_mut().find(|n| n.string == self.string) {
                self.hand.set(n, self.value);
            }
        });
    }
}
