//! A MIDI wheel affects the entire channel, while a guitar bend affects one string.
use super::{Error, Result};
use cecilia_core::{
    Automation, MixPoint, Performance, Score, Track,
    performance::{PerfNote, PerfTrack, PitchPoint},
};

type Events = Vec<(u64, u8, Vec<u8>)>;
const DRUMS: u8 = 9;
const RANGE: u8 = 24;

pub(super) struct Channels {
    main: Vec<u8>,
    free: [bool; 16],
}

impl Channels {
    pub(super) fn new(score: &Score, perf: &Performance) -> Result<Self> {
        let mut pool = Self {
            main: vec![u8::MAX; perf.tracks.len()],
            free: [true; 16],
        };
        pool.free[DRUMS as usize] = false;
        // Reserve every track's preferred channel before assigning duplicate or effect channels.
        for (i, t) in perf.tracks.iter().enumerate().filter(|(_, t)| !t.muted) {
            if score.tracks[i].is_percussion() {
                pool.main[i] = DRUMS;
            } else if t.channel < 16 && pool.free[t.channel as usize] {
                pool.main[i] = t.channel;
                pool.free[t.channel as usize] = false;
            }
        }
        for (i, t) in perf.tracks.iter().enumerate() {
            if !t.muted && pool.main[i] == u8::MAX {
                pool.main[i] = pool.take(t.channel)?;
            }
        }
        Ok(pool)
    }

    fn take(&mut self, preferred: u8) -> Result<u8> {
        let index = if self.free.get(preferred as usize) == Some(&true) {
            preferred as usize
        } else {
            self.free
                .iter()
                .position(|&f| f)
                .ok_or_else(|| Error::Unsupported("MIDI channels".into()))?
        };
        self.free[index] = false;
        Ok(index as u8)
    }

    pub(super) fn write(
        &mut self,
        events: &mut Events,
        perf: &Performance,
        t: &Track,
        i: usize,
    ) -> Result<()> {
        let primary = self.main[i];
        let mut lanes = vec![Lane::new(primary)];
        for n in perf.notes.iter().filter(|n| n.track == i) {
            let separate = primary != DRUMS
                && (n.bend.is_some()
                    || n.slide_in.semitones != 0
                    || n.slide_out.semitones != 0
                    || n.fade.is_some()
                    || n.ramp.is_some());
            let index = match lanes
                .iter()
                .position(|l| l.until <= n.start || (!separate && !l.exclusive))
            {
                Some(j) => j,
                None => {
                    lanes.push(Lane::new(self.take(t.midi.effect_channel)?));
                    lanes.len() - 1
                }
            };
            let lane = &mut lanes[index];
            lane.exclusive = separate;
            lane.until = lane.until.max(n.end);
            lane.notes.push(n);
        }
        for lane in lanes {
            let ch = lane.ch;
            let pt = perf.tracks[i];
            events.push((0, 1, vec![0xb0 | ch, 0, pt.bank]));
            events.push((0, 1, vec![0xc0 | ch, pt.program]));
            mix(events, perf, pt, &t.automation, ch);
            if ch != DRUMS {
                lane.pitch(events, perf, i);
            }
            for n in lane.notes {
                let velocity = if ch == DRUMS {
                    n.velocity
                } else {
                    expression(events, perf, n, ch)
                };
                events.push((n.start, 5, vec![0x90 | ch, n.key, velocity]));
                events.push((n.end.max(n.start + 1), 2, vec![0x80 | ch, n.key, 0]));
            }
        }
        Ok(())
    }
}

struct Lane<'a> {
    ch: u8,
    until: u64,
    exclusive: bool,
    notes: Vec<&'a PerfNote>,
}
impl Lane<'_> {
    fn new(ch: u8) -> Self {
        Self {
            ch,
            until: 0,
            exclusive: false,
            notes: vec![],
        }
    }

    fn pitch(&self, events: &mut Events, perf: &Performance, track: usize) {
        let bridge = &perf.whammy[track];
        let ch = self.ch;
        let mut initialized = false;
        let mut last = 8192;
        let mut until = 0;
        for n in &self.notes {
            let line = n
                .bend
                .map(|id| perf.bends[id].as_slice())
                .unwrap_or_default();
            let slide = n.slide_in.semitones != 0 || n.slide_out.semitones != 0;
            if bridge.is_empty() && line.is_empty() && !slide {
                continue;
            }
            if !initialized {
                // RPN 0 sets wheel sensitivity in semitones. Deselect after data entry.
                for (cc, value) in [
                    (101, 0),
                    (100, 0),
                    (6, RANGE),
                    (38, 0),
                    (101, 127),
                    (100, 127),
                ] {
                    events.push((0, 1, vec![0xb0 | ch, cc, value]));
                }
                initialized = true;
            }
            let origin = line.first().map_or(0., |p| perf.time_at_tick(p.tick));
            let release = n.held_from.unwrap_or(n.end);
            let span = release.saturating_sub(n.start);
            // Overlapping plain notes share the bridge. Sample their common interval once.
            let start = n.start.max(until);
            if start >= n.end {
                continue;
            }
            until = n.end;
            for tick in (start..n.end).step_by(15).chain([n.end - 1]) {
                let time = perf.time_at_tick(tick);
                let offset = (PitchPoint::cents(bridge, tick, time)
                    + PitchPoint::cents(line, tick, (time - origin).max(0.)))
                    / 100.
                    + n.slide_in.offset(tick.saturating_sub(n.start), span)
                    + n.slide_out.offset(release.saturating_sub(tick), span);
                let wheel = (8192. + 8192. * offset / f32::from(RANGE))
                    .round()
                    .clamp(0., 16383.) as u16;
                if wheel != last {
                    events.push((
                        tick,
                        4,
                        vec![0xe0 | ch, (wheel & 127) as u8, (wheel >> 7) as u8],
                    ));
                    last = wheel;
                }
            }
            if last != 8192 {
                events.push((until, 3, vec![0xe0 | ch, 0, 64]));
                last = 8192;
            }
        }
    }
}

