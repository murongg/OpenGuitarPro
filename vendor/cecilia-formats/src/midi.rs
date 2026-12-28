//! Standard MIDI File import and export.
//!
//! Export writes the score's performance (repeats expanded) as format 1 at 960 ticks per
//! quarter. Import quantises note onsets to a 32nd-note/triplet grid, builds bars from the time
//! signature events, and fingers guitar and bass parts onto standard tunings.

mod expression;
mod import;
mod wheel;
pub use import::{Import, Options, Part, read_midi};

use std::collections::BTreeMap;

use cecilia_core::performance::Performance;
use cecilia_core::*;

use crate::{Error, Result};

fn err(message: impl Into<String>) -> Error {
    Error::Parse {
        offset: 0,
        location: Some("midi".into()),
        message: message.into(),
    }
}

// ---------------------------------------------------------------- export

fn varlen(out: &mut Vec<u8>, mut v: u32) {
    let mut stack = [0u8; 5];
    let mut n = 0;
    loop {
        stack[n] = (v & 0x7F) as u8;
        n += 1;
        v >>= 7;
        if v == 0 {
            break;
        }
    }
    for i in (0..n).rev() {
        out.push(stack[i] | if i > 0 { 0x80 } else { 0 });
    }
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend(kind);
    out.extend((data.len() as u32).to_be_bytes());
    out.extend(data);
}

// SMF deltas have a four-byte limit. Empty text events carry longer silences.
fn delta(data: &mut Vec<u8>, mut ticks: u64) {
    const MAX: u64 = 0x0fff_ffff;
    while ticks > MAX {
        varlen(data, MAX as u32);
        data.extend([0xff, 0x01, 0]);
        ticks -= MAX;
    }
    varlen(data, ticks as u32);
}

/// Events at absolute ticks, encoded as a track chunk.
fn track_chunk(mut events: Vec<(u64, u8, Vec<u8>)>, end: u64) -> Vec<u8> {
    // Sort by tick, then priority (note-offs before note-ons at the same tick).
    events.sort_by_key(|e| (e.0, e.1));
    let mut data = Vec::new();
    let mut last = 0;
    for (tick, _, bytes) in events {
        delta(&mut data, tick - last);
        data.extend(bytes);
        last = tick;
    }
    delta(&mut data, end.saturating_sub(last));
    data.extend([0xFF, 0x2F, 0x00]);
    data
}

fn meta(kind: u8, data: &[u8]) -> Vec<u8> {
    let mut v = vec![0xFF, kind];
    varlen(&mut v, data.len() as u32);
    v.extend(data);
    v
}

/// Encodes a score as a format 1 Standard MIDI File.
pub fn write_midi(score: &Score) -> Result<Vec<u8>> {
    let perf = Performance::build(score, &vec![false; score.tracks.len()]);
    write_performance(score, &perf)
}

