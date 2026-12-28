//! The score owns the embedded bytes and sync points. Decoded audio and mix are per tab.
use crate::{App, Change, practice};
use cecilia_audio::{AudioClip, SYNC_RATE};
use cecilia_core::{AudioSync, SyncPoint};
use std::sync::{Arc, OnceLock};

#[derive(Debug, Clone, Copy)]
pub enum Action {
    Toggle,
    Zoom(f32),
    Remove,
    Mute,
    Solo,
    Volume(u8),
    Pan(i8),
    Padding(i64),
    Sync(usize, Option<f64>),
    Reset,
}

pub struct Recording {
    pub clip: Arc<AudioClip>,
    pub peaks: Vec<(f32, f32)>,
    device: OnceLock<Arc<AudioClip>>,
}

impl Recording {
    fn decode(sync: &AudioSync) -> Result<Arc<Self>, String> {
        let data = sync
            .embedded
            .as_ref()
            .ok_or("No embedded audio. Choose a local audio file")?;
        let ext = sync
            .file
            .as_deref()
            .and_then(|s| s.rsplit_once('.'))
            .map(|(_, e)| e);
        let clip = AudioClip::decode(data.as_ref().clone(), ext)
            .map_err(|e| format!("Audio decoding failed · {e}"))?;
        if !(8000..=192000).contains(&clip.rate) || clip.samples.iter().any(|x| !x.is_finite()) {
            return Err("Invalid audio samples or rate".into());
        }
        Ok(Arc::new(Self {
            peaks: clip.peaks(200),
            clip: Arc::new(clip),
            device: OnceLock::new(),
        }))
    }

    pub fn at_rate(&self, rate: u32) -> Arc<AudioClip> {
        if self.clip.rate == rate {
            return self.clip.clone();
        }
        let cached = self
            .device
            .get_or_init(|| Arc::new(self.clip.resampled(rate)));
        if cached.rate == rate {
            cached.clone()
        } else {
            Arc::new(self.clip.resampled(rate))
        }
    }
}

pub fn check_asset(path: &str) -> Result<(), String> {
    // The GP writer puts this name into a ZIP entry and XML CDATA verbatim.
    let name = path
        .strip_prefix("Content/Assets/")
        .ok_or("Invalid embedded audio path")?;
    if matches!(name, "" | "." | "..")
        || name.contains(['/', '\\', ':'])
        || name.contains("]]>")
        || name.chars().any(char::is_control)
    {
        return Err("Rename the audio file to remove unsupported characters".into());
    }
    Ok(())
}

#[derive(Clone)]
pub struct Import {
    sync: AudioSync,
    recording: Arc<Recording>,
}

impl std::fmt::Debug for Import {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Import").field(&self.sync.file).finish()
    }
}

pub const FORMATS: &[&str] = &["mp3", "m4a", "aac", "flac", "wav", "ogg"];

impl Import {
    pub fn load(path: &std::path::Path) -> Result<Self, String> {
        use std::io::Read;
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("Invalid audio name")?;
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        const MAX: u64 = 128 << 20;
        if !file.metadata().is_ok_and(|m| m.is_file() && m.len() <= MAX) {
            return Err("Choose a local file up to 128 MiB".into());
        }
        let mut bytes = Vec::new();
        file.take(MAX + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX {
            return Err("Audio exceeds 128 MiB".into());
        }
        Self::decode(name, bytes)
    }

    pub fn decode(name: &str, bytes: Vec<u8>) -> Result<Self, String> {
        let asset = format!("Content/Assets/{name}");
        check_asset(&asset)?;
        let sync = AudioSync {
            file: Some(asset),
            embedded: Some(Arc::new(bytes)),
            ..Default::default()
        };
        let recording = Recording::decode(&sync)?;
        Ok(Self { sync, recording })
    }
}

pub struct Panel {
    pub visible: bool,
    pub zoom: f32,
    pub recording: Option<Arc<Recording>>,
    pub mute: bool,
    pub solo: bool,
    pub volume: u8,
    pub pan: i8,
}

impl Panel {
    pub fn height(&self, mixer: bool) -> f32 {
        if self.visible {
            96.
        } else if mixer && self.recording.is_some() {
            26.
        } else {
            0.
        }
    }
    pub fn open(sync: Option<&AudioSync>) -> (Self, String) {
        let (recording, status) = match sync.map(Recording::decode).transpose() {
            Ok(r) => (r, String::new()),
            Err(e) => (None, e),
        };
        (
            Self {
                visible: sync.is_some(),
                zoom: 0.,
                recording,
                mute: false,
                solo: false,
                volume: 100,
                pan: 0,
            },
            status,
        )
    }
}

pub struct Edit {
    sync: Option<AudioSync>,
    recording: Option<Arc<Recording>>,
}

impl Edit {
    pub fn exchange(&mut self, app: &mut App) {
        app.pause();
        let tick = app.doc.sequence.tick_at_time(app.position);
        std::mem::swap(&mut self.sync, &mut app.doc.score.audio);
        std::mem::swap(&mut self.recording, &mut app.backing.recording);
        if app.doc.score.audio.is_some() && app.doc.fixed_bpm.is_some() {
            app.practice.mode = practice::Mode::Original;
            app.doc.fixed_bpm = None;
            app.speed = 100;
        }
        app.backing.visible = app.doc.score.audio.is_some();
        if let Some(p) = &app.player {
            p.set_audio(None);
        }
        app.doc.rebuild();
        app.position = app.doc.sequence.time_at_tick(tick);
        app.cache.get_mut().clear();
        app.follow();
    }
}

impl App {
    pub fn attach(&mut self, import: Import) {
        self.edit(Change::Backing(Box::new(Edit {
            sync: Some(import.sync),
            recording: Some(import.recording),
        })));
    }

