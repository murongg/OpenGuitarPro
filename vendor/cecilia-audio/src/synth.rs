//! Synthesizers: SoundFont playback via rustysynth, and a built-in plucked-string fallback used
//! when no SoundFont is configured.

use std::path::Path;
use std::sync::Arc;

use crate::equalizer::Filter;
use crate::sequence::{MidiEvent, Sequence, TimedEvent};
use cecilia_core::{Equalizer, performance::Attack};

pub trait Synth: Send {
    fn handle(&mut self, event: MidiEvent);
    fn handle_timed(&mut self, e: &TimedEvent, _slur: Option<usize>, _levels: Option<[f32; 2]>) {
        self.handle(e.event);
    }
    fn handle_track(
        &mut self,
        e: &TimedEvent,
        slur: Option<usize>,
        levels: Option<[f32; 2]>,
        _track: Option<usize>,
    ) {
        self.handle_timed(e, slur, levels);
    }
    fn resume(&mut self, _seq: &Sequence, _time: f64, _tracks: &[[f32; 2]]) {}
    fn tune(&mut self, _seq: &Sequence, _from: f64, _to: f64, _tracks: &[[f32; 2]]) {}
    fn all_notes_off(&mut self);
    /// Renders (adds nothing; overwrites) `left.len()` frames of audio.
    fn render(&mut self, left: &mut [f32], right: &mut [f32]);
    fn render_equalized(&mut self, left: &mut [f32], right: &mut [f32], _settings: &[Equalizer]) {
        self.render(left, right)
    }
}

pub struct SoundFontSynth {
    synth: rustysynth::Synthesizer,
}

impl SoundFontSynth {
    pub fn load(path: &Path, sample_rate: u32) -> Result<Self, crate::Error> {
        let err =
            |e: &dyn std::fmt::Display| crate::Error::SoundFont(format!("{}: {e}", path.display()));
        let mut file = std::fs::File::open(path).map_err(|e| err(&e))?;
        // A malformed file must be an error, not a crash of the whole editor.
        let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let sf = Arc::new(rustysynth::SoundFont::new(&mut file).map_err(|e| e.to_string())?);
            let settings = rustysynth::SynthesizerSettings::new(sample_rate as i32);
            rustysynth::Synthesizer::new(&sf, &settings).map_err(|e| e.to_string())
        }));
        match built {
            Ok(Ok(synth)) => Ok(Self { synth }),
            Ok(Err(e)) => Err(err(&e)),
            Err(_) => Err(err(&"the file is not a valid SoundFont")),
        }
    }
}

impl Synth for SoundFontSynth {
    fn handle(&mut self, event: MidiEvent) {
        match event {
            MidiEvent::NoteOn {
                channel,
                key,
                velocity,
            } => self
                .synth
                .note_on(channel as i32, key as i32, velocity as i32),
            MidiEvent::NoteOff { channel, key } => self.synth.note_off(channel as i32, key as i32),
            MidiEvent::Program {
                channel,
                program,
                bank,
            } => {
                self.synth
                    .process_midi_message(channel as i32, 0xB0, 0, bank as i32);
                self.synth
                    .process_midi_message(channel as i32, 0xC0, program as i32, 0);
            }
            MidiEvent::Control {
                channel,
                controller,
                value,
            } => self.synth.process_midi_message(
                channel as i32,
                0xB0,
                controller as i32,
                value as i32,
            ),
        }
    }

    fn all_notes_off(&mut self) {
        self.synth.note_off_all(false);
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.synth.render(left, right);
    }
}

const STRING_DECAY: f32 = 0.996;
struct Palm {
    low: f32,
    filter: f32,
    decay: f32,
}

impl Palm {
    // shortcut: scale the light 1.4 kHz / 110 ms model until calibrated against recordings.
    fn damping(intensity: u8) -> f32 {
        1. + 3. * f32::from(intensity) / 100.
    }

    fn new(intensity: u8, rate: f32) -> Self {
        let damping = Self::damping(intensity);
        Self {
            low: 0.,
            filter: 1. - (-std::f32::consts::TAU * 1400. / (rate * damping)).exp(),
            decay: (-damping / (0.110 * rate)).exp(),
        }
    }
}

