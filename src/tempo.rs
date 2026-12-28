//! Score tempo is in quarter notes per minute. GP units change the printed value.
use crate::{App, Change, Document};
use cecilia_core::{Automation, MixPoint, Score, TICKS_PER_QUARTER, TempoChange};
use std::{collections::BTreeMap, mem::swap, time::Instant};

pub const MAX_BPM: f64 = 360.;
pub type At = (usize, u32);
pub type Styles = BTreeMap<At, Style>;
pub type Points = BTreeMap<At, Point>;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Style {
    pub label: String,
    pub unit: u8,
    pub linear: bool,
    pub hidden: bool,
}
impl Default for Style {
    fn default() -> Self {
        Self {
            unit: 2,
            linear: false,
            hidden: false,
            label: String::new(),
        }
    }
}
pub fn factor(unit: u8) -> f64 {
    match unit {
        1 => 0.5,
        3 => 1.5,
        4 => 2.,
        5 => 3.,
        _ => 1.,
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub bpm: f64,
    pub style: Style,
}
impl Point {
    pub fn value(&self) -> f64 {
        self.bpm / factor(self.style.unit)
    }
}

pub fn printed_value(point: &Point, decimals: bool) -> String {
    let scale = if decimals { 10. } else { 1. };
    format!("= {}", (point.value() * scale).round() / scale)
}

pub fn initial_mark(doc: &Document, decimals: bool) -> String {
    let bpm = doc
        .score
        .master_bars
        .first()
        .and_then(|bar| bar.tempo_changes.iter().rfind(|c| c.tick == 0))
        .map_or(f64::from(doc.score.tempo), |c| c.bpm);
    let style = doc.tempo_styles.get(&(0, 0)).cloned().unwrap_or_default();
    let note = match style.unit {
        1 => "♪",
        3 => "♩.",
        4 => "𝅗𝅥",
        5 => "𝅗𝅥.",
        _ => "♩",
    };
    format!("{note} {}", printed_value(&Point { bpm, style }, decimals))
}

pub fn points(doc: &Document) -> Points {
    let mut nodes = Points::new();
    let mut push = |at, bpm| {
        nodes.insert(
            at,
            Point {
                bpm,
                style: doc.tempo_styles.get(&at).cloned().unwrap_or_default(),
            },
        );
    };
    push((0, 0), f64::from(doc.score.tempo));
    for (i, bar) in doc.score.master_bars.iter().enumerate() {
        for c in &bar.tempo_changes {
            push((i, c.tick), c.bpm);
        }
    }
    nodes
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Tempo,
    Volume,
    Pan,
}
impl std::fmt::Display for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl Kind {
    pub fn bounds(self) -> (f64, f64) {
        match self {
            Self::Tempo => (1., MAX_BPM),
            Self::Volume => (0., 100.),
            Self::Pan => (-100., 100.),
        }
    }
}
type Lane = (Kind, Option<usize>);
type Lanes = BTreeMap<Lane, Points>;

pub(crate) fn fader_values(track: &cecilia_core::Track) -> [i16; 2] {
    let midi = track.midi;
    let volume = (f64::from(midi.volume) * 100. / 127.).round() as i16;
    let pan = if midi.pan == 64 {
        0
    } else {
        (f64::from(midi.pan) * 200. / 127. - 100.).round() as i16
    };
    [volume, pan]
}

fn mix_points(curve: &[MixPoint], meters: &[BarGrid], default: f64) -> Points {
    let mut nodes = Points::new();
    let point = |bpm, linear| Point {
        bpm,
        style: Style {
            linear,
            ..Default::default()
        },
    };
    nodes.insert((0, 0), point(default.round(), false));
    for p in curve {
        if let Some(m) = meters.get(p.bar) {
            let tick = (f64::from(p.position) * f64::from(m.ticks) / f64::from(MixPoint::UNIT))
                .round() as u32;
            nodes.insert(
                (p.bar, tick.min(m.ticks - 1)),
                point(f64::from(p.value), p.linear),
            );
        }
    }
    nodes
}

pub struct Edit {
    mixes: Vec<(Option<usize>, Automation)>,
    levels: Vec<(usize, u8, u8)>,
    initial: u32,
    bars: Vec<(usize, Vec<TempoChange>)>,
    styles: Styles,
}
impl Edit {
    fn new(doc: &Document, nodes: &Points) -> Self {
        let initial = nodes[&(0, 0)].bpm.round().max(1.) as u32;
        let mut styles = Styles::new();
        let mut bars = vec![];
        for (i, bar) in doc.score.master_bars.iter().enumerate() {
            let mut changes = vec![];
            for (&at, p) in nodes.range((i, 0)..=(i, u32::MAX)) {
                if p.style != Style::default() {
                    styles.insert(at, p.style.clone());
                }
                // Keep a styled first point attached to its bar when columns are inserted.
                if at != (0, 0) || p.bpm != f64::from(initial) || styles.contains_key(&at) {
                    changes.push(TempoChange {
                        tick: at.1,
                        bpm: p.bpm,
                    });
                }
            }
            if changes != bar.tempo_changes {
                bars.push((i, changes));
            }
        }
        Self {
            mixes: vec![],
            levels: vec![],
            initial,
            bars,
            styles,
        }
    }
    pub fn exchange(&mut self, doc: &mut Document) {
        for (track, volume, pan) in &mut self.levels {
            let midi = &mut doc.score.tracks[*track].midi;
            swap(volume, &mut midi.volume);
            swap(pan, &mut midi.pan);
        }
        for (track, mix) in &mut self.mixes {
            let current = match *track {
                Some(i) => &mut doc.score.tracks[i].automation,
                None => &mut doc.score.automation,
            };
            swap(current, mix);
        }
        swap(&mut self.initial, &mut doc.score.tempo);
        swap(&mut self.styles, &mut doc.tempo_styles);
        for (i, v) in &mut self.bars {
            swap(v, &mut doc.score.master_bars[*i].tempo_changes);
        }
    }
}

fn starts(score: &Score) -> Vec<u64> {
    let mut v = vec![0];
    for i in 0..score.master_bars.len() {
        v.push(v[i] + u64::from(score.played_ticks(i).max(1)));
    }
    v
}

// Cecilia schedules constant tempo segments. Sample only the playback copy, keeping
// the original nodes editable. Include each downbeat even for odd meters.
pub fn interpolate(doc: &Document, score: &mut Score) {
    let starts = starts(score);
    let nodes = points(doc);
    for ((&a, p), (&b, q)) in nodes.iter().zip(nodes.iter().skip(1)) {
        if !p.style.linear || p.bpm == q.bpm {
            continue;
        }
        let from = starts[a.0] + u64::from(a.1);
        let to = starts[b.0] + u64::from(b.1);
        if from >= to {
            continue;
        }
        // Center each sample on its tempo node. Holding the left endpoint for a
        // whole interval accumulates milliseconds of drift at whole-second markers.
        let step = u64::from(TICKS_PER_QUARTER / 60).max((to - from) / 65536);
        for i in a.0..=b.0 {
            let start = from.max(starts[i]);
            let end = to.min(starts[i + 1]);
            if start >= end {
                continue;
            }
            let list = &mut score.master_bars[i].tempo_changes;
            let index = list.partition_point(|c| c.tick <= (start - starts[i]) as u32);
            let mut previous = start;
            let samples = (start..end)
                .step_by(step as usize)
                .chain([end])
                .filter_map(|center| {
                    let tick = (previous + center).div_ceil(2);
                    previous = center;
                    if tick == from || tick == end {
                        return None;
                    }
                    // GP ramps are linear in elapsed time. Over written ticks it is BPM squared that changes linearly.
                    let fraction = (center - from) as f64 / (to - from) as f64;
                    let bpm = (p.bpm.powi(2) * (1. - fraction) + q.bpm.powi(2) * fraction).sqrt();
                    Some(TempoChange {
                        tick: (tick - starts[i]) as u32,
                        bpm,
                    })
                });
            list.splice(index..index, samples);
        }
    }
}

#[derive(Debug, Clone)]
pub enum Action {
    Lane(Kind, Option<usize>),
    Select(Option<At>),
    Add(At, f64),
    Drag(At, f64),
    Remove,
    Reset,
    Step(bool),
    Input(String),
    Label(String),
    Unit(u8),
    Linear(bool),
    Hidden(bool),
    Tap(Instant),
    Snap(bool),
    Zoom(u8),
    Scroll(usize),
}

#[derive(Clone, Copy)]
pub struct BarGrid {
    pub ticks: u32,
    pub beat: u32,
}

pub struct Editor {
    pub nodes: Points,
    pub kind: Kind,
    pub track: Option<usize>,
    pub names: Vec<String>,
    pub focus_track: usize,
    lanes: Lanes,
    cursor: At,
    pub selected: Option<At>,
    pub input: String,
    pub meters: Vec<BarGrid>,
    pub first: usize,
    pub zoom: u8,
    pub snap: bool,
    taps: Vec<Instant>,
}
impl Editor {
    pub fn open(app: &App, insert: bool) -> Self {
        let doc = &app.doc;
        let bar = app.bar();
        let meters: Vec<_> = doc
            .score
            .master_bars
            .iter()
            .enumerate()
            .map(|(i, b)| BarGrid {
                ticks: doc.score.played_ticks(i).max(1),
                beat: (4 * TICKS_PER_QUARTER / u32::from(b.time_signature.denominator.max(1)))
                    .max(1),
            })
            .collect();
        let tick = app
            .selected
            .and_then(|n| doc.location(n.beat))
            .or_else(|| doc.sequence.location_at(app.position))
            .map_or(0, |l| l.tick);
        let at = (bar, tick.min(meters[bar].ticks - 1));
        let mut ed = Self {
            nodes: points(doc),
            kind: Kind::Tempo,
            track: None,
            names: doc.score.tracks.iter().map(|t| t.name.clone()).collect(),
            focus_track: doc.track,
            cursor: at,
            lanes: Lanes::new(),
            meters,
            first: bar.saturating_sub(1),
            zoom: 100,
            selected: None,
            input: String::new(),
            snap: true,
            taps: vec![],
        };
        for (i, t) in doc.score.tracks.iter().enumerate() {
            let [volume, pan] = fader_values(t);
            ed.add_lanes(Some(i), &t.automation, volume.into(), pan.into());
        }
        // The session master is a separate listening trim, never part of an exported fade.
        ed.add_lanes(None, &doc.score.automation, 100., 0.);
        ed.first = ed.first.min(ed.limit());
        if insert && !ed.nodes.contains_key(&at) {
            ed.update(Action::Add(at, app.current_tempo()));
        } else {
            ed.select(ed.nodes.range(..=at).next_back().map(|(&k, _)| k));
        }
        ed
    }
    fn add_lanes(&mut self, track: Option<usize>, mix: &Automation, volume: f64, pan: f64) {
        self.lanes.insert(
            (Kind::Volume, track),
            mix_points(&mix.volume, &self.meters, volume),
        );
        self.lanes
            .insert((Kind::Pan, track), mix_points(&mix.pan, &self.meters, pan));
    }
    pub fn lane(&self, kind: Kind, track: Option<usize>) -> &Points {
        if (self.kind, self.track) == (kind, track) {
            &self.nodes
        } else {
            &self.lanes[&(kind, track)]
        }
    }
    pub fn insert_here(&mut self) {
        let at = self.cursor;
        let (&prev, p) = self.nodes.range(..=at).next_back().unwrap();
        let mut v = p.bpm;
        if p.style.linear
            && let Some((&next, q)) = self.nodes.range(at..).next()
            && next != prev
        {
            let pos =
                |(bar, tick): At| bar as f64 + f64::from(tick) / f64::from(self.meters[bar].ticks);
            v += (q.bpm - v) * (pos(at) - pos(prev)) / (pos(next) - pos(prev));
        }
        // Splitting a held segment must not introduce a ramp into its second half.
        let linear = p.style.linear;
        self.update(Action::Add(at, v));
        self.update(Action::Linear(linear));
    }
    pub fn point(&self) -> Option<&Point> {
        self.nodes.get(&self.selected?)
    }
    pub fn count(&self) -> usize {
        (300 / self.zoom as usize).max(1).min(self.meters.len())
    }
    pub fn limit(&self) -> usize {
        self.meters.len() - self.count()
    }
    pub fn grid(&self, position: f32) -> At {
        let position = position.clamp(0., self.meters.len() as f32);
        let bar = (position as usize).min(self.meters.len() - 1);
        let m = self.meters[bar];
        let step = if self.snap { m.beat } else { 1 };
        let raw = (position - bar as f32) * m.ticks as f32;
        let left = ((raw as u32).min(m.ticks - 1) / step) * step;
        // The last interval can be shorter than one beat in a pickup or free-time bar.
        let right = left.saturating_add(step).min(m.ticks);
        if raw - (left as f32) < right as f32 - raw {
            (bar, left)
        } else if right < m.ticks {
            (bar, right)
        } else if bar + 1 < self.meters.len() {
            (bar + 1, 0)
        } else {
            (bar, left)
        }
    }
    fn select(&mut self, at: Option<At>) {
        self.selected = at.filter(|k| self.nodes.contains_key(k));
        self.input = self
            .point()
            .map_or_else(String::new, |p| self.format_value(p.value()));
        self.taps.clear();
    }
    fn format_value(&self, v: f64) -> String {
        if self.kind == Kind::Tempo {
            format!("{v:.1}")
        } else {
            format!("{v:.0}")
        }
    }
    fn value(&self) -> Option<f64> {
        let (min, max) = self.kind.bounds();
        self.input
            .parse::<f64>()
            .ok()
            .filter(|n| (min..=max).contains(n) && (self.kind == Kind::Tempo || n.fract() == 0.))
    }
    pub fn needs_endpoint(&self) -> bool {
        self.track.is_none()
            && self.nodes.len() == 1
            && match self.kind {
                Kind::Tempo => false,
                Kind::Volume => self.nodes[&(0, 0)].bpm != 100.,
                Kind::Pan => self.nodes[&(0, 0)].bpm != 0.,
            }
    }
    pub fn valid(&self) -> bool {
        self.selected.is_none() || self.value().is_some()
    }
    pub fn update(&mut self, action: Action) {
        use Action::*;
        let (min, max) = self.kind.bounds();
        match action {
            Lane(kind, track) => {
                if !self.valid() || self.needs_endpoint() {
                    return;
                }
                let Some(nodes) = self.lanes.remove(&(kind, track)) else {
                    return;
                };
                self.lanes.insert(
                    (self.kind, self.track),
                    std::mem::replace(&mut self.nodes, nodes),
                );
                self.kind = kind;
                self.track = track;
                if let Some(i) = track {
                    self.focus_track = i;
                }
                self.select(
                    self.nodes
                        .range(..=self.cursor)
                        .next_back()
                        .map(|(&at, _)| at),
                );
            }
            Select(at) => self.select(at),
            Add(at, bpm) | Drag(at, bpm) => {
                if self.meters.get(at.0).is_none_or(|m| at.1 >= m.ticks) || !bpm.is_finite() {
                    return;
                }
                let mut p = if matches!(action, Drag(..)) {
                    let Some(old) = self.selected else { return };
                    if old != at && (old == (0, 0) || self.nodes.contains_key(&at)) {
                        return;
                    }
                    self.nodes.remove(&old).unwrap()
                } else {
                    if self.nodes.contains_key(&at) {
                        self.select(Some(at));
                        return;
                    }
                    Point {
                        bpm,
                        style: Style {
                            linear: true,
                            ..Default::default()
                        },
                    }
                };
                let scale = factor(p.style.unit);
                p.bpm = if self.kind == Kind::Tempo {
                    ((bpm / scale * 10.).round() / 10.).clamp(min, max) * scale
                } else {
                    bpm.round().clamp(min, max)
                };
                self.nodes.insert(at, p);
                self.select(Some(at));
            }
            Remove => {
                if let Some(at) = self.selected.filter(|at| *at != (0, 0)) {
                    self.nodes.remove(&at);
                    if self.nodes.len() == 1 && self.track.is_none() && self.kind != Kind::Tempo {
                        self.update(Reset);
                    }
                    self.select(None);
                }
            }
            Reset => {
                self.nodes.retain(|&k, _| k == (0, 0));
                let first = self.nodes.get_mut(&(0, 0)).unwrap();
                first.style.linear = false;
                if self.track.is_none() && self.kind != Kind::Tempo {
                    first.bpm = if self.kind == Kind::Volume { 100. } else { 0. };
                }
                self.select(Some((0, 0)));
            }
            Snap(v) => self.snap = v,
            Scroll(i) => self.first = i.min(self.limit()),
            Zoom(z) => {
                let visible = self
                    .selected
                    .filter(|(b, _)| (self.first..self.first + self.count()).contains(b));
                self.zoom = z.clamp(25, 200);
                self.first = self.first.min(self.limit());
                if let Some((bar, _)) = visible {
                    self.first = self.first.max((bar + 1).saturating_sub(self.count()));
                }
            }
            Step(up) => {
                if let Some(p) = self.point() {
                    let bpm = (p.value() + if up { 1. } else { -1. }).clamp(min, max);
                    self.update(Input(self.format_value(bpm)));
                }
            }
            Tap(t) => {
                if self
                    .taps
                    .last()
                    .is_some_and(|last| t.saturating_duration_since(*last).as_secs_f64() > 3.)
                {
                    self.taps.clear();
                }
                self.taps.push(t);
                if self.taps.len() > 5 {
                    self.taps.remove(0);
                }
                let seconds = t.saturating_duration_since(self.taps[0]).as_secs_f64();
                if seconds > 0. {
                    let bpm = (60. * (self.taps.len() - 1) as f64 / seconds).clamp(1., MAX_BPM);
                    self.update(Input(format!("{bpm:.1}")));
                }
            }
            _ => {
                let Some(at) = self.selected else { return };
                if let Input(s) = action {
                    self.input = s;
                    if let Some(v) = self.value() {
                        let p = self.nodes.get_mut(&at).unwrap();
                        p.bpm = (v * 10.).round() / 10. * factor(p.style.unit);
                    }
                    return;
                }
                let p = self.nodes.get_mut(&at).unwrap();
                match action {
                    Label(s) => p.style.label = s,
                    Unit(u @ 1..=5) => {
                        p.bpm = p.value() * factor(u);
                        p.style.unit = u;
                    }
                    Linear(v) => p.style.linear = v,
                    Hidden(v) => p.style.hidden = v,
                    _ => {}
                }
            }
        }
    }
    pub fn commit(&self, app: &mut App) {
        if !self.valid() {
            return;
        }
        let doc = &app.doc;
        let tempos = self.lane(Kind::Tempo, None);
        let mut edit = Edit::new(doc, tempos);
        let tempo_changed = *tempos != points(doc);
        if !tempo_changed {
            // A mix-only commit must not canonicalize redundant imported tempo events.
            edit.bars.clear();
            edit.initial = doc.score.tempo;
            edit.styles = doc.tempo_styles.clone();
        }
        for (track, original) in std::iter::once((None, &doc.score.automation)).chain(
            doc.score
                .tracks
                .iter()
                .enumerate()
                .map(|(i, t)| (Some(i), &t.automation)),
        ) {
            let mut mix = original.clone();
            if let Some(i) = track {
                let midi = doc.score.tracks[i].midi;
                let mut volume = midi.volume;
                let mut pan = midi.pan;
                let v = self.lane(Kind::Volume, track);
                let p = self.lane(Kind::Pan, track);
                // A lone downbeat edits the normal fader. Avoid requantizing untouched MIDI values.
                let [initial_volume, initial_pan] = fader_values(&doc.score.tracks[i]);
                if v.len() == 1 && v[&(0, 0)].bpm != f64::from(initial_volume) {
                    volume = (v[&(0, 0)].bpm * 127. / 100.).round() as u8;
                }
                if p.len() == 1 && p[&(0, 0)].bpm != f64::from(initial_pan) {
                    pan = ((p[&(0, 0)].bpm + 100.) * 127. / 200.).round() as u8;
                }
                if (volume, pan) != (midi.volume, midi.pan) {
                    edit.levels.push((i, volume, pan));
                }
            }
            for (kind, curve) in [(Kind::Volume, &mut mix.volume), (Kind::Pan, &mut mix.pan)] {
                let nodes = self.lane(kind, track);
                if nodes.len() == 1 {
                    curve.clear();
                    continue;
                }
                // Preserve imported fractional positions on untouched lanes.
                if !curve.is_empty()
                    && *nodes == mix_points(curve, &self.meters, nodes[&(0, 0)].bpm)
                {
                    continue;
                }
                *curve = nodes
                    .iter()
                    .map(|(&(bar, tick), p)| MixPoint {
                        bar,
                        position: (f64::from(tick) * f64::from(MixPoint::UNIT)
                            / f64::from(self.meters[bar].ticks))
                        .round() as u32,
                        value: p.bpm as i16,
                        linear: p.style.linear,
                    })
                    .collect();
            }
            if mix != *original {
                edit.mixes.push((track, mix));
            }
        }
        if !edit.mixes.is_empty() || !edit.levels.is_empty() || tempo_changed {
            app.edit(Change::Tempo(edit));
        }
    }
}

pub fn matches_score(points: &Points, score: &Score) -> bool {
    let mut actual = BTreeMap::from([((0, 0), f64::from(score.tempo))]);
    for (i, b) in score.master_bars.iter().enumerate() {
        for c in &b.tempo_changes {
            actual.insert((i, c.tick), c.bpm);
        }
    }
    points.len() == actual.len()
        && points
            .iter()
            .all(|(k, p)| actual.get(k).is_some_and(|n| (p.bpm - n).abs() < 0.00001))
}