    pub fn backing_action(&mut self, action: Action) {
        use Action::*;
        let b = &mut self.backing;
        match action {
            Toggle => b.visible ^= true,
            Zoom(step) => {
                b.zoom = (b.zoom + step).clamp(0., 5.);
                return;
            }
            Mute => {
                b.mute ^= true;
                b.solo = false;
            }
            Solo => {
                b.solo ^= true;
                b.mute = false;
            }
            Volume(v) => b.volume = v.min(150),
            Pan(v) => b.pan = v.clamp(-100, 100),
            Remove => {
                if self.doc.score.audio.is_some() {
                    self.edit(Change::Backing(Box::new(Edit {
                        sync: None,
                        recording: None,
                    })));
                }
                return;
            }
            Padding(_) | Sync(..) | Reset => {
                if let Err(e) = self.align_recording(action) {
                    self.status = e.into();
                }
                return;
            }
        }
        if let Some(player) = &self.player {
            player.set_mix(self.master_mix());
        }
    }

    fn align_recording(&mut self, action: Action) -> Result<(), &'static str> {
        let mut audio = self.doc.score.audio.clone().ok_or("Add audio first")?;
        let recording = self.backing.recording.clone().ok_or("Audio unavailable")?;
        let seq = &self.doc.sequence;
        let origin = seq.audio_start.unwrap_or(0.);
        match action {
            Action::Padding(frames) => {
                let start = origin + (audio.frame_padding as f64 - frames as f64) / SYNC_RATE;
                if start >= recording.clip.duration() || -start >= seq.duration {
                    return Err("Audio must overlap the score");
                }
                if audio.frame_padding == frames {
                    return Ok(());
                }
                audio.frame_padding = frames;
            }
            Action::Reset => {
                if audio.points.is_empty() {
                    return Ok(());
                }
                audio.points.clear();
            }
            Action::Sync(index, at) => {
                let bars = seq.bars();
                let bar = bars.get(index).ok_or("No such bar")?;
                if index == 0 {
                    return Err("Hold ⌘ and drag the waveform to align the first beat");
                }
                let occurrence = bars[..index].iter().filter(|b| b.bar == bar.bar).count() as u32;
                let points = &mut audio.points;
                points.retain(|p| (p.bar, p.occurrence) != (bar.bar, occurrence));
                if let Some(t) = at {
                    if !t.is_finite()
                        || t <= 0.
                        || t + origin < 0.
                        || t + origin >= recording.clip.duration()
                    {
                        return Err("Sync point outside audio");
                    }
                    let frame = |s: f64| {
                        ((s + origin) * SYNC_RATE + audio.frame_padding as f64).round() as i64
                    };
                    if points.is_empty() {
                        points.push(SyncPoint {
                            bar: bars[0].bar,
                            occurrence: 0,
                            frame: frame(0.),
                            tempo: seq.bpm_at(0),
                        });
                    }
                    let prev = seq
                        .anchors
                        .iter()
                        .rev()
                        .find(|p| p.0 < bar.start)
                        .map_or(0., |p| p.1);
                    let next = seq
                        .anchors
                        .iter()
                        .find(|p| p.0 > bar.start)
                        .map_or(f64::INFINITY, |p| p.1);
                    if t <= prev + 0.05 || t >= next - 0.05 {
                        return Err("Cannot cross adjacent sync points");
                    }
                    let i = seq.perf.tempo.partition_point(|p| p.tick <= bar.start);
                    points.push(SyncPoint {
                        bar: bar.bar,
                        occurrence,
                        frame: frame(t),
                        tempo: seq.perf.tempo[i - 1].bpm,
                    });
                    points.sort_by_key(|p| p.frame);
                } else if points.len() == 1
                    && points[0].bar == bars[0].bar
                    && points[0].occurrence == 0
                    && points[0].frame == 0
                {
                    points.clear();
                }
                if points == &self.doc.score.audio.as_ref().unwrap().points {
                    return Ok(());
                }
            }
            _ => unreachable!(),
        }
        self.edit(Change::Backing(Box::new(Edit {
            sync: Some(audio),
            recording: Some(recording),
        })));
        Ok(())
    }
}