/// Write only the tracks active in this performance. Keep original indices for timing,
/// including pickup bars whose longest voice may belong to a muted track.
pub fn write_performance(score: &Score, perf: &Performance) -> Result<Vec<u8>> {
    if score.tracks.len() != perf.tracks.len()
        || perf.bars.iter().any(|pb| pb.bar >= score.master_bars.len())
    {
        return Err(err("performance does not match score"));
    }
    let count = perf.tracks.iter().filter(|t| !t.muted).count();
    let mut out = Vec::new();
    let mut header = Vec::new();
    header.extend(1u16.to_be_bytes());
    header.extend(
        u16::try_from(count + 1)
            .map_err(|_| err("too many tracks"))?
            .to_be_bytes(),
    );
    header.extend((TICKS_PER_QUARTER as u16).to_be_bytes());
    chunk(&mut out, b"MThd", &header);

    // Conductor track: title, tempo map, time and key signatures.
    let mut conductor = vec![(0, 0, meta(0x03, score.meta.title.as_bytes()))];
    for t in &perf.tempo {
        let us = (60_000_000.0 / t.bpm).round() as u32;
        if !(1..=0xFF_FFFF).contains(&us) {
            return Err(Error::Unsupported("MIDI tempo".into()));
        }
        conductor.push((t.tick, 1, meta(0x51, &us.to_be_bytes()[1..])));
    }
    let mut prev: Option<&MasterBar> = None;
    for pb in &perf.bars {
        let mb = &score.master_bars[pb.bar];
        if prev.is_none_or(|p| p.time_signature != mb.time_signature) {
            let ts = mb.time_signature;
            // Floored to a power of two; `time_signatures_lost` lets callers warn about it.
            let den = ts.denominator.max(1).ilog2() as u8;
            conductor.push((pb.start, 2, meta(0x58, &[ts.numerator, den, 24, 8])));
        }
        if prev.is_none_or(|p| p.key_signature != mb.key_signature) {
            let ks = mb.key_signature;
            conductor.push((
                pb.start,
                2,
                meta(0x59, &[ks.accidentals as u8, ks.minor as u8]),
            ));
        }
        if let Some(m) = &mb.marker {
            conductor.push((pb.start, 3, meta(0x06, m.title.as_bytes())));
        }
        prev = Some(mb);
    }
    let end = perf.total_ticks();
    chunk(&mut out, b"MTrk", &track_chunk(conductor, end));

    let mut channels = expression::Channels::new(score, perf)?;
    for (ti, t) in score.tracks.iter().enumerate() {
        if perf.tracks[ti].muted {
            continue;
        }
        let mut events = vec![(0, 0, meta(0x03, t.name.as_bytes()))];
        channels.write(&mut events, perf, t, ti)?;
        chunk(&mut out, b"MTrk", &track_chunk(events, end));
    }
    Ok(out)
}

// ---------------------------------------------------------------- import

struct RawNote {
    channel: u8,
    key: u8,
    velocity: u8,
    start: u64,
    end: u64,
}

#[derive(Default)]
struct RawTrack {
    pitch_wheel: bool,
    wheels: [wheel::Wheel; 16],
    name: String,
    programs: [Option<u8>; 16],
    notes: Vec<RawNote>,
}

struct Smf {
    format: u16,
    division: u32,
    end: u64,
    events: usize,
    tracks: Vec<RawTrack>,
    tempos: Vec<(u64, f64)>,
    time_signatures: Vec<(u64, TimeSignature)>,
    keys: Vec<(u64, KeySignature)>,
    title: Option<String>,
}

struct Bytes<'a> {
    data: &'a [u8],
    pos: usize,
}

impl Bytes<'_> {
    fn u8(&mut self) -> Result<u8> {
        let b = *self
            .data
            .get(self.pos)
            .ok_or_else(|| err("unexpected end of track"))?;
        self.pos += 1;
        Ok(b)
    }

    fn data_byte(&mut self) -> Result<u8> {
        let value = self.u8()?;
        if value > 127 {
            return Err(err("invalid MIDI data byte"));
        }
        Ok(value)
    }

    fn take(&mut self, n: usize) -> Result<&[u8]> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|&e| e <= self.data.len())
            .ok_or_else(|| err("unexpected end of track"))?;
        let s = &self.data[self.pos..end];
        self.pos = end;
        Ok(s)
    }

    fn varlen(&mut self) -> Result<u32> {
        let mut v = 0u32;
        for _ in 0..4 {
            let b = self.u8()?;
            v = (v << 7) | (b & 0x7F) as u32;
            if b & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err(err("invalid variable-length number"))
    }
}