fn frequency(key: u8) -> f32 {
    440. * ((key as f32 - 69.) / 12.).exp2()
}

const VOICES: usize = 48;
const PERCUSSION_CHANNEL: u8 = 9;

/// Karplus–Strong plucked strings with noise-burst percussion. No external data needed.
pub struct PluckSynth {
    sample_rate: f32,
    voices: Vec<PluckVoice>,
    volume: [f32; 16],
    pan: [f32; 16],
    rng: u32,
    age: u64,
}

struct PluckVoice {
    buf: Vec<f32>,
    len: usize,
    pos: usize,
    note: Option<usize>,
    slur: Option<usize>,
    phase: f32,
    base_step: f32,
    step: f32,
    target: f32,
    channel: u8,
    key: u8,
    gain: f32,
    levels: Option<[f32; 2]>,
    target_levels: Option<[f32; 2]>,
    decay: f32,
    palm: Option<Palm>,
    fresh: bool,
    impact: f32,
    released: bool,
    track: Option<usize>,
    eq: Filter,
    drum: Option<Drum>,
    started: u64,
    active: bool,
}

impl PluckVoice {
    fn excite(&mut self, attack: Attack, rate: f32, elapsed: f32) {
        // shortcut: model contact hardness by filtering only the initial string displacement.
        // Keeping the feedback loop unchanged preserves the pitch of bends and slurs.
        let (cutoff, gain, impact) = match attack {
            Attack::Pick => return,
            Attack::Finger => (1550., 1.55, 0.),
            Attack::Nail => (4900., 1.1, 0.),
            Attack::Tap => (1050., 1.25, 0.18),
            Attack::Slap => (14000., 0.95, 1.2),
            Attack::Pop => (9500., 1.1, 0.65),
        };
        let alpha = 1. - (-std::f32::consts::TAU * cutoff / rate).exp();
        let mut low = self.buf[self.len - 1];
        for sample in &mut self.buf[..self.len] {
            low += alpha * (*sample - low);
            *sample = low * gain;
        }
        // A seek restores the string without playing the initial fret strike again.
        self.impact = impact * (-elapsed / CONTACT_SECONDS).exp();
    }
}

const CONTACT_SECONDS: f32 = 0.004;

struct Drum {
    phase: f32,
    step: f32,
    sweep: f32,
    sweep_decay: f32,
    body: f32,
    filtered: f32,
    metal: bool,
    rng: u32,
}

fn noise(rng: &mut u32) -> f32 {
    *rng ^= *rng << 13;
    *rng ^= *rng >> 17;
    *rng ^= *rng << 5;
    (*rng as f32 / u32::MAX as f32) * 2.0 - 1.0
}

impl Drum {
    fn new(k: u8, sr: f32, rng: u32) -> (Self, f32) {
        // Frequency, tonal share, and amplitude time constant in seconds.
        let (hz, body, seconds) = match k {
            35 | 36 => (if k == 36 { 55. } else { 46. }, 0.94, 0.090),
            37 => (850., 0.46, 0.026),
            38 | 40 => (if k == 38 { 190. } else { 240. }, 0.32, 0.071),
            41 | 43 | 45 | 47 | 48 | 50 => (82. * ((k as f32 - 41.) / 8.).exp2(), 0.82, 0.125),
            42 => (0., 0., 0.023),
            44 => (0., 0., 0.018),
            46 => (0., 0., 0.155),
            49 | 52 | 55 | 57 => (0., 0., 0.33),
            51 | 53 | 59 => (if k == 53 { 1680. } else { 960. }, 0.27, 0.26),
            56 | 60..=68 | 75..=77 => (340. + f32::from(k - 56) * 28., 0.65, 0.06),
            80 | 81 => (2850., 0.64, if k == 80 { 0.04 } else { 0.35 }),
            _ => (0., 0., 0.055),
        };
        let step = std::f32::consts::TAU * hz / sr;
        let sweep = step
            * match k {
                35 | 36 => 2.4,
                38 | 40 | 41 | 43 | 45 | 47 | 48 | 50 => 0.42,
                _ => 0.,
            };
        (
            Self {
                phase: 0.,
                step,
                sweep,
                sweep_decay: (-1. / (0.014 * sr)).exp(),
                body,
                filtered: 0.,
                metal: cecilia_core::drums::is_cymbal(k),
                rng,
            },
            (-1. / (seconds * sr)).exp(),
        )
    }

