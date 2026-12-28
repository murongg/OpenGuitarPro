//! MIDI import is staged. Only the explicit import action changes a tab.
use crate::{App, Change, Document, Instrument, tracks};
use cecilia_core::Score;
use cecilia_engrave::{display::Page, engrave};
use cecilia_formats::midi::{Import, Options};
use std::path::Path;

#[derive(Debug, Clone, Copy)]
pub enum Action {
    Select(usize, bool),
    All(bool),
    Focus(usize),
    Current(bool),
    Instrument(usize, Option<Instrument>),
    Options(Options),
    Conductor(Options),
    Global,
    Individual(usize),
    Reset,
}

pub struct Editor {
    pub file: Import,
    pub name: String,
    pub options: Options,
    pub individual: bool,
    pub current: bool,
    pub focus: usize,
    pub preview: Option<Page>,
    pub warning: Option<String>,
    original: Vec<(u8, bool)>,
}

impl Editor {
    pub fn open(path: &Path, app: &App) -> Result<Self, String> {
        let data = crate::document::read_import(path)?;
        let file =
            Import::parse(&data).map_err(|_| "Cannot read MIDI. Choose a format 0 or 1 file.")?;
        let original = file.parts.iter().map(|p| (p.program, p.drums)).collect();
        let mut ed = Self {
            file,
            name: path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            options: Options::default(),
            individual: false,
            current: false,
            focus: 0,
            preview: None,
            warning: None,
            original,
        };
        ed.refresh(app);
        Ok(ed)
    }

    pub fn track_options(&self) -> Options {
        if self.individual {
            self.file.parts[self.focus].options.unwrap_or(self.options)
        } else {
            self.options
        }
    }

    pub fn update(&mut self, action: Action, app: &App) {
        match action {
            Action::Select(i, on) => {
                self.file.parts[i].enabled = on;
                if on {
                    self.focus = i;
                } else if self.focus == i
                    && let Some(next) = self.file.parts.iter().position(|p| p.enabled)
                {
                    self.focus = next;
                }
            }
            Action::All(on) => self.file.parts.iter_mut().for_each(|p| p.enabled = on),
            Action::Focus(i) => self.focus = i,
            Action::Current(on) => self.current = on,
            Action::Individual(i) => {
                self.individual = true;
                self.focus = i;
            }
            Action::Global => self.individual = false,
            Action::Options(opt) if self.individual => {
                self.file.parts[self.focus].options = Some(opt)
            }
            Action::Conductor(opt) | Action::Options(opt) => self.options = opt,
            Action::Instrument(i, instrument) => {
                self.focus = i;
                let p = &mut self.file.parts[i];
                (p.program, p.drums) = instrument.map_or(self.original[i], |inst| {
                    (inst.track().midi.program, inst == Instrument::Drums)
                });
            }
            Action::Reset if self.individual => self.file.parts[self.focus].options = None,
            Action::Reset => {
                self.options = Options::default();
                for (p, &(program, drums)) in self.file.parts.iter_mut().zip(&self.original) {
                    p.program = program;
                    p.drums = drums;
                    p.enabled = true;
                    p.options = None;
                }
            }
        }
        self.refresh(app);
    }

    fn score(&self, app: &App, only: Option<usize>) -> Result<Score, String> {
        let mut score = self
            .file
            .score(&self.options, only, self.current.then_some(&app.doc.score))
            .map_err(|_| "Use a finer grid or check the instrument and voices.")?;
        if score.meta.title.trim().is_empty() {
            score.meta.title = self.name.clone();
        }
        crate::document::validate_import(&score)?;
        Ok(score)
    }

    fn refresh(&mut self, app: &App) {
        self.warning = None;
        self.preview = None;
        match self.score(app, Some(self.focus)) {
            Ok(mut score) => {
                // Only the first page is shown. Bound engraving work on orchestral files.
                score.master_bars.truncate(32);
                score.tracks[0].bars.truncate(32);
                // Use the editor’s bend and whammy marks. Pitched parts can preview
                // before the user maps them to an editable instrument.
                if tracks::editable(&score.tracks[0]) {
                    match Document::new(score) {
                        Ok(doc) => self.preview = doc.print_layout().pages.into_iter().next(),
                        Err(e) => self.warning = Some(e),
                    }
                    return;
                }
                let opts = cecilia_engrave::Options {
                    sp: 5.,
                    every_bar_number: true,
                    page_numbers: false,
                    ..Default::default()
                }
                .for_page(&score.page);
                self.preview = engrave(&score, 0, &opts).pages.into_iter().next();
            }
            Err(e) => self.warning = Some(e),
        }
    }

    pub fn commit(&self, app: &mut App) -> Result<Option<Document>, String> {
        if !self.file.parts.iter().any(|p| p.enabled) {
            return Err("Select at least one track".into());
        }
        let mut score = self.score(app, None)?;
        let old = &app.doc.score;
        let base = if self.current { old.tracks.len() } else { 0 };
        if base + score.tracks.len() > 128
            || (base + score.tracks.len()) * score.master_bars.len() > 128000
        {
            return Err("Too many bars or tracks".into());
        }
        let mut used = [false; 16];
        used[9] = true;
        for t in old.tracks.iter().take(base) {
            for c in [t.midi.channel, t.midi.effect_channel] {
                if let Some(slot) = used.get_mut(c as usize) {
                    *slot = true;
                }
            }
        }
        for (i, t) in score.tracks.iter_mut().enumerate() {
            t.color = tracks::palette_color(base + i);
            if t.is_percussion() {
                continue;
            }
            let channel = if !used[t.midi.channel as usize] {
                t.midi.channel as usize
            } else {
                used.iter()
                    .position(|&u| !u)
                    .ok_or("No free MIDI channels")?
            };
            used[channel] = true;
            t.midi.channel = channel as u8;
            t.midi.effect_channel = channel as u8;
        }
        if !score.tracks.iter().any(tracks::editable) {
            return Err("Choose a guitar, bass or drum kit to import.".into());
        }
        let doc = Document::new(score)?;
        if !self.current {
            return Ok(Some(doc));
        }
        let mut changes = vec![];
        let count = old.master_bars.len();
        if doc.score.master_bars.len() > count {
            let from = app.selected.ok_or("Select a beat first")?;
            let edit =
                app.doc
                    .insert_blank_bars(from, count, doc.score.master_bars.len() - count)?;
            changes.push(Change::Bar(Box::new(edit)));
        }
        // All validation precedes the first edit. Undo removes the new parts before the bars.
        let mut focus = app.doc.track;
        for (i, t) in doc.score.tracks.into_iter().enumerate() {
            if tracks::editable(&t) {
                focus = base + i;
            }
            changes.push(tracks::Splice::insertion(base + i, t, focus, app.bar()));
        }
        app.edit(Change::Import(changes));
        Ok(None)
    }
}
