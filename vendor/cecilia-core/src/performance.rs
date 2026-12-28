//! How a score is performed: bars in playback order (repeats expanded), the tempo map, and
//! every sounding note with its MIDI channel and tick span. Shared by audio playback and MIDI
//! export.

use std::collections::HashMap;

use crate::{Fading, Hairpin, Score, SlideKind, TICKS_PER_QUARTER};

/// One bar occurrence in playback order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayedBar {
    /// Index into `Score::master_bars`.
    pub bar: usize,
    /// Performance tick at which this occurrence starts.
    pub start: u64,
    pub ticks: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TempoPoint {
    pub tick: u64,
    /// Seconds from the start at which this tempo begins.
    pub time: f64,
    pub bpm: f64,
}

/// Playback settings of one track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PerfTrack {
    pub channel: u8,
    pub program: u8,
    pub bank: u8,
    pub volume: u8,
    pub pan: u8,
    pub muted: bool,
    pub equalizer: crate::Equalizer,
    pub palm_intensity: u8,
    pub automated_volume: bool,
}

impl PerfTrack {
    pub fn gains(self, scale: f32) -> [f32; 2] {
        if self.muted {
            return [0.; 2];
        }
        // Volume automation replaces the fader, even when the unautomated level is zero.
        let level = if self.automated_volume {
            scale
        } else {
            scale * f32::from(self.volume) / 127.
        };
        let pan = if self.pan == 64 {
            0.5
        } else {
            f32::from(self.pan) / 127.
        };
        [level * (1. - pan).sqrt(), level * pan.sqrt()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attack {
    Pick,
    Finger,
    Nail,
    Tap,
    Slap,
    Pop,
}

impl Attack {
    fn of(track: &crate::Track, beat: &crate::Beat, note: &crate::Note) -> Self {
        use crate::{PlayingStyle, Slap};
        if track.is_percussion() || note.dead {
            return Self::Pick;
        }
        if note.effects.left_hand_tap {
            return Self::Tap;
        }
        match beat.effects.slap {
            Slap::Tap => Self::Tap,
            Slap::Pop => Self::Pop,
            Slap::Slap => Self::Slap,
            Slap::None => match track.playing_style {
                PlayingStyle::Pick | PlayingStyle::Other(_) => Self::Pick,
                PlayingStyle::Fingers => Self::Finger,
                // Fingerpicking pairs a rounded thumb on the basses with clearer treble.
                PlayingStyle::Picking
                    if usize::from(note.string) < track.strings.len().div_ceil(2) =>
                {
                    Self::Nail
                }
                PlayingStyle::Picking => Self::Finger,
                PlayingStyle::BassSlap => Self::Slap,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PerfNote {
    pub attack: Attack,
    pub track: usize,
    pub channel: u8,
    pub key: u8,
    pub velocity: u8,
    /// Index of the voice's hairpin for this attack, including tied continuations.
    pub ramp: Option<usize>,
    pub fade: Option<FadeSpan>,
    pub let_ring: bool,
    /// Original note-off before a pedal extension. Slides still end at this tick.
    pub held_from: Option<u64>,
    /// A tie can introduce damping after the original pick.
    pub palm_at: Option<u64>,
    /// Beat position before the brush or arpeggio offsets are applied.
    pub onset: u64,
    /// Index of this attack’s pitch envelope in Performance::bends.
    pub bend: Option<usize>,
    /// Signed semitones relative to the written pitch at either end of the note.
    pub slide_in: Glide,
    pub slide_out: Glide,
    /// Shared only by consecutive notes played with a single pick stroke.
    pub slur: Option<usize>,
    pub start: u64,
    pub end: u64,
}

/// One envelope per sounding note, shared by all attacks of a trill or tremolo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FadeSpan {
    kind: Fading,
    start: u64,
    end: u64,
}

impl FadeSpan {
    pub fn gain(self, tick: u64) -> f32 {
        let t = (tick.clamp(self.start, self.end) - self.start) as f32
            / (self.end - self.start).max(1) as f32;
        match self.kind {
            Fading::In => t,
            Fading::Out => 1. - t,
            Fading::Swell => 2. * t.min(1. - t),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Glide {
    pub semitones: i8,
    pub ticks: u32,
}

impl Glide {
    pub fn offset(self, distance: u64, span: u64) -> f32 {
        let ticks = u64::from(self.ticks).min((span / 3).max(1));
        if distance >= ticks {
            return 0.;
        }
        f32::from(self.semitones) * (1. - distance as f32 / ticks as f32)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PitchPoint {
    pub tick: u64,
    pub value: i16,
    /// Peak excursion in cents. Finger vibrato raises pitch, the bar moves both ways.
    pub finger: u8,
    pub arm: u8,
}

impl PitchPoint {
    pub fn cents(line: &[Self], tick: u64, seconds: f64) -> f32 {
        let i = line.partition_point(|p| p.tick <= tick);
        let Some(a) = line.get(i.saturating_sub(1)) else {
            return 0.;
        };
        let mut cents = 50. * f32::from(a.value);
        if i > 0
            && let Some(b) = line.get(i)
        {
            cents += 50. * (f32::from(b.value) - f32::from(a.value)) * (tick - a.tick) as f32
                / (b.tick - a.tick) as f32;
        }
        // shortcut: GP gives width but no oscillation rate. Approximate a 5 Hz gesture.
        if a.finger != 0 || a.arm != 0 {
            let angle = (seconds * 5. * std::f64::consts::TAU) as f32;
            cents +=
                0.5 * f32::from(a.finger) * (1. - angle.cos()) + f32::from(a.arm) * angle.sin();
        }
        cents.clamp(-2400., 2400.)
    }
}

#[derive(Debug, Clone, Copy)]
struct DynamicRamp {
    kind: Hairpin,
    start: u64,
    end: u64,
    from: u8,
    to: u8,
}

#[derive(Debug, Clone, Default)]
pub struct DynamicCurve(Vec<DynamicRamp>);

impl DynamicCurve {
    fn segment(&self, tick: u64) -> DynamicRamp {
        let n = self.0.partition_point(|r| r.start <= tick);
        self.0[n.saturating_sub(1)]
    }

    pub fn level(&self, tick: u64) -> f32 {
        let r = self.segment(tick);
        let elapsed = tick.clamp(r.start, r.end) - r.start;
        let fraction = elapsed as f32 / (r.end - r.start).max(1) as f32;
        f32::from(r.from) * (1. - fraction) + f32::from(r.to) * fraction
    }

    fn push_beat(&mut self, beat: &crate::Beat, t: u64, len: u64) {
        let kind = beat.effects.hairpin;
        let written = beat.dynamic_velocity().max(1);
        if let Some(line) = self.0.last_mut() {
            if kind == Some(line.kind) && (beat.notes.is_empty() || written == line.from) {
                line.end = t + len;
                return;
            }
            // The first sounding beat after a wedge supplies its target.
            if !beat.notes.is_empty()
                && match line.kind {
                    Hairpin::Crescendo => written > line.from,
                    Hairpin::Decrescendo => written < line.from,
                }
            {
                line.to = written;
            }
        }
        // Adjacent wedges share a curve so a single tie can swell and recede.
        if let Some(kind) = kind
            && !beat.notes.is_empty()
        {
            self.0.push(DynamicRamp {
                kind,
                start: t,
                end: t + len,
                from: written,
                to: written,
            });
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Performance {
    pub master_mix: crate::Automation,
    pub track_mix: Vec<(usize, crate::Automation)>,
    pub bars: Vec<PlayedBar>,
    pub tempo: Vec<TempoPoint>,
    pub tracks: Vec<PerfTrack>,
    /// Notes of unmuted tracks, sorted by start tick.
    pub notes: Vec<PerfNote>,
    /// Absolute performance ticks and pitch offsets in quarter tones.
    pub bends: Vec<Vec<PitchPoint>>,
    /// One bridge per track, shared by every voice and strings still ringing.
    pub whammy: Vec<Vec<PitchPoint>>,
    pub ramps: Vec<DynamicCurve>,
}

const MAX_PLAYED_BARS: usize = 100_000;

/// Expands repeats, alternate endings and directions into the order bars are played.
///
/// Each closing repeat bar keeps its own play counter (as Guitar Pro does), so several closing
/// bars that share one opening bar always terminate. Alternate endings are chosen by the pass
/// number through the current repeated section.
pub fn play_order(score: &Score) -> Vec<usize> {
    let bars = &score.master_bars;
    let mut order = Vec::new();
    let mut counts = vec![0u8; bars.len()];
    let mut i = 0;
    // Match nested repeats on the written score. Additional closes reuse the last opening.
    let mut openings = Vec::new();
    let mut starts = vec![0; bars.len()];
    let mut last_start = 0;
    let mut endings: Vec<_> = bars.iter().map(|b| b.alternate_endings).collect();
    let mut section = 0;
    for (index, bar) in bars.iter().enumerate() {
        if bar.repeat_start {
            section = index;
            openings.push(index);
        }
        if bar.repeat_end.is_some() {
            last_start = openings.pop().unwrap_or(last_start);
            starts[index] = last_start;
            // An ending extends through the unmarked bars up to its closing repeat.
            for b in section + 1..=index {
                if endings[b] == 0 {
                    endings[b] = endings[b - 1];
                }
            }
            section = index + 1;
        }
    }
    let mut pass: u8 = 1;
    let mut outer_pass = vec![1; bars.len()];
    let mut jumped_to = None;
    while i < bars.len() && order.len() < MAX_PLAYED_BARS {
        let mb = &bars[i];
        if mb.repeat_start && jumped_to != Some(i) {
            outer_pass[i] = pass;
            pass = 1;
        }
        jumped_to = None;
        if endings[i] != 0 && pass <= 8 && endings[i] & (1 << (pass - 1)) == 0 {
            i += 1;
            continue;
        }
        order.push(i);
        if let Some(total) = mb.repeat_end {
            counts[i] += 1;
            if counts[i] < total {
                pass = pass.saturating_add(1);
                i = starts[i];
                jumped_to = Some(i);
                continue;
            }
            counts[i] = 0;
            pass = outer_pass[starts[i]];
        }
        i += 1;
    }
    if bars.iter().all(|b| b.directions.is_empty()) {
        return order;
    }
    follow_directions(score, &order)
}

fn follow_directions(score: &Score, order: &[usize]) -> Vec<usize> {
    use crate::Direction::*;
    let bars = &score.master_bars;
    let has = |i: usize, d| bars[i].directions.contains(&d);
    let jumps = || {
        bars.iter()
            .flat_map(|bar| &bar.directions)
            .filter_map(|d| d.return_jump())
    };
    let wait_for_segno = jumps().any(|(to, _)| to == Some(Segno));
    let wait_for_coda = jumps().any(|(_, until)| until == Some(Coda));
    let wait_for_double = jumps().any(|(_, until)| until == Some(DoubleCoda));
    let mut last = vec![0; bars.len()];
    for (pos, &bar) in order.iter().enumerate() {
        last[bar] = pos;
    }
    let mut used = vec![false; bars.len()];
    let mut played = Vec::new();
    let mut pos = 0;
    let mut returned = false;
    let mut took_segno = false;
    let mut until = None;
    while pos < order.len() && played.len() < MAX_PLAYED_BARS {
        let i = order[pos];
        played.push(i);
        if returned && has(i, Fine) && (until == Some(Fine) || (until.is_none() && pos == last[i]))
        {
            break;
        }
        // To Coda can exit a repeat on its first pass. An explicit "al" arms it only on return.
        let coda = if has(i, DaCoda) && (until == Some(Coda) || (!wait_for_coda && until.is_none()))
        {
            Some(Coda)
        } else if has(i, DaDoubleCoda)
            && (until == Some(DoubleCoda) || (!wait_for_double && until.is_none()))
        {
            Some(DoubleCoda)
        } else {
            None
        };
        if let Some(target) = coda
            && let Some(offset) = order[pos + 1..]
                .iter()
                .position(|&b| b > i && has(b, target))
        {
            pos += offset + 1;
            until = None;
            continue;
        }
        // Take each written return once, on its last pass. An absent sign never jumps to bar 1.
        if pos == last[i] && !used[i] {
            let jump = bars[i].directions.iter().find_map(|d| {
                let (to, al) = d.return_jump()?;
                if to == Some(SegnoSegno) && wait_for_segno && !took_segno {
                    return None;
                }
                let next = match to {
                    Some(target) => order[..pos]
                        .iter()
                        .rposition(|&b| b < i && has(b, target))?,
                    None => order[..pos]
                        .iter()
                        .position(|&b| !score.anacrusis || b != 0)?,
                };
                Some((next, to, al))
            });
            if let Some((next, to, al)) = jump {
                used[i] = true;
                returned = true;
                took_segno |= to == Some(Segno);
                until = al;
                pos = next;
                continue;
            }
        }
        pos += 1;
    }
    played
}

fn ticks_to_secs(ticks: u64, bpm: f64) -> f64 {
    ticks as f64 / TICKS_PER_QUARTER as f64 * 60.0 / bpm
}

impl crate::Track {
    /// Velocity added at the written beat, before a chord is spread across strings.
    pub fn accentuation_at(&self, m: &crate::MasterBar, played_ticks: u32, tick: u32) -> u8 {
        if self.auto_accentuation == 0 || self.is_percussion() || m.free_time {
            return 0;
        }
        let ticks = m.ticks();
        // Align a pickup to the end of its nominal measure.
        let tick = tick.saturating_add(ticks.saturating_sub(played_ticks));
        // shortcut: approximate GP's five levels with four velocity units per step.
        let gain = self.auto_accentuation.min(5) * 4;
        if tick == 0 {
            return gain;
        }
        let meter = m.time_signature;
        let groups = if meter.denominator >= 8 && meter.numerator.is_multiple_of(3) {
            meter.numerator / 3
        } else if meter.numerator >= 4 && meter.numerator.is_multiple_of(2) {
            meter.numerator / 2
        } else {
            1
        };
        if groups > 1 && tick < ticks && tick.is_multiple_of((ticks / u32::from(groups)).max(1)) {
            gain / 2
        } else {
            0
        }
    }
}

impl Performance {
    /// Builds the performance. `muted` overrides the score's mute/solo flags per track.
    pub fn build(score: &Score, muted: &[bool]) -> Self {
        let mut bars = Vec::new();
        let mut tick = 0u64;
        for b in play_order(score) {
            let ticks = score.played_ticks(b);
            bars.push(PlayedBar {
                bar: b,
                start: tick,
                ticks,
            });
            tick += ticks as u64;
        }

        let mut tempo = vec![TempoPoint {
            tick: 0,
            time: 0.0,
            bpm: score.tempo.max(1) as f64,
        }];
        // A return to an earlier bar must not carry a later tempo back to the target.
        let mut bpm = tempo[0].bpm;
        let entry: Vec<_> = score
            .master_bars
            .iter()
            .map(|bar| {
                let before = bpm;
                if let Some(change) = bar.tempo_changes.last() {
                    bpm = change.bpm;
                }
                before
            })
            .collect();
        for (index, pb) in bars.iter().enumerate() {
            let changes = &score.master_bars[pb.bar].tempo_changes;
            let reset = (index > 0
                && bars[index - 1].bar >= pb.bar
                && changes.first().is_none_or(|c| c.tick != 0)
                && entry[pb.bar] != tempo.last().unwrap().bpm)
                .then(|| crate::TempoChange {
                    tick: 0,
                    bpm: entry[pb.bar],
                });
            for change in reset.iter().chain(changes) {
                let tick = pb.start + change.tick.min(pb.ticks) as u64;
                let bpm = change.bpm.clamp(1.0, 2000.0);
                let last = *tempo.last().unwrap();
                if tick == last.tick {
                    tempo.last_mut().unwrap().bpm = bpm;
                } else if tick > last.tick {
                    let time = last.time + ticks_to_secs(tick - last.tick, last.bpm);
                    tempo.push(TempoPoint { tick, time, bpm });
                }
            }
        }

        let any_solo = score.tracks.iter().any(|t| t.solo);
        let tracks = score
            .tracks
            .iter()
            .enumerate()
            .map(|(i, t)| PerfTrack {
                channel: if t.is_percussion() {
                    9
                } else {
                    t.midi.channel.min(15)
                },
                program: t.midi.program.min(127),
                bank: t.midi.bank.min(127),
                volume: t.midi.volume.min(127),
                pan: t.midi.pan.min(127),
                equalizer: t.equalizer,
                palm_intensity: t.palm_intensity.min(100),
                automated_volume: !t.automation.volume.is_empty(),
                muted: muted
                    .get(i)
                    .copied()
                    .unwrap_or(t.mute || (any_solo && !t.solo)),
            })
            .collect();

        let mut perf = Performance {
            master_mix: score.automation.clone(),
            track_mix: score
                .tracks
                .iter()
                .enumerate()
                .filter(|(_, t)| !t.automation.is_empty())
                .map(|(i, t)| (i, t.automation.clone()))
                .collect(),
            bars,
            tempo,
            tracks,
            notes: Vec::new(),
            bends: Vec::new(),
            whammy: vec![Vec::new(); score.tracks.len()],
            ramps: Vec::new(),
        };
        for ti in 0..score.tracks.len() {
            if !perf.tracks[ti].muted {
                perf.add_track_notes(score, ti);
            }
        }
        perf.notes.sort_by_key(|n| (n.start, n.track, n.key));
        perf
    }

    fn pedal_events(&self, track: &crate::Track) -> Vec<(u64, bool)> {
        let mut events = Vec::new();
        if track.is_percussion() || track.bars.iter().all(|b| b.pedal.is_empty()) {
            return events;
        }
        let mut down = false;
        let mut entry = Vec::with_capacity(track.bars.len());
        for bar in &track.bars {
            entry.push(down);
            if let Some(mark) = bar.pedal.last() {
                down = mark.down;
            }
        }
        let mut next = 0;
        for pb in &self.bars {
            let Some(bar) = track.bars.get(pb.bar) else {
                continue;
            };
            // A repeat or jump starts with the pedal state written at its destination.
            if next != pb.bar {
                events.push((pb.start, entry[pb.bar]));
            }
            next = pb.bar + 1;
            for mark in &bar.pedal {
                events.push((pb.start + u64::from(mark.tick(pb.ticks)), mark.down));
            }
        }
        events
    }

    fn add_track_notes(&mut self, score: &Score, ti: usize) {
        let track = &score.tracks[ti];
        let channel = self.tracks[ti].channel;
        let piano = track.piano_mode && !track.is_percussion();
        let mut pending = Vec::new();
        let mut gestures = Vec::new();
        let mut rests = Vec::new();
        let mut open: Vec<Option<usize>> = Vec::new();
        for pb in &self.bars {
            let Some(bar) = track.bars.get(pb.bar) else {
                continue;
            };
            open.resize(bar.voices.len(), None);
            for (vi, voice) in bar.voices.iter().enumerate() {
                let mut t = pb.start;
                let mut written = 0;
                for beat in &voice.beats {
                    // Grace timing borrows from the main beat without taking its metrical accent.
                    let boost = if track.auto_accentuation == 0
                        || beat.empty
                        || beat.effects.grace.is_some()
                    {
                        0
                    } else {
                        let boost =
                            track.accentuation_at(&score.master_bars[pb.bar], pb.ticks, written);
                        written = written.saturating_add(beat.duration.ticks());
                        boost
                    };
                    let len = beat.ticks() as u64;
                    if track.kind == crate::TrackKind::Fretted && len > 0 {
                        // One body strike per beat, independent of string bends and brush timing.
                        if let Some(hit) = beat.effects.golpe {
                            self.notes.push(PerfNote {
                                track: ti,
                                channel: 9,
                                // shortcut: use GM percussion until body samples are available.
                                key: match hit {
                                    crate::Golpe::Finger => 76,
                                    crate::Golpe::Thumb => 61,
                                },
                                velocity: beat.dynamic_velocity().saturating_add(boost).min(127),
                                attack: Attack::Pick,
                                onset: t,
                                start: t,
                                end: t + len.min(u64::from(TICKS_PER_QUARTER) / 8),
                                ramp: None,
                                let_ring: false,
                                held_from: None,
                                palm_at: None,
                                fade: None,
                                bend: None,
                                slide_in: Glide::default(),
                                slide_out: Glide::default(),
                                slur: None,
                            });
                        }
                        if beat.effects.dead_slapped {
                            rests.push(t);
                            t += len;
                            continue;
                        }
                    }
                    if !track.is_percussion()
                        && len > 0
                        && let Some(curve) = beat.effects.tremolo_bar.as_ref()
                        && !curve.points.is_empty()
                    {
                        gestures.push((t, len, curve));
                    }
                    if track.auto_let_ring && beat.is_rest() && len > 0 {
                        rests.push(t);
                    }
                    if open[vi].is_none()
                        && beat.effects.hairpin.is_some()
                        && !beat.notes.is_empty()
                    {
                        open[vi] = Some(self.ramps.len());
                        self.ramps.push(DynamicCurve::default());
                    }
                    if let Some(id) = open[vi] {
                        self.ramps[id].push_beat(beat, t, len);
                        if beat.effects.hairpin.is_none() && !beat.notes.is_empty() {
                            open[vi] = None;
                        }
                    }
                    let ramp = open[vi];
                    let first = pending.len();
                    for note in &beat.notes {
                        // An X anchors a standalone pick scrape, with no pitched attack.
                        if note.dead && note.effects.slides.iter().any(SlideKind::is_scrape) {
                            continue;
                        }
                        let mut note_len =
                            (len as f64 * note.duration_percent.clamp(0.05, 1.0) as f64) as u64;
                        if note.dead {
                            note_len = note_len.min(TICKS_PER_QUARTER as u64 / 8);
                        } else if note.effects.palm_mute || note.effects.staccato {
                            note_len /= 2;
                        }
                        // The beat's dynamic drives all its notes.
                        let base = beat
                            .dynamic
                            .unwrap_or(note.velocity)
                            .saturating_add(boost)
                            .min(127);
                        let velocity = if note.ghost { base / 2 } else { base };
                        let pitched = !note.dead && !track.is_percussion();
                        pending.push(Pending {
                            attack: Attack::of(track, beat, note),
                            legato: beat.effects.legato,
                            signature: score.master_bars[pb.bar].key_signature.accidentals,
                            voice: vi,
                            string: note.string,
                            key: track.pitch_of(note),
                            finger: if pitched && note.effects.vibrato {
                                if note.effects.wide_vibrato { 100 } else { 40 }
                            } else {
                                0
                            },
                            arm: if pitched && beat.effects.vibrato {
                                if beat.effects.wide_vibrato { 100 } else { 35 }
                            } else {
                                0
                            },
                            pitched: pitched.then_some(note),
                            slide_in: Glide::default(),
                            slide_out: Glide::default(),
                            slur: None,
                            beat_end: t + len,
                            curve: None,
                            repeat: if note.dead || note.tie {
                                None
                            } else if let Some(tr) = note.effects.trill {
                                let aux = crate::Note::new(note.string, tr.fret);
                                Some((tr.speed.ticks(), track.pitch_of(&aux), t + len))
                            } else {
                                note.effects
                                    .tremolo_picking
                                    .map(|d| (d.ticks(), track.pitch_of(note), t + len))
                            },
                            onset: t,
                            start: t,
                            end: t + note_len.max(1),
                            velocity: velocity.clamp(1, 127),
                            accent: note.accent,
                            ramp,
                            fade: beat.effects.fading(),
                            tie: note.tie,
                            let_ring: pitched
                                && (note.effects.let_ring
                                    || (track.auto_let_ring
                                        && !note.effects.palm_mute
                                        && !note.effects.staccato)),
                            palm_at: (pitched && note.effects.palm_mute).then_some(t),
                        });
                    }
                    if beat.effects.rasgueado && !track.is_percussion() {
                        let index = usize::from(beat.effects.rasgueado_pattern.unwrap_or(0));
                        let pattern = crate::RASGUEADOS.get(index).copied().unwrap_or("ii_1");
                        let fingers = pattern.split('_').next().unwrap().as_bytes();
                        let original = pending.split_off(first);
                        let count = fingers.len() as u64;
                        let units = if pattern.ends_with("_2") { 4 } else { count };
                        for (i, &finger) in fingers.iter().enumerate() {
                            let start = t + len * i as u64 / units;
                            let end = if i + 1 == fingers.len() {
                                t + len
                            } else {
                                t + len * (i + 1) as u64 / units
                            };
                            if start >= end {
                                continue;
                            }
                            let at = pending.len();
                            for mut q in original.iter().copied() {
                                if q.tie && i > 0 {
                                    continue;
                                }
                                q.onset = start;
                                q.start = start;
                                q.beat_end = end;
                                q.end = end;
                                q.repeat = None;
                                pending.push(q);
                            }
                            let up = match index {
                                0 | 2 | 3 | 14 | 16 => i + 1 == fingers.len(),
                                4..=9 => i == 0 || finger == b'p',
                                12 => i == 1,
                                _ => false,
                            };
                            let dir = if up {
                                crate::StrokeDirection::Up
                            } else {
                                crate::StrokeDirection::Down
                            };
                            spread(
                                &mut pending[at..],
                                dir,
                                crate::StrokeTiming {
                                    ticks: ((end - start) / 3).min(48) as u32,
                                    start: 100,
                                },
                                end - start,
                                piano,
                            );
                        }
                    } else if let Some(stroke) = beat.effects.stroke {
                        let timing = beat.effects.stroke_timing.unwrap_or(crate::StrokeTiming {
                            ticks: stroke.duration.ticks(),
                            start: 100,
                        });
                        spread(&mut pending[first..], stroke.direction, timing, len, piano);
                    } else if track.auto_brush && !track.is_percussion() && beat.notes.len() > 1 {
                        let direction = match beat.effects.pick_stroke {
                            crate::StrokeDirection::Up => crate::StrokeDirection::Up,
                            _ => crate::StrokeDirection::Down,
                        };
                        // shortcut: use a 24 ms sweep at normal speed, bounded for short beats.
                        let ticks = self
                            .tick_at_time(self.time_at_tick(t) + 0.024)
                            .saturating_sub(t)
                            .min(len / 4);
                        spread(
                            &mut pending[first..],
                            direction,
                            crate::StrokeTiming {
                                ticks: ticks as u32,
                                start: 100,
                            },
                            len,
                            piano,
                        );
                    }
                    t += len;
                }
            }
        }

        // Merge ties into the note they continue, and extend let-ring notes to the next note
        // on the same string.
        pending.sort_by_key(|n| (n.onset, n.voice, n.string));

        // Simultaneous markings describe one bridge motion. Prefer the first written voice.
        gestures.sort_by_key(|g| g.0);
        gestures.dedup_by_key(|g| g.0);
        let line = &mut self.whammy[ti];
        for (start, len, curve) in gestures {
            let point = |tick, value, arm| PitchPoint {
                tick,
                value,
                arm,
                finger: 0,
            };
            let end = start + len;
            line.truncate(line.partition_point(|p| p.tick <= start));
            // Duplicate boundary ticks make changes instantaneous across an unmarked gap.
            line.push(point(start, 0, 0));
            line.push(point(start, curve.points[0].value, 0));
            for p in &curve.points {
                let tick = start + len * u64::from(p.position.min(60)) / 60;
                if tick >= line.last().unwrap().tick {
                    line.push(point(tick, p.value, if p.vibrato { 35 } else { 0 }));
                }
            }
            line.push(PitchPoint {
                tick: end,
                ..*line.last().unwrap()
            });
            line.push(point(end, 0, 0));
        }
        let mut merged: Vec<Pending> = Vec::with_capacity(pending.len());
        let mut last: HashMap<(usize, u8), usize> = HashMap::new();
        for mut n in pending {
            // Capture each written duration after strumming, before merging tied notes.
            let frets = track.available_frets();
            n.slide_in = n.slide(true, frets);
            n.slide_out = n.slide(false, frets);
            let slot = (n.voice, n.string);
            if let Some(&i) = last.get(&slot) {
                if n.tie && merged[i].key == n.key {
                    // A tied continuation changes the sounding string, without a second attack.
                    n.append_bend(&mut self.bends, &mut merged[i].curve);
                    merged[i].end = merged[i].end.max(n.end);
                    merged[i].ramp = merged[i].ramp.or(n.ramp);
                    // A tied string sounds once. Its first fade spans the entire sustain.
                    merged[i].fade = merged[i].fade.or(n.fade);
                    // An explicitly shortened continuation ends automatic resonance.
                    if track.auto_let_ring {
                        merged[i].let_ring = n.let_ring && merged[i].palm_at.is_none();
                    } else {
                        merged[i].let_ring |= n.let_ring;
                    }
                    merged[i].palm_at = merged[i].palm_at.or(n.palm_at);
                    merged[i].beat_end = n.beat_end;
                    merged[i].pitched = n.pitched;
                    merged[i].slide_out = n.slide_out;
                    continue;
                }
                // An anticipated stroke reattacks the same string before the bar line.
                if n.start < n.onset && !piano {
                    n.start = n.start.max(merged[i].start + 1);
                    n.end = n.end.max(n.start + 1);
                    merged[i].end = merged[i].end.min(n.start);
                }
                // Use the unsorted track offset only as a unique slur id, never as an event index.
                merged[i].connect(&mut n, self.notes.len() + i);
                if !piano && merged[i].let_ring {
                    merged[i].end = merged[i].end.max(n.start);
                }
            }
            let mut curve = None;
            n.append_bend(&mut self.bends, &mut curve);
            n.curve = curve;
            last.insert(slot, merged.len());
            merged.push(n);
        }
        // A string with no later pick can still ring over the remaining bars.
        let end = self.total_ticks();
        if piano {
            // Resolve written ties by string first. Only then can one key replace two unisons.
            merged.sort_by_key(|n| (n.key, n.onset, n.start));
            merged.dedup_by(|later, first| {
                if (later.key, later.onset) != (first.key, first.onset) {
                    return false;
                }
                first.end = first.end.max(later.end);
                first.beat_end = first.beat_end.max(later.beat_end);
                first.let_ring |= later.let_ring;
                true
            });
            let mut previous: Option<&mut Pending<'_>> = None;
            for n in &mut merged {
                if let Some(prev) = previous
                    && prev.key == n.key
                {
                    // Two opposing rolls can meet on the same key at the same tick.
                    n.start = n.start.max(prev.start + 1);
                    n.end = n.end.max(n.start + 1);
                    prev.end = prev.end.min(n.start);
                }
                if n.let_ring {
                    n.end = n.end.max(end);
                }
                previous = Some(n);
            }
        } else {
            for &i in last.values() {
                if merged[i].let_ring {
                    merged[i].end = merged[i].end.max(end);
                }
            }
        }
        // Split after brush offsets and ties. Only the final attack may ring past the beat.
        let pedal = self.pedal_events(track);
        rests.sort_unstable();
        for mut n in merged {
            // A printed rest ends automatic sustain across strings, never a written tie.
            if n.let_ring
                && n.end > n.beat_end
                && let Some(&stop) = rests.get(rests.partition_point(|&t| t < n.beat_end))
            {
                n.end = n.end.min(stop);
            }
            // Subdivisions and staggered chords have independent attack times.
            let attack = |mut e: PerfNote| {
                if let Some(id) = e.ramp {
                    let line = &self.ramps[id];
                    let scale = line.level(e.start) / f32::from(line.segment(e.onset).from);
                    e.velocity = (f32::from(e.velocity) * scale).round().clamp(1., 127.) as u8;
                }
                // shortcut: use one or two dynamic steps until calibrated against GP playback.
                let boost = match n.accent {
                    crate::Accent::None => 0,
                    crate::Accent::Normal => 16,
                    crate::Accent::Heavy => 32,
                };
                e.velocity = e.velocity.saturating_add(boost).min(127);
                if !pedal.is_empty() && n.pitched.is_some() {
                    // Release the preceding keys before pressing the pedal on a new beat.
                    let i = pedal.partition_point(|&(tick, _)| tick < e.end);
                    if i > 0 && pedal[i - 1].1 {
                        let stop = pedal.get(i).map_or(end, |p| p.0);
                        if stop > e.end {
                            e.held_from = Some(e.end);
                            e.end = stop;
                        }
                    }
                }
                e
            };
            let mut event = PerfNote {
                attack: n.attack,
                track: ti,
                channel,
                key: n.key,
                velocity: n.velocity,
                ramp: n.ramp,
                let_ring: n.let_ring,
                held_from: None,
                palm_at: n.palm_at.map(|at| if at == n.onset { n.start } else { at }),
                fade: n.fade.map(|kind| FadeSpan {
                    kind,
                    start: n.start,
                    end: n.end,
                }),
                onset: n.onset,
                bend: n.curve,
                slide_in: n.slide_in,
                slide_out: n.slide_out,
                slur: n.slur,
                start: n.start,
                end: n.end,
            };
            let ornament = n.pitched.map_or(0, |q| q.effects.ornament);
            if ornament != 0 && !n.tie && n.end > n.start + 3 {
                let line = crate::staff::diatonic(i32::from(n.key), n.signature);
                let neighbor = |delta| {
                    crate::staff::letter_midi(line + delta, n.signature).clamp(0, 127) as u8
                };
                let (up, down) = (neighbor(1), neighbor(-1));
                let prefix: &[u8] = match ornament {
                    1 => &[n.key, up],
                    2 => &[n.key, down],
                    3 => &[up, n.key, down],
                    _ => &[down, n.key, up],
                };
                let step = ((n.end - n.start) / (prefix.len() as u64 + 1)).min(90);
                for &key in prefix {
                    let end = event.start + step;
                    self.notes.push(attack(PerfNote { key, end, ..event }));
                    event.start = end;
                }
            } else if let Some((ticks, alternate, until)) = n.repeat {
                let step = u64::from(ticks.max(1));
                let out = event.slide_out;
                event.slide_out = Glide::default();
                while event.start + step < n.end.min(until) {
                    let next = event.start + step;
                    self.notes.push(attack(PerfNote { end: next, ..event }));
                    event.start = next;
                    event.slide_in = Glide::default();
                    event.key = if event.key == n.key { alternate } else { n.key };
                }
                event.slide_out = out;
            }
            self.notes.push(attack(event));
        }
    }

    pub fn total_ticks(&self) -> u64 {
        self.bars.last().map_or(0, |b| b.start + b.ticks as u64)
    }

    pub fn duration(&self) -> f64 {
        self.time_at_tick(self.total_ticks())
    }

    pub fn time_at_tick(&self, tick: u64) -> f64 {
        let i = self.tempo.partition_point(|s| s.tick <= tick);
        let s = self.tempo[i.saturating_sub(1)];
        s.time + ticks_to_secs(tick - s.tick, s.bpm)
    }

    pub fn tick_at_time(&self, time: f64) -> u64 {
        let i = self.tempo.partition_point(|s| s.time <= time);
        let s = self.tempo[i.saturating_sub(1)];
        s.tick + ((time - s.time).max(0.0) * s.bpm / 60.0 * TICKS_PER_QUARTER as f64) as u64
    }
}

#[derive(Debug, Clone, Copy)]
struct Pending<'a> {
    attack: Attack,
    legato: bool,
    signature: i8,
    pitched: Option<&'a crate::Note>,
    slide_in: Glide,
    slide_out: Glide,
    slur: Option<usize>,
    beat_end: u64,
    finger: u8,
    arm: u8,
    curve: Option<usize>,
    voice: usize,
    string: u8,
    key: u8,
    onset: u64,
    start: u64,
    end: u64,
    velocity: u8,
    accent: crate::Accent,
    ramp: Option<usize>,
    fade: Option<Fading>,
    tie: bool,
    let_ring: bool,
    palm_at: Option<u64>,
    repeat: Option<(u32, u8, u64)>,
}

impl Pending<'_> {
    fn slide(&self, incoming: bool, frets: u8) -> Glide {
        let Some(note) = self.pitched else {
            return Glide::default();
        };
        // shortcut: GP gives no free-slide interval or timing. Use three frets over
        // a third of the beat until calibrated against a reference recording.
        let semitones = note
            .effects
            .slides
            .iter()
            .find_map(|kind| match (incoming, kind) {
                (true, SlideKind::IntoFromBelow) | (false, SlideKind::OutDown) => {
                    Some(-(note.fret.min(3) as i8))
                }
                (true, SlideKind::IntoFromAbove) | (false, SlideKind::OutUp) => {
                    Some(frets.saturating_sub(note.fret).min(3) as i8)
                }
                _ => None,
            })
            .unwrap_or(0);
        Glide {
            semitones,
            ticks: (self.end.saturating_sub(self.start) / 3).max(1) as u32,
        }
    }

    fn connect(&mut self, next: &mut Self, id: usize) {
        let Some(note) = self.pitched else { return };
        if next.pitched.is_none()
            || next.tie
            || self.beat_end != next.onset
            || self.end < next.onset.min(next.start)
            || next.start <= self.start
            || self.repeat.is_some()
            || next.repeat.is_some()
        {
            return;
        }
        let slides = &note.effects.slides;
        let legato = slides.contains(&SlideKind::Legato);
        let shift = slides.contains(&SlideKind::Shift);
        if legato || shift {
            self.slide_out.semitones = next.key as i8 - self.key as i8;
        }
        if legato || shift || note.effects.hammer_pull || self.legato {
            self.end = next.start;
            if !shift {
                next.slur = Some(*self.slur.get_or_insert(id));
            }
        }
    }

    fn append_bend(&self, curves: &mut Vec<Vec<PitchPoint>>, index: &mut Option<usize>) {
        let points = self
            .pitched
            .and_then(|n| n.effects.bend.as_ref())
            .map_or(&[][..], |b| b.points.as_slice());
        if points.is_empty() && self.finger == 0 && self.arm == 0 && index.is_none() {
            return;
        }
        let idx = *index.get_or_insert_with(|| {
            curves.push(Vec::new());
            curves.len() - 1
        });
        let line = &mut curves[idx];
        let start = self.start;
        let previous = line.last().copied();
        if let Some(last) = previous {
            if last.tick < start {
                line.push(PitchPoint {
                    tick: start,
                    ..last
                });
            }
        } else if self.tie {
            // The envelope may start on a continuation. Leave the original attack unbent.
            line.push(PitchPoint {
                tick: start,
                value: 0,
                finger: 0,
                arm: 0,
            });
        }
        let value = points
            .first()
            .map_or_else(|| previous.map_or(0, |p| p.value), |p| p.value);
        let first = PitchPoint {
            tick: start,
            value,
            finger: self.finger,
            arm: self.arm,
        };
        line.push(first);
        let len = self.beat_end.saturating_sub(start);
        for p in points {
            let tick = start + len * u64::from(p.position.min(60)) / 60;
            if line.last().is_none_or(|q| q.tick <= tick) {
                let finger = if p.vibrato {
                    self.finger.max(40)
                } else {
                    self.finger
                };
                line.push(PitchPoint {
                    tick,
                    value: p.value,
                    finger,
                    ..first
                });
            }
        }
    }
}

fn spread(
    notes: &mut [Pending<'_>],
    direction: crate::StrokeDirection,
    timing: crate::StrokeTiming,
    len: u64,
    piano: bool,
) {
    // String 0 is the high E. A keyboard orders the same gesture by descending pitch.
    notes.sort_by_key(|n| if piano { u8::MAX - n.key } else { n.string });
    let mut previous = None;
    let attacks = notes
        .iter()
        .filter(|n| !n.tie)
        .filter(|n| !piano || previous.replace(n.key) != Some(n.key))
        .count();
    if attacks < 2 || direction == crate::StrokeDirection::None {
        return;
    }
    if direction == crate::StrokeDirection::Down {
        notes.reverse();
    }
    let span = u64::from(timing.ticks).min(len.saturating_sub(1));
    let early = span * u64::from(100u8.saturating_sub(timing.start)) / 100;
    let mut offset = 0;
    previous = None;
    for n in notes.iter_mut().filter(|n| !n.tie) {
        if previous.is_some() && (!piano || previous != Some(n.key)) {
            offset += 1;
        }
        previous = Some(n.key);
        let gate = n.end - n.onset;
        n.start = n.onset.saturating_sub(early) + span * offset / (attacks - 1) as u64;
        // Measure short articulations from the actual pick, without crossing the next beat.
        if gate < len {
            n.end = (n.start + gate).min(n.onset + len).max(n.start + 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    fn score_with_bars(bars: Vec<MasterBar>) -> Score {
        let track = Track {
            strings: vec![64, 59, 55, 50, 45, 40],
            bars: bars
                .iter()
                .map(|_| Bar {
                    voices: vec![Voice {
                        beats: vec![Beat {
                            duration: Duration::new(DurationValue::Whole),
                            notes: vec![Note::new(0, 0)],
                            ..Beat::default()
                        }],
                    }],
                    ..Default::default()
                })
                .collect(),
            ..Track::default()
        };
        Score {
            tempo: 120,
            master_bars: bars,
            tracks: vec![track],
            ..Score::default()
        }
    }

    #[test]
    fn repeats_and_alternate_endings() {
        let bars = vec![
            MasterBar::default(),
            MasterBar {
                repeat_start: true,
                ..MasterBar::default()
            },
            MasterBar {
                alternate_endings: 0b01,
                repeat_end: Some(2),
                ..MasterBar::default()
            },
            MasterBar {
                alternate_endings: 0b10,
                ..MasterBar::default()
            },
            MasterBar::default(),
        ];
        assert_eq!(play_order(&score_with_bars(bars)), vec![0, 1, 2, 1, 3, 4]);
    }

    #[test]
    fn two_closing_repeats_share_one_opening() {
        let bars = vec![
            MasterBar {
                repeat_start: true,
                ..MasterBar::default()
            },
            MasterBar {
                repeat_end: Some(2),
                ..MasterBar::default()
            },
            MasterBar {
                repeat_end: Some(2),
                ..MasterBar::default()
            },
            MasterBar::default(),
        ];
        assert_eq!(
            play_order(&score_with_bars(bars)),
            vec![0, 1, 0, 1, 2, 0, 1, 0, 1, 2, 3]
        );
    }

    #[test]
    fn tempo_changes_and_ties() {
        let mut score = score_with_bars(vec![MasterBar::default(); 2]);
        score.master_bars[1]
            .tempo_changes
            .push(TempoChange { tick: 0, bpm: 60.0 });
        let perf = Performance::build(&score, &[]);
        assert!((perf.duration() - 6.0).abs() < 1e-9);
        assert_eq!(perf.notes.len(), 2);
        score.tracks[0].bars[1].voices[0].beats[0].notes[0].tie = true;
        let perf = Performance::build(&score, &[]);
        assert_eq!(perf.notes.len(), 1);
        assert_eq!(perf.notes[0].end, 7680);
    }

    #[test]
    fn voices_play_together_with_their_own_durations_and_ties() {
        let mut score = score_with_bars(vec![MasterBar::default(); 2]);
        let note = |string: u8, value: DurationValue, tie: bool| Beat {
            duration: Duration::new(value),
            notes: vec![Note {
                tie,
                ..Note::new(string, 0)
            }],
            ..Beat::default()
        };
        let eighths = |string: u8| vec![note(string, DurationValue::Eighth, false); 8];
        // Voice 1: eight eighths per bar on string 0; voice 2: a whole bass note tied over the
        // barline on string 5, sustained under them.
        for (b, bar) in score.tracks[0].bars.iter_mut().enumerate().take(2) {
            bar.voices[0].beats = eighths(0);
            bar.voices.push(Voice {
                beats: vec![note(5, DurationValue::Whole, b == 1)],
            });
        }
        let perf = Performance::build(&score, &[]);
        let bass: Vec<_> = perf.notes.iter().filter(|n| n.key == 40).collect();
        assert_eq!(bass.len(), 1);
        assert_eq!((bass[0].start, bass[0].end), (0, 7680));
        assert_eq!(perf.notes.iter().filter(|n| n.key == 64).count(), 16);
        assert!(perf.notes.iter().all(|n| n.track == 0));
    }
}