    fn sample(&mut self) -> f32 {
        let n = noise(&mut self.rng);
        self.filtered += 0.45 * (n - self.filtered);
        let texture = if self.metal {
            n - self.filtered
        } else {
            self.filtered
        };
        self.phase += self.step + self.sweep;
        self.sweep *= self.sweep_decay;
        self.body * self.phase.sin() + (1. - self.body) * texture
    }
}

impl PluckSynth {
    pub fn new(sample_rate: u32) -> Self {
        let max_len = (sample_rate as usize / 20).max(64);
        let voices = (0..VOICES)
            .map(|_| PluckVoice {
                buf: vec![0.0; max_len],
                len: 1,
                pos: 0,
                note: None,
                slur: None,
                phase: 0.,
                base_step: 1.,
                step: 1.,
                target: 1.,
                channel: 0,
                key: 0,
                gain: 0.0,
                levels: None,
                target_levels: None,
                decay: 0.0,
                palm: None,
                fresh: false,
                impact: 0.,
                released: false,
                track: None,
                eq: Filter::default(),
                drum: None,
                started: 0,
                active: false,
            })
            .collect();
        Self {
            sample_rate: sample_rate as f32,
            voices,
            volume: [100.0 / 127.0; 16],
            pan: [0.5; 16],
            rng: 0x1234_5678,
            age: 0,
        }
    }

    fn note_on(
        &mut self,
        channel: u8,
        key: u8,
        velocity: u8,
        origin: (Option<usize>, Option<usize>),
        slur: Option<usize>,
        levels: Option<[f32; 2]>,
    ) {
        let (note, track) = origin;
        let drum = channel == PERCUSSION_CHANNEL;
        if drum && matches!(key, 42 | 44) {
            // Closing the hats damps an open hit without a discontinuity.
            let choke = (-1. / (0.004 * self.sample_rate)).exp();
            for v in &mut self.voices {
                // All kits share MIDI channel 10, but each has its own pedal.
                if v.active && v.key == 46 && v.drum.is_some() && v.track == track {
                    v.decay = choke;
                }
            }
        }
        let freq = frequency(key);
        // NoteOff precedes NoteOn at the same tick. Keep the string and its phase for a slur.
        if slur.is_some()
            && let Some(v) = self.voices.iter_mut().find(|v| v.active && v.slur == slur)
        {
            v.released = false;
            v.note = note;
            v.key = key;
            v.gain = 0.45 * velocity as f32 / 127.;
            v.base_step = (v.len as f32 - 0.5) * freq / self.sample_rate;
            v.step = v.base_step;
            v.target = v.base_step;
            return;
        }
        self.age += 1;
        // Silent parts keep vibrating for live unmute, but cannot displace an audible voice.
        let silent = Some([0.; 2]);
        let Some(idx) = self.voices.iter().position(|v| !v.active).or_else(|| {
            (0..VOICES)
                .filter(|&i| levels != silent || self.voices[i].target_levels == silent)
                .min_by_key(|&i| {
                    (
                        self.voices[i].target_levels != silent,
                        self.voices[i].started,
                    )
                })
        }) else {
            return;
        };
        let max_len = self.voices[idx].buf.len();
        let len = if drum {
            0
        } else {
            ((self.sample_rate / freq).round() as usize).clamp(2, max_len)
        };
        let brightness = 0.3 + 0.7 * velocity as f32 / 127.0;
        let mut prev = 0.0;
        for i in 0..len {
            let n = noise(&mut self.rng);
            prev += brightness * (n - prev);
            self.voices[idx].buf[i] = prev;
        }
        let sr = self.sample_rate;
        let v = &mut self.voices[idx];
        v.len = len;
        v.pos = 0;
        v.note = note;
        v.track = track;
        v.eq = Filter::default();
        v.palm = None;
        v.fresh = !drum;
        v.impact = 0.;
        v.slur = slur;
        v.phase = 0.;
        // The two-tap average shortens the feedback loop by half a sample.
        v.base_step = (len as f32 - 0.5) * freq / sr;
        v.step = v.base_step;
        v.target = v.base_step;
        v.channel = channel;
        v.key = key;
        v.levels = None;
        v.target_levels = levels;
        v.gain = 0.45 * velocity as f32 / 127.0;
        v.released = false;
        if drum {
            let seed = (self.age as u32).wrapping_mul(0x9e3779b9).max(1);
            let (sound, decay) = Drum::new(key, sr, seed);
            v.drum = Some(sound);
            v.decay = decay;
        } else {
            v.drum = None;
            v.decay = STRING_DECAY;
        }
        v.started = self.age;
        v.active = true;
    }

