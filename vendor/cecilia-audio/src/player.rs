//! Real-time playback: a [`Renderer`] driven by the audio device callback, controlled from the
//! UI thread through a [`Player`].
//!
//! The clock is a position in the score's audio timeline (seconds). MIDI events, the audio
//! track, metronome clicks and loops are all scheduled on it; `speed` scales how fast it runs,
//! with the audio time-stretched (signalsmith) so its pitch is kept.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::Error;
use crate::clip::AudioClip;
use crate::sequence::{MidiEvent, Sequence};
use crate::synth::{PluckSynth, SoundFontSynth, Synth};
use cecilia_core::Equalizer;

const BLOCK: usize = 64;

/// Levels of the mixer's sources (0.0..=1.5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mix {
    pub midi: f32,
    pub audio: f32,
    pub audio_pan: f32,
    pub metronome: f32,
    /// Scales the whole output.
    pub master: f32,
    /// Stereo balance, -1 is left and +1 is right.
    pub balance: f32,
}

impl Default for Mix {
    fn default() -> Self {
        Self {
            midi: 1.0,
            audio: 1.0,
            audio_pan: 0.,
            metronome: 0.7,
            master: 1.0,
            balance: 0.,
        }
    }
}

/// Speed trainer: each completed loop raises the speed by `step` until `target`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Trainer {
    pub step: f64,
    pub target: f64,
}

/// Beat duration in score seconds, before the relative speed is applied.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CountIn {
    pub beats_per_bar: u8,
    pub bars: u8,
    pub beat_seconds: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Practice {
    pub trainer: Option<Trainer>,
    pub repetitions: u16,
    pub count_in: Option<CountIn>,
    pub loop_count: Option<CountIn>,
}

struct Countdown {
    plan: CountIn,
    remaining: u16,
    frames: f64,
}

#[derive(Default)]
struct Levels {
    base: Vec<[f32; 2]>,
    current: Vec<[f32; 2]>,
}

impl Levels {
    // Allocate both tables before sending Load. Every block starts from unmodulated levels.
    fn new(base: Vec<[f32; 2]>) -> Self {
        Self {
            current: base.clone(),
            base,
        }
    }
    fn automate(&mut self, seq: &Sequence, time: f64) -> [f32; 2] {
        let perf = &seq.perf;
        if perf.track_mix.is_empty() && perf.master_mix.is_empty() {
            return [1.; 2];
        }
        let at = seq.written_position(time);
        for (i, curve) in &perf.track_mix {
            if let Some(gains) = self.current.get_mut(*i) {
                *gains = curve.gains(at, self.base[*i]);
            }
        }
        let volume =
            cecilia_core::MixPoint::sample(&perf.master_mix.volume, at).unwrap_or(100.) / 100.;
        let pan = cecilia_core::MixPoint::sample(&perf.master_mix.pan, at).unwrap_or(0.) / 100.;
        [volume * (1. - pan.max(0.)), volume * (1. + pan.min(0.))]
    }
}

/// Values the audio thread is done with, dropped elsewhere (freeing a big clip would glitch).
#[allow(dead_code)] // held only to be dropped on the reaper thread
enum Trash {
    Seq(Arc<Sequence>, Levels, Vec<Equalizer>),
    Clip(Arc<AudioClip>),
}

/// Replaced sequences and clips the reaper can hold at once.
const REAPER_QUEUE: usize = 64;

enum Command {
    Load(Arc<Sequence>, Levels, Vec<Equalizer>),
    Equalizer(usize, Equalizer),
    Track(usize, [f32; 2]),
    Audio(Option<Arc<AudioClip>>),
    Play { id: u64, count_in: bool },
    Pause,
    Seek(f64),
    Speed(f64),
    Transpose(f32),
    Loop(Option<(f64, f64)>),
    Mix(Mix),
    Metronome(bool),
    Trainer(Option<Trainer>),
    Practice(Practice),
}

#[derive(Default)]
struct Shared {
    disconnected: AtomicBool,
    // Odd IDs are active. Only the matching callback can finish a newer play request.
    playback: AtomicU64,
    /// Playback position (seconds) as f64 bits.
    position: AtomicU64,
    speed: AtomicU64,
    pulse: AtomicU64,
    remaining: AtomicU64,
}

impl Shared {
    fn start_playback(&self) -> u64 {
        let next = |id: u64| id.wrapping_add(2) | 1;
        let previous = self
            .playback
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| Some(next(id)))
            .unwrap();
        next(previous)
    }

    fn pause(&self) {
        self.playback.fetch_and(!1, Ordering::Relaxed);
    }

    fn report_playback(&self, id: u64, playing: bool) {
        if !playing && self.playback.load(Ordering::Relaxed) == id && id != 0 {
            let _ =
                self.playback
                    .compare_exchange(id, id & !1, Ordering::Relaxed, Ordering::Relaxed);
        }
    }

    fn is_playing(&self) -> bool {
        self.playback.load(Ordering::Relaxed) & 1 != 0
    }
}

struct Click {
    phase: f32,
    freq: f32,
    gain: f32,
    remaining: usize,
}

