//! Keep imported originals and detached recovery copies out of the overwrite path.
use super::Document;
use crate::App;
use cecilia_core::Score;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

const LIMIT: u64 = 256 << 20;
pub(crate) fn read(path: &Path) -> Result<Vec<u8>, String> {
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("Choose a regular score file".into());
    }
    let large = "Score exceeds 256 MiB";
    if meta.len() > LIMIT {
        return Err(large.into());
    }
    let mut data = Vec::with_capacity(meta.len() as usize);
    file.take(LIMIT + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() as u64 > LIMIT {
        return Err(large.into());
    }
    Ok(data)
}

pub(crate) fn validate(score: &Score) -> Result<(), String> {
    let bars = score.master_bars.len();
    if bars == 0 || bars > 10000 || score.tracks.len() > 128 || bars * score.tracks.len() > 128000 {
        return Err("Too many bars or tracks".into());
    }
    if score.tempo == 0
        || score.master_bars.iter().any(|m| {
            m.time_signature.denominator == 0
                || m.time_signature.numerator == 0
                || m.tempo_changes
                    .iter()
                    .any(|c| !c.bpm.is_finite() || c.bpm <= 0.)
        })
    {
        return Err("Invalid meter or tempo".into());
    }
    for t in &score.tracks {
        if t.bars.len() != bars || t.bars.iter().any(|b| b.voices.len() > 4) {
            return Err("Invalid bar or voice count".into());
        }
        if crate::tracks::editable(t)
            && !t.is_percussion()
            && t.bars
                .iter()
                .flat_map(|b| &b.voices)
                .flat_map(|v| &v.beats)
                .flat_map(|b| &b.notes)
                .any(|n| usize::from(n.string) >= t.strings.len())
        {
            return Err("String number out of range".into());
        }
    }
    Ok(())
}

pub(super) struct Source {
    path: PathBuf,
    hash: blake3::Hash,
    backup: Option<PathBuf>,
}

impl Source {
    pub(super) fn opened(path: &Path, data: &[u8], score: &Score) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        // The writer targets GP7. Never downgrade a GP8 document in place.
        if !matches!(ext.as_str(), "gp" | "gp5" | "gpx")
            || (ext == "gpx" && !data.starts_with(b"BCFZ") && !data.starts_with(b"BCFS"))
            || (ext == "gp"
                && score
                    .extras
                    .get("gpif.version")
                    .is_none_or(|v| v.split('.').next() != Some("7")))
            || (ext == "gp5" && !data.starts_with(b"\x18FICHIER GUITAR PRO v5"))
        {
            return None;
        }
        Some(Self {
            path: path.to_owned(),
            hash: blake3::hash(data),
            backup: None,
        })
    }
    fn check(&self) -> Result<Vec<u8>, String> {
        let meta = fs::symlink_metadata(&self.path)
            .map_err(|e| format!("Source unavailable. Save as · {e}"))?;
        if !meta.is_file() || meta.permissions().readonly() {
            return Err("Use Save As for links or read-only files".into());
        }
        let bytes = read(&self.path)?;
        if blake3::hash(&bytes) != self.hash {
            return Err("File changed externally. Use Save As to keep both versions".into());
        }
        Ok(bytes)
    }
    fn replace(&mut self, bytes: &[u8]) -> Result<(), String> {
        let original = self.check()?;
        let parent = self.path.parent().ok_or("Invalid path")?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        tmp.write_all(bytes)
            .and_then(|_| tmp.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        // Preserve the exact archive, including GP data the editor cannot interpret.
        if self.backup.is_none() {
            let mut name = self.path.as_os_str().to_owned();
            name.push(".bak");
            let mut backup = PathBuf::from(name);
            if backup.try_exists().map_err(|e| e.to_string())? {
                let name = self
                    .path
                    .file_name()
                    .ok_or("Invalid file name")?
                    .to_string_lossy();
                backup = parent.join(format!("{name}.{}.bak", &self.hash.to_hex()[..16]));
            }
            if !backup.exists() {
                Document::write_copy(&backup, &original)?
            } else if read(&backup)? != original {
                return Err("Backup conflict. Use Save As".into());
            }
            self.backup = Some(backup);
        }
        drop(original);
        self.check()?;
        tmp.persist(&self.path).map_err(|e| e.error.to_string())?;
        self.hash = blake3::hash(bytes);
        Ok(())
    }
}

