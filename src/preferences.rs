use crate::{
    App, Studio,
    appearance::{DEFAULT_THEME, Scheme},
    document::ScoreView,
    preview::Mode,
};
use std::{io, path::PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Page {
    Appearance,
    General,
    Score,
    Sound,
}

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub language: crate::locale::Language,
    #[serde(with = "crate::appearance")]
    pub theme: Scheme,
    pub home: bool,
    pub autosave_seconds: u64,
    pub fret_ms: u64,
    pub smooth_zoom: bool,
    pub reverse_duration: bool,
    pub view: ScoreView,
    pub zoom: u16,
    pub panels: [bool; 3],
    pub bar_errors: bool,
    pub monitor: Mode,
    pub metronome: bool,
    pub visual: bool,
    pub volume: u8,
    pub count: u8,
}

impl Default for Preferences {
    fn default() -> Self {
        let practice = crate::practice::Settings::default();
        Self {
            theme: DEFAULT_THEME,
            language: Default::default(),
            home: false,
            autosave_seconds: 30,
            fret_ms: 800,
            smooth_zoom: true,
            reverse_duration: false,
            view: ScoreView::Page,
            zoom: 100,
            panels: [true; 3],
            bar_errors: true,
            monitor: Mode::default(),
            metronome: practice.metronome,
            visual: practice.visual,
            volume: practice.volume,
            count: practice.count,
        }
    }
}

impl Preferences {
    pub const INTERVALS: [u64; 3] = [10, 15, 30];
    pub const FRET_TIMES: [u64; 5] = [400, 600, 800, 1000, 1200];
    pub const ZOOMS: [u16; 9] = [50, 60, 75, 90, 100, 110, 125, 150, 200];

    pub fn reset(self, page: Page) -> Self {
        let d = Self::default();
        match page {
            Page::Appearance => Self {
                theme: d.theme,
                ..self
            },
            Page::General => Self {
                home: d.home,
                autosave_seconds: d.autosave_seconds,
                fret_ms: d.fret_ms,
                smooth_zoom: d.smooth_zoom,
                reverse_duration: d.reverse_duration,
                ..self
            },
            Page::Score => Self {
                view: d.view,
                zoom: d.zoom,
                panels: d.panels,
                bar_errors: d.bar_errors,
                ..self
            },
            Page::Sound => Self {
                monitor: d.monitor,
                metronome: d.metronome,
                visual: d.visual,
                volume: d.volume,
                count: d.count,
                ..self
            },
        }
    }

    fn validate(&mut self) {
        let defaults = Self::default();
        if !Self::INTERVALS.contains(&self.autosave_seconds) {
            self.autosave_seconds = defaults.autosave_seconds;
        }
        if !Self::FRET_TIMES.contains(&self.fret_ms) {
            self.fret_ms = defaults.fret_ms;
        }
        if !Self::ZOOMS.contains(&self.zoom) {
            self.zoom = defaults.zoom;
        }
        if self.count > 4 {
            self.count = defaults.count;
        }
        if self.volume > 100 {
            self.volume = defaults.volume;
        }
    }

    // Per-tab controls may diverge once editing begins. Only initialize a fresh tab.
    pub fn initialize(&self, app: &mut App) {
        app.fret_ms = self.fret_ms;
        app.language = self.language;
        app.panels = self.panels;
        app.bar_errors = self.bar_errors;
        app.monitor_mode = self.monitor;
        app.practice.metronome = self.metronome;
        app.practice.visual = self.visual;
        app.practice.count = self.count;
        app.last_count = self.count.max(1);
        app.practice.volume = self.volume;
        app.doc.zoom = self.zoom;
        app.doc.view = self.view;
        if !self.view.paged() {
            app.relayout();
        }
    }
}

impl Studio {
    pub fn load_preferences(&mut self, path: PathBuf) {
        let mut prefs: Preferences = match std::fs::read(&path) {
            Ok(data) => serde_json::from_slice(&data).unwrap_or_default(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let id = std::fs::read_to_string(path.with_file_name("theme")).unwrap_or_default();
                Preferences {
                    theme: crate::appearance::lookup(id.trim()),
                    ..Default::default()
                }
            }
            Err(_) => Preferences::default(),
        };
        prefs.validate();
        self.preferences = prefs;
        self.preferences_path = Some(path);
        for app in &mut self.tabs {
            prefs.initialize(app);
        }
        // Recovered documents and recovery warnings must stay visible on startup.
        if prefs.home && self.tabs.iter().all(|a| !a.dirty() && a.status.is_empty()) {
            self.home = Some(String::new());
        }
    }

    pub fn save_preferences(&self) -> io::Result<()> {
        let path = self
            .preferences_path
            .as_deref()
            .ok_or_else(|| io::Error::other("Settings folder not found"))?;
        save_json(path, &self.preferences)
    }
}

pub(crate) fn save_json(path: &std::path::Path, value: &impl serde::Serialize) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("Invalid settings path"))?;
    std::fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&mut file, value)?;
    file.persist(path)?;
    Ok(())
}
