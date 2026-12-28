//! A private draft has no overwrite target. Keep its file locked while its tab is open.
use super::{Document, stylesheet::Sheet};
use crate::{
    App, Msg, Studio,
    lyrics::Verses,
    tempo::{At, Style},
};
use cecilia_core::Score;
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(serde::Serialize, serde::Deserialize)]
struct Snapshot {
    score: Score,
    verses: Verses,
    styles: Vec<(At, Style)>,
    sheet: Sheet,
    manual: std::collections::BTreeSet<usize>,
    audio: bool,
}
#[derive(Default)]
struct Slot {
    file: Option<(PathBuf, File)>,
    retired: bool,
    written: Option<u64>,
}
#[derive(Default)]
pub(crate) struct Draft(Arc<Mutex<Slot>>);

pub(crate) struct Checkpoint {
    slot: Arc<Mutex<Slot>>,
    dir: PathBuf,
    revision: u64,
    data: Snapshot,
}

impl Checkpoint {
    pub(crate) fn run(self) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(&self.dir)?;
        let mut archive = ZipWriter::new(tmp.as_file_mut());
        archive.start_file(
            "score.json",
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
        )?;
        serde_json::to_writer(&mut archive, &self.data)?;
        if let Some(audio) = self
            .data
            .score
            .audio
            .as_ref()
            .and_then(|a| a.embedded.as_ref())
        {
            archive.start_file(
                "audio",
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
            )?;
            archive.write_all(audio)?;
        }
        let file = archive.finish()?;
        file.sync_all()?;
        file.try_lock()?;
        let mut slot = self.slot.lock().map_err(|_| "Cannot lock draft")?;
        // A background write can finish after Save or Discard. Never resurrect its old tab.
        if slot.retired {
            return Ok(());
        }
        let (path, file) = if let Some((path, _)) = &slot.file {
            (path.clone(), tmp.persist(path)?)
        } else {
            let path = tmp.path().with_extension("ogpr");
            let file = tmp.persist_noclobber(&path)?;
            (path, file)
        };
        slot.file = Some((path, file));
        slot.written = Some(self.revision);
        Ok(())
    }
}

impl App {
    pub(crate) fn checkpoint(&self, dir: &Path) -> Option<Checkpoint> {
        // History length alone misses coalesced mixer drags and two-digit frets.
        if !self.dirty()
            || self
                .draft
                .0
                .lock()
                .is_ok_and(|s| s.written == Some(self.revision))
        {
            return None;
        }
        let d = &self.doc;
        Some(Checkpoint {
            slot: self.draft.0.clone(),
            revision: self.revision,
            dir: dir.to_owned(),
            data: Snapshot {
                score: d.score.clone(),
                verses: d.verses.clone(),
                sheet: d.stylesheet.clone(),
                styles: d
                    .tempo_styles
                    .iter()
                    .map(|(&k, v)| (k, v.clone()))
                    .collect(),
                manual: d.manual_lyrics.clone(),
                audio: d.score.audio.as_ref().is_some_and(|a| a.embedded.is_some()),
            },
        })
    }

    pub(crate) fn clear_draft(&mut self) {
        let draft = std::mem::take(&mut self.draft);
        let mut s = draft.0.lock().unwrap_or_else(|e| e.into_inner());
        s.retired = true;
        if let Some((p, _file)) = s.file.take()
            && let Err(e) = fs::remove_file(p)
        {
            self.status = format!("Cannot remove recovery copy · {e}");
        }
    }