    fn note_off(&mut self, channel: u8, key: u8, note: Option<usize>) {
        for v in &mut self.voices {
            if v.active
                && v.drum.is_none()
                && v.channel == channel
                && v.key == key
                && (note.is_none() || v.note == note)
            {
                v.released = true;
            }
        }
    }
}

fn bend_step(line: &[cecilia_core::performance::PitchPoint], tick: u64, seconds: f64) -> f32 {
    (cecilia_core::performance::PitchPoint::cents(line, tick, seconds) / 1200.).exp2()
}

impl Synth for PluckSynth {
    fn resume(&mut self, seq: &Sequence, time: f64, tracks: &[[f32; 2]]) {
        if seq.perf.notes.is_empty() {
            return;
        }
        let tick = seq.tick_at_time(time);
        for (id, n) in seq
            .perf
            .notes
            .iter()
            .enumerate()
            .take_while(|(_, n)| n.start <= tick)
        {
            // Restore the whole sounding chord on seek, but never replay a drum hit.
            if n.channel != PERCUSSION_CHANNEL
                && n.end > tick
                && seq.time_at_tick(n.start) < time
                && (n.start >= n.onset || seq.time_at_tick(n.onset) < seq.duration)
            {
                // Approximate the lost delay-line cycles on seek. Old ringing strings
                // must not come back at full velocity or displace newly picked notes.
                let mut velocity = f32::from(n.velocity);
                if n.let_ring || n.held_from.is_some() {
                    let seconds = (time - seq.time_at_tick(n.start)) as f32;
                    velocity *= STRING_DECAY.powf(seconds * frequency(n.key));
                }
                if let Some(at) = n.palm_at {
                    let seconds = (time - seq.time_at_tick(at)).max(0.) as f32;
                    let damping = Palm::damping(seq.perf.tracks[n.track].palm_intensity);
                    velocity *= (-seconds * damping / 0.110).exp();
                }
                if velocity < 0.5 {
                    continue;
                }
                self.note_on(
                    n.channel,
                    n.key,
                    velocity.round() as u8,
                    (Some(id), Some(n.track)),
                    n.slur,
                    tracks.get(n.track).copied(),
                );
            }
        }
    }