fn parse(bytes: &[u8]) -> Result<Smf> {
    let mut r = Bytes {
        data: bytes,
        pos: 0,
    };
    if r.take(4)? != b"MThd" {
        return Err(err("not a MIDI file"));
    }
    let len = u32::from_be_bytes(r.take(4)?.try_into().unwrap()) as usize;
    let header = r.take(len)?;
    if header.len() < 6 {
        return Err(err("short header"));
    }
    let format = u16::from_be_bytes([header[0], header[1]]);
    let count = u16::from_be_bytes([header[2], header[3]]);
    if format > 1 || count == 0 || (format == 0 && count != 1) || count > 256 {
        return Err(err("expected SMF format 0 or 1"));
    }
    let division = u16::from_be_bytes([header[4], header[5]]);
    if division & 0x8000 != 0 || division == 0 {
        return Err(err("SMPTE time division is not supported"));
    }
    let mut smf = Smf {
        format,
        division: division as u32,
        end: 0,
        events: 0,
        tracks: vec![],
        tempos: vec![],
        time_signatures: vec![],
        keys: vec![],
        title: None,
    };
    while r.pos + 8 <= bytes.len() {
        let kind: [u8; 4] = r.take(4)?.try_into().unwrap();
        let len = u32::from_be_bytes(r.take(4)?.try_into().unwrap()) as usize;
        let data = r.take(len)?;
        if &kind == b"MTrk" {
            if smf.tracks.len() >= usize::from(count) {
                return Err(err("too many MIDI tracks"));
            }
            let track = parse_track(data, &mut smf)?;
            smf.tracks.push(track);
        }
    }
    if smf.tracks.len() != usize::from(count) {
        return Err(err("missing MIDI track"));
    }
    Ok(smf)
}

fn parse_track(data: &[u8], smf: &mut Smf) -> Result<RawTrack> {
    let mut r = Bytes { data, pos: 0 };
    let mut track = RawTrack::default();
    let mut tick = 0u64;
    let mut status = 0u8;
    // Sounding notes per (channel, key): start tick and velocity.
    let mut on: BTreeMap<(u8, u8), std::collections::VecDeque<(u64, u8)>> = BTreeMap::new();
    let first_track = smf.tracks.is_empty();
    while r.pos < data.len() {
        smf.events += 1;
        if smf.events > 1_000_000 {
            return Err(err("too many MIDI events"));
        }
        tick += r.varlen()? as u64;
        let mut b = r.u8()?;
        if b < 0x80 {
            // Running status: reuse the previous status byte.
            if status == 0 {
                return Err(err("data byte without status"));
            }
            r.pos -= 1;
            b = status;
        }
        match b {
            0xFF => {
                status = 0;
                let kind = r.u8()?;
                let len = r.varlen()? as usize;
                let d = r.take(len)?;
                match kind {
                    0x03 => {
                        if d.len() > 4096 {
                            return Err(err("track name too long"));
                        }
                        let name = String::from_utf8_lossy(d).trim().to_string();
                        if first_track && smf.title.is_none() {
                            smf.title = Some(name.clone());
                        }
                        track.name = name;
                    }
                    0x51 if d.len() != 3 || d == [0, 0, 0] => return Err(err("invalid tempo")),
                    0x58 if d.len() < 2 || d[0] == 0 || d[1] > 6 => {
                        return Err(err("unsupported meter"));
                    }
                    0x59 if d.len() != 2 || !(-7..=7).contains(&(d[0] as i8)) || d[1] > 1 => {
                        return Err(err("invalid key signature"));
                    }
                    0x51 => {
                        let us = u32::from_be_bytes([0, d[0], d[1], d[2]]);
                        smf.tempos.push((tick, 60_000_000.0 / us as f64));
                    }
                    0x58 => {
                        let ts = TimeSignature {
                            numerator: d[0],
                            denominator: 1 << d[1],
                        };
                        smf.time_signatures.push((tick, ts));
                    }
                    0x59 => {
                        smf.keys.push((
                            tick,
                            KeySignature {
                                accidentals: d[0] as i8,
                                minor: d[1] != 0,
                            },
                        ));
                    }
                    0x2F => break,
                    _ => {}
                }
            }
            0xF0 | 0xF7 => {
                status = 0;
                let len = r.varlen()? as usize;
                r.take(len)?;
            }
            _ => {
                status = b;
                let channel = b & 0x0F;
                match b & 0xF0 {
                    0x80 | 0x90 => {
                        let key = r.data_byte()?;
                        let vel = r.data_byte()?;
                        if b & 0xF0 == 0x90 && vel > 0 {
                            on.entry((channel, key)).or_default().push_back((tick, vel));
                        } else if let Some((start, velocity)) =
                            on.get_mut(&(channel, key)).and_then(|v| v.pop_front())
                        {
                            track.notes.push(RawNote {
                                channel,
                                key,
                                velocity,
                                start,
                                end: tick.max(start + 1),
                            });
                        }
                    }
                    0xA0 | 0xB0 | 0xE0 => {
                        track.pitch_wheel |= b & 0xf0 == 0xe0;
                        let a = r.data_byte()?;
                        let value = r.data_byte()?;
                        track.wheels[channel as usize].event(tick, b & 0xf0, a, value);
                    }
                    0xC0 => {
                        let p = r.data_byte()?;
                        track.programs[channel as usize].get_or_insert(p);
                    }
                    0xD0 => {
                        r.data_byte()?;
                    }
                    _ => return Err(err(format!("unknown status byte {b:#x}"))),
                }
            }
        }
    }
    // Close notes left sounding at the end of the track.
    for ((channel, key), starts) in on {
        for (start, velocity) in starts {
            track.notes.push(RawNote {
                channel,
                key,
                velocity,
                start,
                end: tick.max(start + 1),
            });
        }
    }
    smf.end = smf.end.max(tick);
    Ok(track)
}