    fn recovered(path: PathBuf) -> Result<Option<Self>> {
        let file = File::open(&path)?;
        match file.try_lock() {
            Err(fs::TryLockError::WouldBlock) => return Ok(None),
            Err(fs::TryLockError::Error(e)) => return Err(e.into()),
            Ok(()) => {}
        }
        let mut archive = ZipArchive::new(&file)?;
        let mut json = Vec::new();
        archive
            .by_name("score.json")?
            .take((512 << 20) + 1)
            .read_to_end(&mut json)?;
        if json.len() > 512 << 20 {
            return Err("Recovery copy too large".into());
        }
        let mut data: Snapshot = serde_json::from_slice(&json)?;
        data.sheet.restore_text_styles(&mut data.score.page)?;
        if data.audio {
            let mut bytes = Vec::new();
            archive
                .by_name("audio")?
                .take((256 << 20) + 1)
                .read_to_end(&mut bytes)?;
            if bytes.len() > 256 << 20 {
                return Err("Recovered audio too large".into());
            }
            data.score
                .audio
                .as_mut()
                .ok_or("Missing audio information")?
                .embedded = Some(Arc::new(bytes));
        }
        drop(archive);
        let mut doc = Document::restore(
            data.score,
            data.verses,
            data.styles.into_iter().collect(),
            data.sheet,
        )?;
        doc.manual_lyrics = data.manual;
        let mut app = App::with_doc(doc);
        app.draft.0.lock().unwrap().file = Some((path, file));
        app.saved = None;
        app.status = "Score recovered. Save as a new file".into();
        Ok(Some(app))
    }
}

impl Studio {
    fn draft_dir() -> Option<PathBuf> {
        Some(
            dirs::data_local_dir()?
                .join("OpenGuitarPro")
                .join("Recovery"),
        )
    }
    pub(crate) fn launch() -> Self {
        let mut s = Self::new();
        if let Some(dir) = dirs::config_dir() {
            s.load_preferences(dir.join("OpenGuitarPro").join("preferences.json"));
        }
        // Recovery warnings need the saved language before any draft is opened.
        if let Some(dir) = Self::draft_dir() {
            s.restore_drafts(&dir);
        }
        for p in std::env::args_os()
            .skip(1)
            .map(PathBuf::from)
            .filter(|p| p.is_file())
        {
            let _ = s.update(Msg::OpenPath(p));
        }
        s
    }
    pub(crate) fn restore_drafts(&mut self, dir: &Path) {
        let entries = match fs::read_dir(dir) {
            Ok(e) => e,
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound {
                    self.home = None;
                    self.tabs[0].status = format!("Cannot read recovery folder · {e}")
                }
                return;
            }
        };
        let mut failures = 0;
        for entry in entries {
            let Ok(entry) = entry else {
                failures += 1;
                continue;
            };
            let p = entry.path();
            if p.extension().is_none_or(|x| x != "ogpr")
                || !entry.file_type().is_ok_and(|t| t.is_file())
            {
                continue;
            }
            match std::panic::catch_unwind(|| App::recovered(p)) {
                Ok(Ok(Some(mut app))) => {
                    self.home = None;
                    self.preferences.initialize(&mut app);
                    if !self.tabs[0].dirty() {
                        self.tabs.clear()
                    }
                    self.tabs.push(app);
                }
                Ok(Ok(None)) => {}
                _ => failures += 1,
            }
        }
        if failures > 0 {
            self.home = None;
            self.tabs[0].status = self.preferences.language.format(
                "{failures} drafts could not be restored and remain in {}",
                &[
                    format_args!("{failures}"),
                    format_args!("{}", dir.display()),
                ],
            )
        }
    }
    pub(crate) fn autosave(&mut self) -> iced::Task<Msg> {
        if self.saving_drafts {
            return iced::Task::none();
        }
        let Some(dir) = Self::draft_dir() else {
            self.tabs[self.active].status = "Draft folder unavailable. Save manually".into();
            return iced::Task::none();
        };
        let jobs: Vec<_> = self
            .tabs
            .iter()
            .filter_map(|a| a.checkpoint(&dir))
            .collect();
        if jobs.is_empty() {
            return iced::Task::none();
        }
        self.saving_drafts = true;
        iced::Task::perform(
            async move {
                let mut error = None;
                for job in jobs {
                    if let Err(e) = job.run() {
                        error = Some(e.to_string());
                    }
                }
                error
            },
            Msg::DraftsSaved,
        )
    }
}