    fn tune(&mut self, seq: &Sequence, from: f64, to: f64, tracks: &[[f32; 2]]) {
        // Raw MIDI events and audio-only sequences have no score tempo map.
        if seq.perf.notes.is_empty() {
            return;
        }
        let start = seq.tick_at_time(from);
        let end = seq.tick_at_time(to);
        for v in self.voices.iter_mut().filter(|v| v.active) {
            let Some(n) = v.note.and_then(|i| seq.perf.notes.get(i)) else {
                continue;
            };
            // The MIDI channel can be shared by multiple tracks with different mixes.
            v.target_levels = tracks.get(n.track).copied();
            if n.ramp.is_some() || n.fade.is_some() {
                let levels = |tick: u64| {
                    let at = tick.clamp(n.start, n.end);
                    // Hairpin velocity is baked into each attack. Fades can start at zero.
                    let mut gain = n.fade.map_or(1., |f| f.gain(at));
                    if let Some(i) = n.ramp {
                        let line = &seq.perf.ramps[i];
                        gain *= line.level(at) / line.level(n.start);
                    }
                    tracks.get(n.track).map(|pair| pair.map(|g| g * gain))
                };
                if v.levels.is_none() {
                    v.levels = levels(start);
                }
                v.target_levels = levels(end);
            }
            if v.drum.is_some() || v.released {
                continue;
            }
            if std::mem::take(&mut v.fresh) && n.attack != Attack::Pick {
                v.excite(
                    n.attack,
                    self.sample_rate,
                    (from - seq.time_at_tick(n.start)).max(0.) as f32,
                );
            }
            if n.palm_at.is_some_and(|at| at < end || at <= start) {
                v.palm.get_or_insert_with(|| {
                    Palm::new(seq.perf.tracks[n.track].palm_intensity, self.sample_rate)
                });
            } else {
                v.palm = None;
            }
            let bridge = seq.perf.whammy.get(n.track).filter(|line| !line.is_empty());
            if bridge.is_none()
                && n.bend.is_none()
                && n.slide_in.semitones == 0
                && n.slide_out.semitones == 0
            {
                continue;
            }
            let step = |tick: u64, time: f64| {
                let mut ratio = v.base_step;
                if let Some(line) = bridge {
                    ratio *= bend_step(line, tick, time);
                }
                if let Some(i) = n.bend {
                    let line = &seq.perf.bends[i];
                    let origin = seq.time_at_tick(line[0].tick);
                    ratio *= bend_step(line, tick, (time - origin).max(0.));
                }
                if n.slide_in.semitones != 0 || n.slide_out.semitones != 0 {
                    let release = n.held_from.unwrap_or(n.end);
                    let span = release.saturating_sub(n.start);
                    let offset = n.slide_in.offset(tick.saturating_sub(n.start), span)
                        + n.slide_out.offset(release.saturating_sub(tick), span);
                    ratio *= (offset / 12.).exp2();
                }
                ratio
            };
            v.step = step(start, from);
            v.target = step(end, to);
        }
    }

    fn handle(&mut self, event: MidiEvent) {
        self.handle_timed(
            &TimedEvent {
                time: 0.,
                note: None,
                event,
            },
            None,
            None,
        );
    }
    fn handle_timed(&mut self, e: &TimedEvent, slur: Option<usize>, levels: Option<[f32; 2]>) {
        self.handle_track(e, slur, levels, None);
    }

    fn handle_track(
        &mut self,
        e: &TimedEvent,
        slur: Option<usize>,
        levels: Option<[f32; 2]>,
        track: Option<usize>,
    ) {
        match e.event {
            MidiEvent::NoteOn {
                channel,
                key,
                velocity,
            } if velocity > 0 => {
                self.note_on(channel, key, velocity, (e.note, track), slur, levels)
            }
            MidiEvent::NoteOn { channel, key, .. } | MidiEvent::NoteOff { channel, key } => {
                self.note_off(channel, key, e.note)
            }
            MidiEvent::Control {
                channel,
                controller: 7,
                value,
            } => self.volume[channel as usize & 15] = value as f32 / 127.0,
            MidiEvent::Control {
                channel,
                controller: 10,
                value,
            } => self.pan[channel as usize & 15] = value as f32 / 127.0,
            _ => {}
        }
    }

    fn all_notes_off(&mut self) {
        for v in &mut self.voices {
            v.active = false;
        }
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.render_equalized(left, right, &[]);
    }