/// Splits a tick length into note values (longest first), using dots and triplets.
pub(crate) fn durations_for(ticks: u32) -> Vec<Duration> {
    split_duration(ticks, true, true)
}

fn split_duration(mut ticks: u32, dotted: bool, triplets: bool) -> Vec<Duration> {
    let mut out = Vec::new();
    let mut candidates: Vec<Duration> = Vec::new();
    for v in DurationValue::ALL {
        candidates.push(Duration {
            value: v,
            dots: 1,
            tuplet: None,
        });
        candidates.push(Duration::new(v));
        candidates.push(Duration {
            value: v,
            dots: 0,
            tuplet: Some(Tuplet::TRIPLET),
        });
    }
    candidates.retain(|d| (dotted || d.dots == 0) && (triplets || d.tuplet.is_none()));
    candidates.sort_by_key(|d| std::cmp::Reverse(d.ticks()));
    while ticks > 0 {
        let Some(d) = candidates
            .iter()
            // Mixed straight and triplet grids can leave a 10-tick gap.
            .find(|d| {
                d.ticks() <= ticks
                    && d.ticks() > 0
                    && (!triplets
                        || ticks % 10 != 0
                        || ((ticks - d.ticks()) % 10 == 0 && ticks - d.ticks() != 10))
            })
        else {
            break;
        };
        out.push(*d);
        ticks -= d.ticks();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(events: Vec<(u64, u8, Vec<u8>)>, end: u64) -> Vec<u8> {
        let mut out = vec![];
        chunk(&mut out, b"MThd", &[0, 0, 0, 1, 3, 192]);
        chunk(&mut out, b"MTrk", &track_chunk(events, end));
        out
    }

    #[test]
    fn import_rejects_invalid_conductor_and_channel_values() {
        for e in [
            meta(0x59, &[128, 0]),
            meta(0x58, &[0, 8, 24, 8]),
            meta(0x51, &[0; 3]),
            vec![0x90, 128, 65],
        ] {
            let raw = sample(vec![(0, 0, e), (0, 1, vec![0x90, 64, 100])], 960);
            assert!(Import::parse(&raw).is_err());
        }
    }

    #[test]
    fn import_wheel_range_is_per_channel_and_reset_at_note_off_is_not_a_release() {
        let mut events = vec![];
        for (id, value) in [
            (101, 0),
            (100, 0),
            (6, 4),
            (38, 50),
            (101, 127),
            (100, 127),
            (6, 1),
        ] {
            events.push((0, 0, vec![0xb0, id, value]));
        }
        for channel in [0, 1, 9] {
            events.extend([
                (0, 0, vec![0xc0 | channel, 25]),
                (0, 1, vec![0x90 | channel, 64, 96]),
                (480, 2, vec![0xe0 | channel, 0, 96]),
                (960, 2, vec![0x80 | channel, 64, 0]),
                (960, 3, vec![0xe0 | channel, 0, 64]),
                (960, 4, vec![0x90 | channel, 62, 90]),
                (1920, 5, vec![0x80 | channel, 62, 0]),
            ]);
        }
        let score = read_midi(&sample(events, 3840)).unwrap();
        for (i, expected) in [5, 2, 0].into_iter().enumerate() {
            let beats = &score.tracks[i].bars[0].voices[0].beats;
            let bend = &beats[0].notes[0].effects.bend;
            if expected == 0 {
                assert!(bend.is_none());
            } else {
                let p = &bend.as_ref().unwrap().points;
                assert_eq!((p[0].value, p.last().unwrap().value), (0, expected));
            }
            assert!(beats[1].notes[0].effects.bend.is_none());
        }
    }

    #[test]
    fn import_track_override_handles_delayed_bends_without_changing_score_options() {
        let raw = sample(
            vec![
                (0, 0, meta(0x58, &[3, 2, 24, 8])),
                (0, 0, vec![0xc0, 25]),
                (0, 1, vec![0x90, 60, 95]),
                (320, 2, vec![0xe0, 0, 80]),
                (400, 2, vec![0xe0, 0, 96]),
                (480, 2, vec![0xe0, 0, 112]),
                (560, 2, vec![0xe0, 127, 127]),
                (960, 3, vec![0x80, 60, 0]),
            ],
            2880,
        );
        let mut file = Import::parse(&raw).unwrap();
        let global = Options {
            bends: false,
            ..Default::default()
        };
        let plain = file.score(&global, None, None).unwrap();
        assert!(
            plain.tracks[0].bars[0].voices[0].beats[0].notes[0]
                .effects
                .bend
                .is_none()
        );
        file.parts[0].options = Some(Options {
            meter: false,
            ..Default::default()
        });
        let selected = file.score(&global, Some(0), None).unwrap();
        let committed = file.score(&global, None, None).unwrap();
        assert_eq!(selected, committed);
        assert_eq!(selected.master_bars[0].time_signature.numerator, 3);
        let b = selected.tracks[0].bars[0].voices[0].beats[0].notes[0]
            .effects
            .bend
            .as_ref()
            .unwrap();
        assert_eq!(
            b.points
                .iter()
                .map(|p| (p.position, p.value))
                .collect::<Vec<_>>(),
            [(0, 0), (15, 0), (35, 4)]
        );
    }

    #[test]
    fn import_wheel_splits_tied_release_and_preserves_prebend() {
        let raw = sample(
            vec![
                (0, 0, vec![0xc0, 27]),
                (3360, 0, vec![0xe0, 0, 96]),
                (3360, 1, vec![0x90, 64, 90]),
                (3840, 1, vec![0xe0, 127, 127]),
                (4319, 1, vec![0xe0, 0, 64]),
                (4320, 2, vec![0x80, 64, 0]),
            ],
            7680,
        );
        let score = read_midi(&raw).unwrap();
        for (i, values) in [(0, (2, 4)), (1, (4, 0))] {
            let note = &score.tracks[0].bars[i].voices[0]
                .beats
                .iter()
                .find(|b| !b.notes.is_empty())
                .unwrap()
                .notes[0];
            assert_eq!(note.tie, i == 1);
            let p = &note.effects.bend.as_ref().unwrap().points;
            assert_eq!((p[0].value, p.last().unwrap().value), values);
        }
    }

    #[test]
    fn import_mixed_triplets_leave_no_silent_gap() {
        for n in 2..=384 {
            let ticks = n * 10;
            let durations = split_duration(ticks, true, true);
            assert_eq!(durations.iter().map(|d| d.ticks()).sum::<u32>(), ticks);
        }
    }

    #[test]
    fn import_tracks_by_channel_keeps_programs_drums_and_rejects_truncated_tracks() {
        let mut raw = sample(
            vec![
                (0, 0, vec![0xc0, 25]),
                (0, 0, vec![0xc1, 33]),
                (0, 1, vec![0x90, 64, 96]),
                (0, 1, vec![0x91, 28, 81]),
                (0, 1, vec![0x99, 36, 90]),
                (480, 2, vec![0x80, 64, 0]),
                (480, 2, vec![0x81, 28, 0]),
                (480, 2, vec![0x89, 36, 0]),
            ],
            7680,
        );
        let mut file = Import::parse(&raw).unwrap();
        assert_eq!(file.parts.len(), 3);
        file.parts[0].enabled = false;
        let score = file.score(&Options::default(), None, None).unwrap();
        assert_eq!(score.tracks.len(), 2);
        assert_eq!(score.tracks[0].strings, [43, 38, 33, 28]);
        assert!(score.tracks[1].is_percussion());
        assert_eq!(score.master_bars.len(), 2);
        raw[9] = 2;
        assert!(Import::parse(&raw).is_err());
        raw[9] = 0;
        raw.pop();
        assert!(Import::parse(&raw).is_err());
    }

    #[test]
    fn import_quantization_voices_and_master_options_preserve_onsets() {
        let raw = sample(
            vec![
                (0, 0, vec![0xc0, 25]),
                (0, 0, meta(0x51, &[9, 137, 104])),
                (0, 0, meta(0x58, &[3, 2, 24, 8])),
                (0, 0, meta(0x59, &[2, 0])),
                (0, 1, vec![0x90, 40, 95]),
                (325, 1, vec![0x90, 64, 90]),
                (643, 1, vec![0x80, 64, 0]),
                (1440, 2, vec![0x80, 40, 0]),
            ],
            2880,
        );
        let file = Import::parse(&raw).unwrap();
        let mut opt = Options::default();
        opt.voices = true;
        opt.triplets = true;
        opt.extend = false;
        let s = file.score(&opt, None, None).unwrap();
        assert_eq!(s.tempo, 96);
        assert_eq!(s.master_bars[0].time_signature.numerator, 3);
        assert_eq!(s.master_bars[0].key_signature.accidentals, 2);
        let v = &s.tracks[0].bars[0].voices;
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].beats[0].duration.dots, 1);
        assert_eq!(v[1].beats[0].ticks(), 320);
        assert_eq!(v[1].beats[1].ticks(), 320);
        assert!(v.iter().all(|v| v.ticks() == 2880));
        opt.dotted = false;
        opt.triplets = false;
        opt.tempo = false;
        opt.meter = false;
        opt.key = false;
        let s = file.score(&opt, None, None).unwrap();
        assert_eq!(s.tempo, 120);
        assert_eq!(s.master_bars[0].time_signature.numerator, 4);
        assert_eq!(s.master_bars[0].key_signature.accidentals, 0);
        let v = &s.tracks[0].bars[0].voices;
        assert_eq!(v[1].beats[0].ticks(), 240);
        assert!(v[0].beats[1].notes[0].tie);
        assert!(v.iter().all(|v| v.ticks() == 3840));
    }

    #[test]
    fn import_prevents_out_of_range_and_excessive_expansion() {
        let raw = sample(
            vec![
                (0, 0, vec![0xc0, 25]),
                (0, 1, vec![0x90, 120, 90]),
                (480, 2, vec![0x80, 120, 0]),
            ],
            480,
        );
        let file = Import::parse(&raw).unwrap();
        assert!(file.score(&Options::default(), None, None).is_err());
        let raw = sample(vec![(0, 1, vec![0x90, 65, 90])], 0x0fff_ffff);
        assert!(read_midi(&raw).is_err());
    }

    #[test]
    fn varlen_encoding() {
        let mut v = vec![];
        varlen(&mut v, 0x0FFF_FFFF);
        assert_eq!(v, [0xFF, 0xFF, 0xFF, 0x7F]);
        let mut r = Bytes { data: &v, pos: 0 };
        assert_eq!(r.varlen().unwrap(), 0x0FFF_FFFF);
    }

    #[test]
    fn long_silence_uses_legal_four_byte_deltas() {
        let ticks = 0x1000_0001;
        let data = track_chunk(vec![(ticks, 1, vec![0x90, 60, 95])], 2 * ticks);
        let mut r = Bytes {
            data: &data,
            pos: 0,
        };
        let mut time = 0u64;
        loop {
            time += u64::from(r.varlen().unwrap());
            match r.u8().unwrap() {
                0x90 => {
                    assert_eq!(time, ticks);
                    r.take(2).unwrap();
                }
                0xff => {
                    let kind = r.u8().unwrap();
                    let n = r.varlen().unwrap();
                    r.take(n as usize).unwrap();
                    if kind == 0x2f {
                        break;
                    }
                }
                _ => panic!("unexpected event"),
            }
        }
        assert_eq!(time, 2 * ticks);
    }

    #[test]
    fn volume_step_between_samples_starts_on_the_first_tick_after_the_point() {
        let mut score = Score {
            tempo: 120,
            master_bars: vec![MasterBar::default()],
            tracks: vec![Track::default()],
            ..Default::default()
        };
        score.tracks[0].automation.volume = vec![
            MixPoint {
                bar: 0,
                position: 0,
                value: 100,
                linear: false,
            },
            MixPoint {
                bar: 0,
                position: 1100,
                value: 0,
                linear: false,
            },
        ];
        let perf = Performance::build(&score, &[]);
        let mut channels = expression::Channels::new(&score, &perf).unwrap();
        let mut events = vec![];
        channels
            .write(&mut events, &perf, &score.tracks[0], 0)
            .unwrap();
        let step = events.iter().find(|(_, _, d)| d == &[0xb0, 7, 0]).unwrap();
        assert_eq!(step.0, 5);
    }

    #[test]
    fn duration_decomposition() {
        assert_eq!(
            durations_for(960),
            vec![Duration::new(DurationValue::Quarter)]
        );
        assert_eq!(durations_for(1440)[0].dots, 1);
        assert_eq!(durations_for(320)[0].tuplet, Some(Tuplet::TRIPLET));
        let total: u32 = durations_for(3840 + 240).iter().map(Duration::ticks).sum();
        assert_eq!(total, 4080);
    }

    #[test]
    fn simple_score_round_trips() {
        let beat = |fret| Beat {
            notes: vec![Note::new(1, fret)],
            ..Beat::default()
        };
        let track = Track {
            name: "Guitar".into(),
            strings: vec![64, 59, 55, 50, 45, 40],
            midi: MidiSettings {
                program: 25,
                ..MidiSettings::default()
            },
            bars: vec![
                Bar {
                    voices: vec![Voice {
                        beats: vec![beat(0), beat(1), beat(3), beat(5)]
                    }],
                    ..Default::default()
                };
                2
            ],
            ..Track::default()
        };
        let score = Score {
            tempo: 90,
            master_bars: vec![MasterBar::default(); 2],
            tracks: vec![track],
            ..Score::default()
        };
        let bytes = write_midi(&score).unwrap();
        let back = read_midi(&bytes).unwrap();
        assert_eq!(back.tempo, 90);
        assert_eq!(back.master_bars.len(), 2);
        let t = &back.tracks[0];
        assert_eq!(t.kind, TrackKind::Fretted);
        let pitches: Vec<u8> = t.bars[0].voices[0]
            .beats
            .iter()
            .flat_map(|b| &b.notes)
            .map(|n| t.pitch_of(n))
            .collect();
        assert_eq!(pitches, vec![59, 60, 62, 64]);
    }
}
