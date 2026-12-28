//! User tunings are independent of the document, including its capo and undo history.
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    pub name: String,
    pub strings: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Save,
    Update,
    Delete,
}

#[derive(Default)]
pub struct Library {
    path: Option<PathBuf>,
    pub saved: Vec<Preset>,
    pub selected: Option<usize>,
    pub prompt: Option<Operation>,
    pub name: String,
}

const UNREADABLE: &str = "Cannot read tunings. The file is unchanged.";
const UNSAVED: &str = "Could not save tuning. Check the settings folder.";

fn valid_strings(strings: &[u8]) -> bool {
    (3..=10).contains(&strings.len()) && strings.iter().all(|&n| n <= 127)
}

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && name.chars().count() <= 64 && !name.chars().any(char::is_control)
}

fn read(path: &Path) -> Result<Vec<Preset>, &'static str> {
    let bytes = match fs::read(path) {
        Ok(data) => data,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(_) => return Err(UNREADABLE),
    };
    let presets: Vec<Preset> = serde_json::from_slice(&bytes).map_err(|_| UNREADABLE)?;
    let mut names = std::collections::HashSet::new();
    if presets.iter().any(|p| {
        !valid_name(&p.name)
            || !names.insert(p.name.trim().to_lowercase())
            || !valid_strings(&p.strings)
    }) {
        return Err(UNREADABLE);
    }
    Ok(presets)
}

impl Library {
    pub fn load(&mut self, preferences: &Path) -> Result<(), &'static str> {
        let path = preferences.with_file_name("tunings.json");
        self.saved = read(&path)?;
        self.path = Some(path);
        Ok(())
    }

    pub fn begin(&mut self, op: Operation) {
        self.name = if op == Operation::Save {
            String::new()
        } else if let Some(i) = self.selected {
            self.saved[i].name.clone()
        } else {
            return;
        };
        self.prompt = Some(op);
    }

    pub fn confirm(&mut self, strings: &[u8]) -> Result<(), &'static str> {
        let Some(op) = self.prompt else { return Ok(()) };
        let path = self.path.as_deref().ok_or(UNSAVED)?;
        // A second application window may have changed the library since this draft opened.
        if read(path)? != self.saved {
            return Err("Tunings changed elsewhere. Reopen the tuning window.");
        }
        let mut next = self.saved.clone();
        let selected = if op == Operation::Delete {
            next.remove(self.selected.unwrap());
            None
        } else {
            if !valid_strings(strings) {
                return Err("Check strings, capo and tuning");
            }
            let name = self.name.trim();
            if !valid_name(name) {
                return Err("Enter a name of 1–64 characters");
            }
            let index = if op == Operation::Update {
                self.selected.unwrap()
            } else {
                next.len()
            };
            let key = name.to_lowercase();
            if next
                .iter()
                .enumerate()
                .any(|(i, p)| i != index && p.name.trim().to_lowercase() == key)
            {
                return Err("A tuning already has this name");
            }
            let preset = Preset {
                name: name.into(),
                strings: strings.to_vec(),
            };
            if index == next.len() {
                next.push(preset);
            } else {
                next[index] = preset;
            }
            Some(index)
        };
        crate::preferences::save_json(path, &next).map_err(|_| UNSAVED)?;
        self.saved = next;
        self.selected = selected;
        self.prompt = None;
        Ok(())
    }
}