/// Renders a sequence (and audio track) through a synth. Owned by the audio thread.
pub struct Renderer {
    seq: Arc<Sequence>,
    tracks: Levels,
    equalizers: Vec<Equalizer>,
    synth: Box<dyn Synth>,
    sample_rate: f64,
    time: f64,
    next_event: usize,
    resume: bool,
    next_beat: usize,
    playing: bool,
    speed: f64,
    transpose: f32,
    audio: Option<Arc<AudioClip>>,
    /// Read position in the audio clip (frames) while stretching.
    audio_pos: f64,
    /// Allocated up front (the audio callback must not allocate); used while `stretch_on`.
    stretch: signalsmith_stretch::Stretch,
    stretch_on: bool,
    stretch_input: Vec<f32>,
    loop_range: Option<(f64, f64)>,
    practice: Practice,
    passes: u16,
    pulse: u64,
    mix: Mix,
    metronome: bool,
    count_in: Option<Countdown>,
    clicks: Vec<Click>,
    /// Where replaced sequences and clips go to be freed off the audio thread.
    trash: Option<rtrb::Producer<Trash>>,
    left: [f32; BLOCK],
    right: [f32; BLOCK],
    audio_buf: [f32; BLOCK * 2],
}

impl Renderer {
    pub fn new(synth: Box<dyn Synth>, sample_rate: u32) -> Self {
        Self {
            seq: Arc::new(Sequence::default()),
            tracks: Levels::default(),
            equalizers: Vec::new(),
            synth,
            sample_rate: sample_rate as f64,
            time: 0.0,
            next_event: 0,
            resume: false,
            next_beat: 0,
            playing: false,
            speed: 1.0,
            transpose: 0.0,
            audio: None,
            audio_pos: 0.0,
            stretch: signalsmith_stretch::Stretch::preset_default(2, sample_rate),
            stretch_on: false,
            stretch_input: Vec::with_capacity(BLOCK * 3 * 2 + 16),
            loop_range: None,
            practice: Practice::default(),
            passes: 0,
            pulse: 0,
            mix: Mix::default(),
            metronome: false,
            count_in: None,
            clicks: Vec::with_capacity(64),
            trash: None,
            left: [0.0; BLOCK],
            right: [0.0; BLOCK],
            audio_buf: [0.0; BLOCK * 2],
        }
    }

    pub fn load(&mut self, seq: Arc<Sequence>) {
        let tracks = seq.perf.tracks.iter().map(|t| t.gains(1.)).collect();
        self.load_mixed(seq, tracks);
    }

    pub fn load_mixed(&mut self, seq: Arc<Sequence>, tracks: Vec<[f32; 2]>) {
        let eqs = seq.perf.tracks.iter().map(|t| t.equalizer).collect();
        self.load_settings(seq, Levels::new(tracks), eqs);
    }
    fn load_settings(&mut self, seq: Arc<Sequence>, tracks: Levels, eqs: Vec<Equalizer>) {
        let old = std::mem::replace(&mut self.seq, seq);
        let gains = std::mem::replace(&mut self.tracks, tracks);
        let old_eq = std::mem::replace(&mut self.equalizers, eqs);
        self.discard(Trash::Seq(old, gains, old_eq));
        self.reposition(self.time);
    }

    pub fn set_equalizer(&mut self, index: usize, eq: Equalizer) {
        if let Some(track) = self.equalizers.get_mut(index) {
            *track = eq;
        }
    }

    pub fn set_track(&mut self, index: usize, gains: [f32; 2]) {
        if let Some(track) = self.tracks.current.get_mut(index) {
            self.tracks.base[index] = gains;
            *track = gains;
        }
    }

    pub fn set_audio(&mut self, clip: Option<Arc<AudioClip>>) {
        let old = std::mem::replace(&mut self.audio, clip);
        if let Some(old) = old {
            self.discard(Trash::Clip(old));
        }
        self.reposition(self.time);
    }