// MusicXML pads voices with rests. Compare sounding events, including their offsets,
// so a writer that trims a crowded bar cannot silently delete or shorten notes.
fn musicxml_events(track: &cecilia_core::Track) -> impl Iterator<Item = impl PartialEq> {
    track.bars.iter().enumerate().flat_map(move |(bar, b)| {
        b.voices.iter().enumerate().flat_map(move |(voice, v)| {
            let mut tick = 0u64;
            v.beats
                .iter()
                .filter(|beat| !beat.empty)
                .flat_map(move |beat| {
                    let start = tick;
                    tick += u64::from(beat.ticks());
                    beat.notes.iter().map(move |note| {
                        let string =
                            (track.kind == cecilia_core::TrackKind::Fretted).then_some(note.string);
                        (
                            bar,
                            voice,
                            start,
                            beat.ticks(),
                            beat.effects.grace,
                            string,
                            track.pitch_of(note),
                        )
                    })
                })
        })
    })
}

impl Document {
    pub fn export_midi(&self, path: &Path) -> Result<(), String> {
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("mid") || ext.eq_ignore_ascii_case("midi"))
        {
            return Err("Choose a MIDI file".into());
        }
        if cecilia_formats::time_signatures_lost(&self.score, "mid") > 0 {
            return Err("MIDI cannot preserve this time signature".into());
        }
        if self.sequence.perf.tracks.iter().all(|t| t.muted) {
            return Err("Unmute at least one track first".into());
        }
        let bytes = std::panic::catch_unwind(|| {
            // Practice tempo is local to the transport. Keep the score's tempo map in the file.
            let sequence = if self.fixed_bpm.is_some() {
                super::playback_sequence(self, false, None)
            } else {
                self.sequence.clone()
            };
            cecilia_formats::midi::write_performance(&self.score, &sequence.perf)
        })
        .map_err(|_| "MIDI export failed")?
        .map_err(|e| match e {
            cecilia_formats::Error::Unsupported(reason) if reason == "MIDI channels" => {
                "Not enough MIDI channels. Mute some tracks and export in groups."
            }
            cecilia_formats::Error::Unsupported(reason) if reason == "MIDI tempo" => {
                "Tempo outside the MIDI range"
            }
            _ => "MIDI export failed",
        })?;
        Self::write_copy(path, &bytes)
    }

    pub fn export_musicxml(&self, path: &Path) -> Result<(), String> {
        use cecilia_formats::{musicxml, write_bytes};
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !crate::MUSICXML.contains(&ext.as_str()) {
            return Err("Choose a MusicXML or MXL file".into());
        }
        let bytes =
            std::panic::catch_unwind(|| {
                let bytes = write_bytes(&self.score, &ext).map_err(|e| e.to_string())?;
                let check = if ext == "mxl" {
                    musicxml::read_mxl(&bytes)
                } else {
                    musicxml::read_musicxml(&bytes)
                }
                .map_err(|e| e.to_string())?;
                validate(&check)?;
                if check.master_bars.len() != self.score.master_bars.len()
                    || check.tracks.len() != self.score.tracks.len()
                    || self.score.tracks.iter().zip(&check.tracks).any(|(a, b)| {
                        a.kind != b.kind || !musicxml_events(a).eq(musicxml_events(b))
                    })
                {
                    return Err(
                        "MusicXML export canceled because notes or timing changed on verification"
                            .to_string(),
                    );
                }
                Ok(bytes)
            })
            .map_err(|_| "MusicXML export failed")??;
        Self::write_copy(path, &bytes)
    }

    pub(crate) fn can_update(&self) -> bool {
        self.source.is_some()
    }
    pub(crate) fn source_path(&self) -> Option<&Path> {
        self.source.as_ref().map(|s| s.path.as_path())
    }
    pub(crate) fn filename(&self) -> Option<&str> {
        self.source_path()?.file_name()?.to_str()
    }
}
impl App {
    pub(crate) fn save_to(&mut self, new: Option<&Path>) -> Result<(), String> {
        let path = new
            .or_else(|| self.doc.source.as_ref().map(|s| s.path.as_path()))
            .ok_or("Use Save As")?;
        let bytes = self.doc.encoded(path)?;
        if bytes.len() as u64 > LIMIT {
            return Err("Export exceeds 256 MiB. Save canceled".into());
        }
        if let Some(path) = new {
            Document::write_copy(path, &bytes)?;
            self.doc.source = Some(Source {
                path: path.to_owned(),
                hash: blake3::hash(&bytes),
                backup: None,
            });
        } else {
            self.doc
                .source
                .as_mut()
                .ok_or("Save as a new file")?
                .replace(&bytes)?;
        }
        self.saved = Some(self.history.len());
        self.pending = None;
        self.mixing = None;
        self.clear_draft();
        Ok(())
    }
}