    fn render_equalized(&mut self, left: &mut [f32], right: &mut [f32], settings: &[Equalizer]) {
        left.fill(0.0);
        right.fill(0.0);
        let release = (-1.0 / (0.03 * self.sample_rate)).exp();
        let contact_decay = (-1.0 / (CONTACT_SECONDS * self.sample_rate)).exp();
        for v in self.voices.iter_mut().filter(|v| v.active) {
            let eq = v
                .track
                .and_then(|i| settings.get(i))
                .copied()
                .unwrap_or_default();
            v.eq.set(eq, self.sample_rate);
            let ch = v.channel as usize & 15;
            let (vol, pan) = (self.volume[ch], self.pan[ch]);
            let target = v
                .target_levels
                .unwrap_or_else(|| [vol * (1. - pan).sqrt(), vol * pan.sqrt()]);
            // Ramp changes over one block, keeping a fresh attack at its intended level.
            let [gl, gr] = v.levels.unwrap_or(target);
            let frames = left.len().max(1) as f32;
            let dl = (target[0] - gl) / frames;
            let dr = (target[1] - gr) / frames;
            v.levels = v.target_levels;
            let change = (v.target - v.step) / left.len().max(1) as f32;
            for i in 0..left.len() {
                let s;
                if let Some(drum) = &mut v.drum {
                    s = drum.sample() * v.gain;
                    v.gain *= v.decay;
                } else {
                    // Resample the same vibrating string. Changing loop length here would
                    // expose stale samples and click at every pitch change.
                    let mut next = (v.pos + 1) % v.len;
                    let out = v.buf[v.pos];
                    let mut sample = out + v.phase * (v.buf[next] - out);
                    if v.impact > 0.0001 {
                        sample += (out - v.buf[next]) * v.impact;
                        v.impact *= contact_decay;
                    }
                    if let Some(palm) = &mut v.palm {
                        palm.low += palm.filter * (sample - palm.low);
                        s = palm.low * v.gain;
                        v.gain *= palm.decay;
                    } else {
                        s = sample * v.gain;
                    }
                    v.phase += v.step;
                    v.step += change;
                    while v.phase >= 1. {
                        v.buf[v.pos] = v.decay * 0.5 * (v.buf[v.pos] + v.buf[next]);
                        v.pos = next;
                        next = (v.pos + 1) % v.len;
                        v.phase -= 1.;
                    }
                    if v.released {
                        v.gain *= release;
                    }
                }
                let s = v.eq.sample(s);
                left[i] += s * (gl + dl * (i + 1) as f32);
                right[i] += s * (gr + dr * (i + 1) as f32);
            }
            v.step = v.target;
            if v.gain < 1e-4 {
                v.active = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drum_spectrum_decay_and_pedal_choke() {
        let hit = |key| MidiEvent::NoteOn {
            channel: 9,
            key,
            velocity: 100,
        };
        for rate in [44100, 48000] {
            let render = |key, pedal| {
                let mut synth = PluckSynth::new(rate);
                let mut l = vec![0.; rate as usize / 4];
                let mut r = l.clone();
                synth.handle(hit(key));
                let middle = l.len() / 4;
                synth.render(&mut l[..middle], &mut r[..middle]);
                if pedal {
                    synth.handle(hit(44));
                }
                synth.render(&mut l[middle..], &mut r[middle..]);
                assert!(l.iter().all(|s| s.is_finite() && s.abs() < 1.));
                l
            };
            let kick = render(36, false);
            let snare = render(38, false);
            let hat = render(42, false);
            let open = render(46, false);
            let choked = render(46, true);
            let energy = |s: &[f32]| s.iter().map(|x| x * x).sum::<f32>();
            let brightness =
                |s: &[f32]| s.windows(2).map(|x| (x[1] - x[0]).powi(2)).sum::<f32>() / energy(s);
            assert!(energy(&kick) > 1. && brightness(&kick) * 4. < brightness(&snare));
            assert!(brightness(&hat) > brightness(&snare));
            let tail = |s: &[f32]| energy(&s[s.len() * 3 / 4..]);
            assert!(tail(&open) > 0.1 && tail(&open) > 20. * tail(&hat));
            assert!(tail(&choked) < tail(&open) * 0.02);
        }
    }

    #[test]
    fn pluck_makes_sound_and_decays() {
        let mut synth = PluckSynth::new(48_000);
        synth.handle(MidiEvent::NoteOn {
            channel: 0,
            key: 64,
            velocity: 100,
        });
        let (mut l, mut r) = (vec![0.0; 4800], vec![0.0; 4800]);
        synth.render(&mut l, &mut r);
        let energy: f32 = l.iter().map(|x| x * x).sum();
        assert!(energy > 0.1, "energy {energy}");
        synth.handle(MidiEvent::NoteOff {
            channel: 0,
            key: 64,
        });
        for _ in 0..20 {
            synth.render(&mut l, &mut r);
        }
        assert!(synth.voices.iter().all(|v| !v.active));
    }
}