    /// Frees replaced sequences and clips on a helper thread instead of the audio thread,
    /// through a wait-free queue (nothing on this path allocates or locks).
    fn with_reaper(mut self) -> Self {
        let (tx, mut rx) = rtrb::RingBuffer::<Trash>::new(REAPER_QUEUE);
        if std::thread::Builder::new()
            .name("cecilia-reaper".into())
            .spawn(move || {
                while !rx.is_abandoned() {
                    while rx.pop().is_ok() {}
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                while rx.pop().is_ok() {}
            })
            .is_ok()
        {
            self.trash = Some(tx);
        }
        self
    }

    /// Hands a replaced value to the reaper. Without one (or with its queue full, which needs
    /// more than [`REAPER_QUEUE`] swaps within a reaper sleep) the value is leaked rather than
    /// freed here: a leaked clip is better than a glitch.
    fn discard(&mut self, value: Trash) {
        match self.trash.as_mut() {
            Some(queue) => {
                if let Err(rtrb::PushError::Full(value)) = queue.push(value) {
                    std::mem::forget(value);
                }
            }
            None => std::mem::drop(value),
        }
    }

    fn end_time(&self) -> f64 {
        if self.seq.audio_start.is_some() {
            return self.seq.duration;
        }
        let audio_end = self.audio.as_ref().map_or(0.0, |a| a.duration());
        self.seq.duration.max(audio_end)
    }

    pub fn seek(&mut self, time: f64) {
        // A transport jump skips the count-in. Reloading a mix must preserve it.
        if self.count_in.take().is_some() {
            self.playing = true;
            self.clicks.clear();
        }
        self.reposition(time);
    }

    fn reposition(&mut self, time: f64) {
        self.synth.all_notes_off();
        let start = self
            .seq
            .events
            .first()
            .map_or(0.0, |e| e.time.min(0.0))
            .min(time);
        self.time = time.clamp(start, self.end_time().max(start));
        let idx = self.seq.event_index_at(self.time);
        // Re-send program/controller setup that precedes the seek point.
        for e in &self.seq.events[..idx] {
            if !matches!(
                e.event,
                MidiEvent::NoteOn { .. } | MidiEvent::NoteOff { .. }
            ) {
                self.synth.handle(e.event);
            }
        }
        self.next_event = idx;
        self.resume = true;
        self.next_beat = self.seq.beats.partition_point(|b| b.0 < self.time);
        self.audio_pos = (self.time + self.seq.audio_start.unwrap_or(0.)) * self.sample_rate;
        if self.stretch_on {
            self.stretch.reset();
        }
    }

    pub fn set_playing(&mut self, playing: bool, count_in: bool) {
        if self.playing && !playing {
            self.synth.all_notes_off();
            self.resume = true;
        }
        self.count_in = None;
        self.clicks.clear();
        self.passes = 0;
        if playing && self.time >= self.end_time() {
            self.seek(0.0);
        }
        if playing && count_in {
            if let Some(plan) = self.practice.count_in {
                self.begin_count(plan);
                return;
            }
            // Legacy callers may not supply the score meter.
            let beats = &self.seq.beats[self.next_beat.min(self.seq.beats.len())..];
            let beats = &beats[..beats.len().min(9)];
            let beat_len = beats
                .windows(2)
                .map(|w| w[1].0 - w[0].0)
                .find(|d| *d > 0.05)
                .unwrap_or(0.5);
            let per_bar = beats
                .iter()
                .skip(1)
                .position(|b| b.1)
                .map_or(4, |p| p + 1)
                .clamp(2, 12);
            self.begin_count(CountIn {
                beats_per_bar: per_bar as u8,
                bars: 1,
                beat_seconds: beat_len,
            });
            return;
        }
        self.playing = playing;
    }

    pub fn set_speed(&mut self, speed: f64) {
        self.speed = speed.clamp(0.1, 3.0);
        self.update_stretch();
    }

    pub fn set_transpose(&mut self, semitones: f32) {
        self.transpose = semitones.clamp(-24.0, 24.0);
        self.update_stretch();
    }

    fn update_stretch(&mut self) {
        let needed = (self.speed - 1.0).abs() > 1e-6 || self.transpose.abs() > 1e-6;
        if !needed {
            self.stretch_on = false;
            return;
        }
        if !self.stretch_on {
            // The audio read position is only tracked while stretching: pick up at the clock.
            self.stretch_on = true;
            self.audio_pos = (self.time + self.seq.audio_start.unwrap_or(0.)) * self.sample_rate;
            self.stretch.reset();
        }
        self.stretch
            .set_transpose_factor_semitones(self.transpose, None);
    }

    pub fn set_practice(&mut self, practice: Practice) {
        if self.practice.trainer != practice.trainer
            || self.practice.repetitions != practice.repetitions
        {
            self.passes = 0;
        }
        self.practice = practice;
    }

    pub fn remaining_beats(&self) -> u16 {
        self.count_in.as_ref().map_or(0, |c| c.remaining)
    }

    fn begin_count(&mut self, plan: CountIn) {
        self.playing = false;
        self.clicks.clear();
        let remaining = u16::from(plan.beats_per_bar.max(1)) * u16::from(plan.bars.max(1));
        self.count_in = Some(Countdown {
            plan,
            remaining,
            frames: 0.,
        });
    }

    pub fn time(&self) -> f64 {
        self.time
    }

    pub fn is_playing(&self) -> bool {
        self.playing || self.count_in.is_some()
    }

    fn beat(&mut self, downbeat: bool, audible: bool) {
        // The LCD follows the audio callback, including visual-only clicks at zero volume.
        self.pulse = (self.pulse & !1).wrapping_add(2) | u64::from(downbeat);
        if !audible || self.mix.metronome == 0. || self.clicks.len() == self.clicks.capacity() {
            return;
        }

        let gain = self.mix.metronome * if downbeat { 0.5 } else { 0.35 };
        self.clicks.push(Click {
            phase: 0.0,
            freq: if downbeat { 1760.0 } else { 1320.0 },
            gain,
            remaining: (self.sample_rate * 0.04) as usize,
        });
    }

    /// Audio track samples for the next block (interleaved into `audio_buf`).
    fn render_audio(&mut self, frames: usize) {
        let buf = &mut self.audio_buf[..frames * 2];
        buf.fill(0.0);
        let Some(clip) = self.audio.as_ref() else {
            return;
        };
        let total = clip.frames() as f64;
        match self.stretch_on.then_some(&mut self.stretch) {
            None => {
                let start =
                    ((self.time + self.seq.audio_start.unwrap_or(0.)) * self.sample_rate).round();
                for i in 0..frames {
                    let f = start + i as f64;
                    if f >= 0.0 && f < total {
                        let k = f as usize * 2;
                        buf[i * 2] = clip.samples[k];
                        buf[i * 2 + 1] = clip.samples[k + 1];
                    }
                }
            }
            Some(stretch) => {
                let next = self.audio_pos + frames as f64 * self.speed;
                let (a, b) = (self.audio_pos.floor() as i64, next.floor() as i64);
                self.stretch_input.clear();
                for f in a..b {
                    if f >= 0 && (f as f64) < total {
                        let k = f as usize * 2;
                        self.stretch_input.push(clip.samples[k]);
                        self.stretch_input.push(clip.samples[k + 1]);
                    } else {
                        self.stretch_input.extend_from_slice(&[0.0, 0.0]);
                    }
                }
                stretch.process(&self.stretch_input, &mut *buf);
                self.audio_pos = next;
            }
        }
    }

    fn count_frames(&mut self, frames: usize) -> usize {
        let Some(count) = &mut self.count_in else {
            return frames;
        };
        if count.frames < 0.5 {
            let down = count
                .remaining
                .is_multiple_of(u16::from(count.plan.beats_per_bar.max(1)));
            // Carry the sub-frame fraction across beats instead of rounding every beat.
            count.frames += (self.sample_rate * count.plan.beat_seconds / self.speed).max(1.);
            let n = frames.min(count.frames.round() as usize);
            self.beat(down, true);
            return n;
        }
        frames.min(count.frames.round() as usize)
    }

    /// Fills an interleaved buffer with `channels` channels.
    pub fn process(&mut self, mut out: &mut [f32], channels: usize) {
        let channels = channels.max(1);
        while out.len() >= channels {
            let mut frames = BLOCK.min(out.len() / channels);
            // Split the callback at the loop seam so neither pass loses its last samples.
            let stop = self
                .loop_range
                .map_or(self.end_time(), |(_, b)| b.min(self.end_time()));
            let remaining = ((stop - self.time) * self.sample_rate / self.speed).round() as usize;
            let at_boundary = self.playing && remaining <= frames;
            if at_boundary {
                frames = remaining.max(1);
            }
            frames = self.count_frames(frames);
            let (chunk, rest) = out.split_at_mut(frames * channels);
            out = rest;
            let dt = frames as f64 / self.sample_rate;
            let master = self.tracks.automate(&self.seq, self.time);
            if self.playing {
                let end = if at_boundary {
                    stop
                } else {
                    self.time + dt * self.speed
                };
                if std::mem::take(&mut self.resume) {
                    self.synth
                        .resume(&self.seq, self.time, &self.tracks.current);
                }
                while let Some(e) = self.seq.events.get(self.next_event) {
                    if e.time >= end {
                        break;
                    }
                    let note = e.note.and_then(|i| self.seq.perf.notes.get(i));
                    self.synth.handle_track(
                        e,
                        note.and_then(|n| n.slur),
                        note.and_then(|n| self.tracks.current.get(n.track).copied()),
                        note.map(|n| n.track),
                    );
                    self.next_event += 1;
                }
                while let Some(&(t, down)) = self.seq.beats.get(self.next_beat) {
                    if t >= end {
                        break;
                    }
                    self.beat(down, self.metronome);
                    self.next_beat += 1;
                }
                self.synth
                    .tune(&self.seq, self.time, end, &self.tracks.current);
                self.render_audio(frames);
                self.time = end;
            } else {
                self.audio_buf[..frames * 2].fill(0.0);
            }
            let (l, r) = (&mut self.left[..frames], &mut self.right[..frames]);
            if self.count_in.is_some() {
                l.fill(0.);
                r.fill(0.);
            } else {
                self.synth.render_equalized(l, r, &self.equalizers);
            }
            let midi = self.mix.midi;
            let audio_l = self.mix.audio * (1. - self.mix.audio_pan.clamp(0., 1.));
            let audio_r = self.mix.audio * (1. + self.mix.audio_pan.clamp(-1., 0.));
            let rate = self.sample_rate as f32;
            let pan = self.mix.balance.clamp(-1., 1.);
            let left = master[0] * self.mix.master * (1. - pan.max(0.));
            let right = master[1] * self.mix.master * (1. + pan.min(0.));
            for (i, frame) in chunk.chunks_mut(channels).enumerate() {
                let mut sl = l[i] * midi + self.audio_buf[i * 2] * audio_l;
                let mut sr = r[i] * midi + self.audio_buf[i * 2 + 1] * audio_r;
                for c in &mut self.clicks {
                    if c.remaining > 0 {
                        let s = (c.phase * std::f32::consts::TAU).sin() * c.gain;
                        c.gain *= 0.9993;
                        c.phase = (c.phase + c.freq / rate).fract();
                        c.remaining -= 1;
                        sl += s;
                        sr += s;
                    }
                }
                frame[0] = sl * left;
                if channels > 1 {
                    frame[1] = sr * right;
                    for s in &mut frame[2..] {
                        *s = 0.0;
                    }
                }
            }
            self.clicks.retain(|c| c.remaining > 0);
            if let Some(count) = &mut self.count_in {
                count.frames -= frames as f64;
                if count.frames < 0.5 {
                    count.remaining -= 1;
                    if count.remaining == 0 {
                        self.count_in = None;
                        self.playing = true;
                    }
                }
                continue;
            }
            if self.playing {
                if let Some((a, b)) = self.loop_range
                    && self.time >= b
                {
                    if let Some(tr) = self.practice.trainer {
                        self.passes += 1;
                        if self.passes >= self.practice.repetitions.max(1) {
                            self.passes = 0;
                            self.set_speed((self.speed + tr.step).min(tr.target));
                        }
                    }
                    self.seek(a);
                    if let Some(plan) = self.practice.loop_count {
                        self.begin_count(plan);
                    }
                }
                if self.time >= self.end_time() {
                    self.time = self.end_time();
                    self.playing = false;
                    self.synth.all_notes_off();
                }
            }
        }
    }
}

/// Offline rendering settings.
#[derive(Clone, Default)]
pub struct RenderOptions {
    pub audio: Option<Arc<AudioClip>>,
    pub mix: Mix,
    pub metronome: bool,
}

/// Renders a sequence offline (stereo interleaved) from its start for `seconds`, e.g. for
/// tests or WAV/FLAC export.
pub fn render_offline(
    seq: Arc<Sequence>,
    synth: Box<dyn Synth>,
    sample_rate: u32,
    seconds: f64,
) -> Vec<f32> {
    render_offline_with(seq, synth, sample_rate, seconds, &RenderOptions::default())
}

pub fn render_offline_with(
    seq: Arc<Sequence>,
    synth: Box<dyn Synth>,
    sample_rate: u32,
    seconds: f64,
    options: &RenderOptions,
) -> Vec<f32> {
    let mut r = Renderer::new(synth, sample_rate);
    r.mix = options.mix;
    r.metronome = options.metronome;
    r.audio = options.audio.clone();
    let start = seq.events.first().map_or(0.0, |e| e.time.min(0.0)).min(0.0);
    r.load(seq);
    r.seek(start);
    r.set_playing(true, false);
    let mut out = vec![0.0; (seconds * sample_rate as f64) as usize * 2];
    r.process(&mut out, 2);
    out
}

/// Encodes interleaved stereo samples as 16-bit WAV.
pub fn encode_wav(samples: &[f32], rate: u32) -> Result<Vec<u8>, Error> {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut bytes = Vec::new();
    let e = |e: hound::Error| Error::Decode(e.to_string());
    let mut w = hound::WavWriter::new(std::io::Cursor::new(&mut bytes), spec).map_err(e)?;
    for s in samples {
        w.write_sample((s.clamp(-1.0, 1.0) * 32767.0) as i16)
            .map_err(e)?;
    }
    w.finalize().map_err(e)?;
    Ok(bytes)
}

/// Encodes interleaved stereo samples as 16-bit FLAC.
pub fn encode_flac(samples: &[f32], rate: u32) -> Result<Vec<u8>, Error> {
    use flacenc::component::BitRepr;
    use flacenc::error::Verify;
    let ints: Vec<i32> = samples
        .iter()
        .map(|s| (s.clamp(-1.0, 1.0) * 32767.0) as i32)
        .collect();
    let config = flacenc::config::Encoder::default()
        .into_verified()
        .map_err(|(_, e)| Error::Decode(format!("{e:?}")))?;
    let source = flacenc::source::MemSource::from_samples(&ints, 2, 16, rate as usize);
    let stream = flacenc::encode_with_fixed_block_size(&config, source, config.block_size)
        .map_err(|e| Error::Decode(format!("{e:?}")))?;
    let mut sink = flacenc::bitsink::ByteSink::new();
    stream
        .write(&mut sink)
        .map_err(|e| Error::Decode(format!("{e:?}")))?;
    Ok(sink.as_slice().to_vec())
}

/// Creates the synth for a sample rate: the SoundFont if given and loadable, else the built-in.
/// Returns a warning when falling back.
pub fn make_synth(
    soundfont: Option<&Path>,
    sample_rate: u32,
) -> (Box<dyn Synth>, String, Option<String>) {
    match soundfont {
        Some(path) => match SoundFontSynth::load(path, sample_rate) {
            Ok(s) => (Box::new(s), format!("SoundFont {}", path.display()), None),
            Err(e) => (
                Box::new(PluckSynth::new(sample_rate)),
                "built-in synth".into(),
                Some(e.to_string()),
            ),
        },
        None => (
            Box::new(PluckSynth::new(sample_rate)),
            "built-in synth".into(),
            None,
        ),
    }
}

/// Handle to the audio output stream.
pub struct Player {
    _stream: cpal::Stream,
    tx: Sender<Command>,
    shared: Arc<Shared>,
    /// Output sample rate (audio clips are resampled to it).
    pub sample_rate: u32,
    /// Which synth is in use, for display.
    pub synth_name: String,
    /// Set when the configured SoundFont could not be loaded.
    pub warning: Option<String>,
}

impl Player {
    pub fn disconnected(&self) -> bool {
        self.shared.disconnected.load(Ordering::Relaxed)
    }
    pub fn new(soundfont: Option<&Path>) -> Result<Self, Error> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| Error::Device("no audio output device".into()))?;
        let supported = device
            .default_output_config()
            .map_err(|e| Error::Device(e.to_string()))?;
        let format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();
        let (synth, synth_name, warning) = make_synth(soundfont, config.sample_rate.0);
        let renderer = Renderer::new(synth, config.sample_rate.0).with_reaper();
        let (tx, rx) = channel();
        let shared = Arc::new(Shared::default());
        shared.speed.store(1.0f64.to_bits(), Ordering::Relaxed);
        let stream = match format {
            cpal::SampleFormat::F32 => build::<f32>(&device, &config, renderer, rx, shared.clone()),
            cpal::SampleFormat::I16 => build::<i16>(&device, &config, renderer, rx, shared.clone()),
            cpal::SampleFormat::U16 => build::<u16>(&device, &config, renderer, rx, shared.clone()),
            cpal::SampleFormat::I32 => build::<i32>(&device, &config, renderer, rx, shared.clone()),
            other => return Err(Error::Device(format!("unsupported sample format {other}"))),
        }?;
        stream.play().map_err(|e| Error::Device(e.to_string()))?;
        Ok(Self {
            _stream: stream,
            tx,
            shared,
            sample_rate: config.sample_rate.0,
            synth_name,
            warning,
        })
    }

    fn send(&self, c: Command) {
        let _ = self.tx.send(c);
    }

    pub fn load(&self, seq: Arc<Sequence>) {
        let tracks = seq.perf.tracks.iter().map(|t| t.gains(1.)).collect();
        self.load_mixed(seq, tracks);
    }

    // Allocate the level table on the UI thread, outside the device callback.
    pub fn load_mixed(&self, seq: Arc<Sequence>, tracks: Vec<[f32; 2]>) {
        let eqs = seq.perf.tracks.iter().map(|t| t.equalizer).collect();
        self.send(Command::Load(seq, Levels::new(tracks), eqs));
    }
    pub fn set_equalizer(&self, index: usize, eq: Equalizer) {
        self.send(Command::Equalizer(index, eq));
    }

    pub fn set_track(&self, index: usize, gains: [f32; 2]) {
        self.send(Command::Track(index, gains));
    }

    /// Sets the audio track (already at [`Player::sample_rate`]).
    pub fn set_audio(&self, clip: Option<Arc<AudioClip>>) {
        self.send(Command::Audio(clip));
    }

    pub fn play(&self, count_in: bool) {
        let id = self.shared.start_playback();
        self.send(Command::Play { id, count_in });
    }

    pub fn pause(&self) {
        self.shared.pause();
        self.send(Command::Pause);
    }

    pub fn seek(&self, time: f64) {
        self.shared
            .position
            .store(time.to_bits(), Ordering::Relaxed);
        self.send(Command::Seek(time));
    }

    pub fn set_speed(&self, speed: f64) {
        self.shared.speed.store(speed.to_bits(), Ordering::Relaxed);
        self.send(Command::Speed(speed));
    }

    pub fn set_transpose(&self, semitones: f32) {
        self.send(Command::Transpose(semitones));
    }

    pub fn set_loop(&self, range: Option<(f64, f64)>) {
        self.send(Command::Loop(range));
    }

    pub fn set_mix(&self, mix: Mix) {
        self.send(Command::Mix(mix));
    }

    pub fn set_metronome(&self, on: bool) {
        self.send(Command::Metronome(on));
    }

    pub fn set_practice(&self, practice: Practice) {
        self.send(Command::Practice(practice));
    }

    pub fn remaining_beats(&self) -> u16 {
        self.shared.remaining.load(Ordering::Relaxed) as u16
    }

    /// Changes on every pulse. Bit zero indicates a downbeat.
    pub fn pulse(&self) -> u64 {
        self.shared.pulse.load(Ordering::Relaxed)
    }

    pub fn set_trainer(&self, trainer: Option<Trainer>) {
        self.send(Command::Trainer(trainer));
    }

    pub fn is_playing(&self) -> bool {
        self.shared.is_playing()
    }

    /// Current position in seconds (audio timeline when synced).
    pub fn position(&self) -> f64 {
        f64::from_bits(self.shared.position.load(Ordering::Relaxed))
    }

    /// Current speed (the trainer may change it).
    pub fn speed(&self) -> f64 {
        f64::from_bits(self.shared.speed.load(Ordering::Relaxed))
    }
}