fn expression(events: &mut Events, perf: &Performance, n: &PerfNote, ch: u8) -> u8 {
    if n.fade.is_none() && n.ramp.is_none() || n.end <= n.start {
        return n.velocity;
    }
    let level = |tick| {
        let gain = n.fade.map_or(1., |f| f.gain(tick));
        let ramp = n.ramp.map_or(1., |i| {
            let curve = &perf.ramps[i];
            curve.level(tick) / curve.level(n.start)
        });
        (f32::from(n.velocity) * gain * ramp).min(127.)
    };
    // CC11 can attenuate but cannot amplify. Reserve headroom at the attack for a crescendo.
    let ticks = (n.start..n.end).step_by(15).chain([n.end - 1]);
    let peak = ticks
        .clone()
        .map(level)
        .fold(f32::from(n.velocity), f32::max)
        .ceil();
    let mut last = 127;
    for tick in ticks {
        let value = (127. * level(tick) / peak).round() as u8;
        if value != last {
            events.push((tick, 4, vec![0xb0 | ch, 11, value]));
            last = value;
        }
    }
    if last != 127 {
        events.push((n.end, 3, vec![0xb0 | ch, 11, 127]));
    }
    peak as u8
}

fn mix(events: &mut Events, perf: &Performance, pt: PerfTrack, track: &Automation, ch: u8) {
    let master = &perf.master_mix;
    let mut last = [u8::MAX; 2];
    let mut emit = |tick, values: [u8; 2]| {
        for (k, cc) in [7, 10].into_iter().enumerate() {
            if last[k] != values[k] {
                events.push((tick, 1, vec![0xb0 | ch, cc, values[k]]));
                last[k] = values[k];
            }
        }
    };
    if track.is_empty() && master.is_empty() {
        emit(0, [pt.volume, pt.pan]);
        return;
    }
    for b in &perf.bars {
        let mut offsets: Vec<u32> = (0..b.ticks).step_by(30).collect();
        for curve in [&track.volume, &track.pan, &master.volume, &master.pan] {
            let from = curve.partition_point(|p| p.bar < b.bar);
            for p in curve[from..].iter().take_while(|p| p.bar == b.bar) {
                // A step is only audible on or after its position. Rounding down delays
                // a discrete jump until the next periodic controller sample.
                let x = (u64::from(p.position) * u64::from(b.ticks))
                    .div_ceil(u64::from(MixPoint::UNIT));
                if x < u64::from(b.ticks) {
                    offsets.push(x as u32);
                }
            }
        }
        offsets.sort_unstable();
        offsets.dedup();
        for offset in offsets {
            let at = b.bar as f64 + f64::from(offset) / f64::from(b.ticks.max(1));
            let volume = MixPoint::sample(&track.volume, at)
                .map_or(f32::from(pt.volume), |v| v * 1.27)
                * MixPoint::sample(&master.volume, at).unwrap_or(100.)
                / 100.;
            let pan =
                MixPoint::sample(&track.pan, at).map_or(f32::from(pt.pan), |p| (p + 100.) * 0.635);
            let balance = MixPoint::sample(&master.pan, at).unwrap_or(0.) / 100.;
            let left = (1. - pan / 127.) * (1. - balance.max(0.)).powi(2);
            let right = (pan / 127.) * (1. + balance.min(0.)).powi(2);
            let level = left + right;
            let pan = if level > 0. {
                127. * right / level
            } else {
                pan
            };
            emit(
                b.start + u64::from(offset),
                [
                    (volume * level.sqrt()).round().clamp(0., 127.) as u8,
                    pan.round().clamp(0., 127.) as u8,
                ],
            );
        }
    }
}