fn build<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    mut renderer: Renderer,
    rx: Receiver<Command>,
    shared: Arc<Shared>,
) -> Result<cpal::Stream, Error>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let errors = shared.clone();
    let channels = config.channels as usize;
    let mut playback_id = 0;
    let mut scratch: Vec<f32> = vec![0.0; 8192];
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _| {
                while let Ok(cmd) = rx.try_recv() {
                    match cmd {
                        Command::Load(seq, tracks, eqs) => renderer.load_settings(seq, tracks, eqs),
                        Command::Equalizer(i, eq) => renderer.set_equalizer(i, eq),
                        Command::Track(i, gains) => renderer.set_track(i, gains),
                        Command::Audio(clip) => renderer.set_audio(clip),
                        Command::Play { id, count_in } => {
                            playback_id = id;
                            renderer.set_playing(true, count_in);
                        }
                        Command::Pause => renderer.set_playing(false, false),
                        Command::Seek(t) => renderer.seek(t),
                        Command::Speed(s) => renderer.set_speed(s),
                        Command::Transpose(t) => renderer.set_transpose(t),
                        Command::Loop(l) => renderer.loop_range = l,
                        Command::Mix(m) => renderer.mix = m,
                        Command::Metronome(m) => renderer.metronome = m,
                        Command::Trainer(t) => renderer.set_practice(Practice {
                            trainer: t,
                            ..Default::default()
                        }),
                        Command::Practice(practice) => renderer.set_practice(practice),
                    }
                }
                if scratch.len() < data.len() {
                    scratch.resize(data.len(), 0.0);
                }
                let buf = &mut scratch[..data.len()];
                renderer.process(buf, channels);
                for (d, s) in data.iter_mut().zip(buf.iter()) {
                    *d = T::from_sample(s.clamp(-1.0, 1.0));
                }
                shared.pulse.store(renderer.pulse, Ordering::Relaxed);
                shared
                    .remaining
                    .store(u64::from(renderer.remaining_beats()), Ordering::Relaxed);
                shared.report_playback(playback_id, renderer.is_playing());
                shared
                    .position
                    .store(renderer.time().to_bits(), Ordering::Relaxed);
                shared
                    .speed
                    .store(renderer.speed.to_bits(), Ordering::Relaxed);
            },
            move |_| errors.disconnected.store(true, Ordering::Relaxed),
            None,
        )
        .map_err(|e| Error::Device(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sequence::TimedEvent;

    #[test]
    fn stale_audio_callback_cannot_override_pause_or_replay() {
        let shared = Shared::default();
        let first = shared.start_playback();
        shared.pause();
        shared.report_playback(first, true);
        assert!(!shared.is_playing());
        let second = shared.start_playback();
        shared.report_playback(first, false);
        assert!(shared.is_playing());
        let third = shared.start_playback();
        shared.report_playback(second, false);
        assert!(shared.is_playing());
        shared.report_playback(third, false);
        assert!(!shared.is_playing());
    }

    fn note_seq() -> Arc<Sequence> {
        let events = vec![
            TimedEvent {
                note: None,
                time: 0.0,
                event: MidiEvent::NoteOn {
                    channel: 0,
                    key: 60,
                    velocity: 100,
                },
            },
            TimedEvent {
                note: None,
                time: 0.5,
                event: MidiEvent::NoteOff {
                    channel: 0,
                    key: 60,
                },
            },
        ];
        Arc::new(Sequence {
            events,
            duration: 1.0,
            beats: vec![(0.0, true), (0.5, false)],
            ..Sequence::default()
        })
    }

    #[test]
    fn replaced_sequences_are_freed_by_the_reaper_thread() {
        let mut r = Renderer::new(Box::new(PluckSynth::new(48_000)), 48_000).with_reaper();
        let first = note_seq();
        let weak = Arc::downgrade(&first);
        r.load(first);
        r.load(note_seq());
        for _ in 0..100 {
            if weak.upgrade().is_none() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("the replaced sequence was never freed");
    }

    #[test]
    fn a_full_reaper_queue_leaks_instead_of_freeing_on_the_audio_thread() {
        let mut r = Renderer::new(Box::new(PluckSynth::new(48_000)), 48_000);
        // A queue of one that nobody drains.
        let (tx, _rx) = rtrb::RingBuffer::<Trash>::new(1);
        r.trash = Some(tx);
        let weaks: Vec<_> = (0..4)
            .map(|_| {
                let s = note_seq();
                let w = Arc::downgrade(&s);
                r.load(s);
                w
            })
            .collect();
        // Loads 1..3 replaced the sequences 0..2: the first filled the queue, the others
        // overflowed. None may have been freed here.
        assert!(weaks[..3].iter().all(|w| w.upgrade().is_some()));
    }

    #[test]
    fn offline_render_plays_events() {
        let out = render_offline(note_seq(), Box::new(PluckSynth::new(48_000)), 48_000, 1.0);
        let first: f32 = out[..48_000].iter().map(|x| x * x).sum();
        assert!(first > 0.1);
    }

    #[test]
    fn audio_track_mixes_and_stretches() {
        let rate = 48_000usize;
        // A 1 kHz tone, 2 s.
        let samples: Vec<f32> = (0..rate * 2)
            .flat_map(|i| {
                let s = (i as f32 * 1000.0 * std::f32::consts::TAU / rate as f32).sin() * 0.5;
                [s, s]
            })
            .collect();
        let clip = Arc::new(AudioClip {
            rate: rate as u32,
            samples,
        });
        let mut r = Renderer::new(Box::new(PluckSynth::new(rate as u32)), rate as u32);
        r.mix.midi = 0.0;
        r.load(note_seq());
        r.set_audio(Some(clip));
        r.set_speed(0.5);
        r.set_playing(true, false);
        let mut out = vec![0.0; rate * 2];
        r.process(&mut out, 2);
        // Half speed: one second of output consumed half a second of audio.
        assert!((r.time() - 0.5).abs() < 0.01, "{}", r.time());
        let energy: f32 = out[rate..].iter().map(|x| x * x).sum::<f32>() / rate as f32;
        assert!(energy > 0.05, "{energy}");
    }

    #[test]
    fn loop_seam_inside_a_block_keeps_both_sides_and_the_clock() {
        let mut r = Renderer::new(Box::new(PluckSynth::new(48_000)), 48_000);
        r.load(note_seq());
        r.loop_range = Some((0., 0.25));
        r.set_playing(true, false);
        let mut out = vec![0.; 12_020];
        r.process(&mut out, 1);
        assert!((r.time() - 20. / 48_000.).abs() < 1e-9);
        for side in [&out[11_984..12_000], &out[12_000..]] {
            assert!(side.iter().any(|x| x.abs() > 0.0001));
        }
    }

    #[test]
    fn practice_count_in_is_sample_aligned_at_double_speed_even_for_a_short_selection() {
        let mut r = Renderer::new(Box::new(PluckSynth::new(48_000)), 48_000);
        r.load(note_seq());
        r.set_speed(2.);
        r.set_practice(Practice {
            count_in: Some(CountIn {
                beats_per_bar: 3,
                bars: 2,
                beat_seconds: 0.25,
            }),
            ..Default::default()
        });
        r.set_playing(true, true);
        let mut count = vec![0.; 36000];
        r.process(&mut count, 1);
        assert_eq!(r.time(), 0.);
        assert_eq!(r.remaining_beats(), 0);
        for (i, beat) in count.chunks_exact(6000).enumerate() {
            let peak = beat[..100].iter().copied().fold(0f32, f32::max);
            assert_eq!(peak > 0.28, i % 3 == 0, "beat {i} peak {peak}");
            assert!(beat[2400..].iter().all(|x| *x == 0.));
        }
        let mut attack = [0.; 200];
        r.process(&mut attack, 1);
        assert!(attack.iter().any(|x| x.abs() > 0.0001));
        assert!((r.time() - 400. / 48000.).abs() < 1e-10);
    }

    #[test]
    fn practice_trainer_counts_completed_passes_before_new_count_in() {
        let mut r = Renderer::new(Box::new(PluckSynth::new(48_000)), 48_000);
        r.load(note_seq());
        r.loop_range = Some((0., 0.25));
        r.mix.metronome = 0.;
        r.set_practice(Practice {
            trainer: Some(Trainer {
                step: 0.5,
                target: 1.75,
            }),
            repetitions: 2,
            loop_count: Some(CountIn {
                beats_per_bar: 2,
                bars: 1,
                beat_seconds: 0.125,
            }),
            ..Default::default()
        });
        r.set_playing(true, false);
        for expected in [1., 1.5, 1.5, 1.75, 1.75] {
            let n = (12000. / r.speed).round() as usize;
            r.process(&mut vec![0.; n], 1);
            assert_eq!(r.speed, expected);
            assert_eq!(r.remaining_beats(), 2);
            let mut silence = vec![0.; (12000. / expected).round() as usize];
            r.process(&mut silence, 1);
            assert!(silence.iter().all(|v| *v == 0.));
            assert_eq!(r.time(), 0.);
            assert!(r.pulse > 0);
        }
    }

    #[test]
    fn practice_speed_range_and_cancelling_count_in() {
        let mut r = Renderer::new(Box::new(PluckSynth::new(48_000)), 48_000);
        r.load(note_seq());
        r.set_speed(0.1);
        assert_eq!(r.speed, 0.1);
        r.set_speed(3.);
        assert_eq!(r.speed, 3.);
        r.set_playing(true, true);
        r.process(&mut [0.; 100], 1);
        assert!(r.remaining_beats() > 0);
        r.set_playing(false, false);
        assert_eq!(r.remaining_beats(), 0);
        let mut out = [0.; 128];
        r.process(&mut out, 1);
        assert!(out.iter().all(|v| *v == 0.));
    }

    #[test]
    fn practice_seek_skips_count_in_but_reloading_keeps_it() {
        let mut r = Renderer::new(Box::new(PluckSynth::new(48_000)), 48_000);
        r.load(note_seq());
        r.set_playing(true, true);
        r.process(&mut [0.; 100], 1);
        r.load(note_seq());
        assert!(r.remaining_beats() > 0);
        r.seek(0.25);
        assert_eq!(r.remaining_beats(), 0);
        assert!(r.clicks.is_empty());
        r.process(&mut [0.; 100], 1);
        assert!(r.time() > 0.25);
    }

    #[test]
    fn loops_and_count_in() {
        let mut r = Renderer::new(Box::new(PluckSynth::new(48_000)), 48_000);
        r.load(note_seq());
        r.loop_range = Some((0.0, 0.25));
        r.set_playing(true, true);
        assert!(r.is_playing() && !r.playing);
        let mut out = vec![0.0; 48_000 * 2];
        r.process(&mut out, 2);
        // The count-in (2 beats of 0.5 s) took the second; then the loop keeps time < 0.25.
        let mut more = vec![0.0; 48_000 * 2];
        r.process(&mut more, 2);
        assert!(r.time() < 0.25 && r.is_playing(), "{}", r.time());
    }

    #[test]
    fn speed_change_mid_play_keeps_the_audio_in_step() {
        let rate = 48_000usize;
        // Audio whose sample value is its position, so the output shows where it reads.
        let samples: Vec<f32> = (0..rate * 4)
            .flat_map(|i| {
                let v = i as f32 / (rate * 4) as f32;
                [v, v]
            })
            .collect();
        let clip = Arc::new(AudioClip {
            rate: rate as u32,
            samples,
        });
        let mut r = Renderer::new(Box::new(PluckSynth::new(rate as u32)), rate as u32);
        r.mix.midi = 0.0;
        r.load(note_seq());
        r.set_audio(Some(clip));
        r.set_playing(true, false);
        let mut out = vec![0.0; rate * 2 / 2];
        r.process(&mut out, 2);
        let before = r.time();
        assert!(before > 0.4);
        r.set_speed(1.5);
        assert!(
            (r.audio_pos - before * rate as f64).abs() < 1.0,
            "{} vs {}",
            r.audio_pos,
            before * rate as f64
        );
    }
}
