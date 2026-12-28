//! Scale browsing shares the instrument overlays' pitch classes. It never edits the score.
use crate::{
    App, chord,
    instruments::{Views, sounding},
    locale::Language,
    voices::Span,
};
use cecilia_audio::{Player, Sequence};
use cecilia_core::{Beat, Note, Track};
use std::cmp::Reverse;

pub const TAGS: &[&str] = &[
    "Common",
    "Scale",
    "Major key",
    "Minor",
    "Modes",
    "Pentatonic",
    "Blues",
    "Symmetrical",
    "Arpeggios",
    "Triads",
    "Seventh chords",
];

pub const SCALES: &[(&str, &[u8], &[&str])] = &[
    (
        "Major scale",
        &[0, 2, 4, 5, 7, 9, 11],
        &["Common", "Scale", "Major key", "Modes"],
    ),
    (
        "Natural minor",
        &[0, 2, 3, 5, 7, 8, 10],
        &["Common", "Scale", "Minor", "Modes"],
    ),
    (
        "Harmonic minor",
        &[0, 2, 3, 5, 7, 8, 11],
        &["Common", "Scale", "Minor"],
    ),
    (
        "Major pentatonic",
        &[0, 2, 4, 7, 9],
        &["Common", "Scale", "Major key", "Pentatonic"],
    ),
    (
        "Minor pentatonic",
        &[0, 3, 5, 7, 10],
        &["Common", "Scale", "Minor", "Pentatonic"],
    ),
    (
        "Blues",
        &[0, 3, 5, 6, 7, 10],
        &["Common", "Scale", "Minor", "Blues"],
    ),
    (
        "Dorian",
        &[0, 2, 3, 5, 7, 9, 10],
        &["Common", "Scale", "Minor", "Modes"],
    ),
    (
        "Phrygian",
        &[0, 1, 3, 5, 7, 8, 10],
        &["Common", "Scale", "Minor", "Modes"],
    ),
    (
        "Lydian",
        &[0, 2, 4, 6, 7, 9, 11],
        &["Common", "Scale", "Major key", "Modes"],
    ),
    (
        "Mixolydian",
        &[0, 2, 4, 5, 7, 9, 10],
        &["Common", "Scale", "Major key", "Modes"],
    ),
    (
        "Locrian",
        &[0, 1, 3, 5, 6, 8, 10],
        &["Common", "Scale", "Modes"],
    ),
    (
        "Melodic minor",
        &[0, 2, 3, 5, 7, 9, 11],
        &["Common", "Scale", "Minor"],
    ),
    (
        "Harmonic major",
        &[0, 2, 4, 5, 7, 8, 11],
        &["Scale", "Major key"],
    ),
    (
        "Major blues",
        &[0, 2, 3, 4, 7, 9],
        &["Scale", "Major key", "Blues"],
    ),
    (
        "Whole tone",
        &[0, 2, 4, 6, 8, 10],
        &["Scale", "Symmetrical"],
    ),
    (
        "Diminished",
        &[0, 2, 3, 5, 6, 8, 9, 11],
        &["Scale", "Symmetrical"],
    ),
    (
        "Chromatic",
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        &["Scale", "Symmetrical"],
    ),
    (
        "Major triad",
        chord::TYPES[0].1,
        &["Arpeggios", "Major key", "Triads"],
    ),
    (
        "Minor triad",
        chord::TYPES[1].1,
        &["Arpeggios", "Minor", "Triads"],
    ),
    (
        "Diminished triad",
        chord::TYPES[8].1,
        &["Arpeggios", "Triads"],
    ),
    (
        "Augmented triad",
        chord::TYPES[9].1,
        &["Arpeggios", "Triads", "Symmetrical"],
    ),
    (
        "Dominant seventh",
        chord::TYPES[2].1,
        &["Arpeggios", "Seventh chords"],
    ),
    (
        "Major seventh",
        chord::TYPES[3].1,
        &["Arpeggios", "Major key", "Seventh chords"],
    ),
    (
        "Minor seventh",
        chord::TYPES[4].1,
        &["Arpeggios", "Minor", "Seventh chords"],
    ),
    (
        "Diminished seventh",
        chord::TYPES[14].1,
        &["Arpeggios", "Seventh chords", "Symmetrical"],
    ),
];

pub fn names(flats: bool) -> &'static [&'static str; 12] {
    if flats { &chord::FLATS } else { &chord::ROOTS }
}

#[derive(Debug, Clone)]
pub enum Action {
    Query(String),
    Tag(&'static str),
    Reset,
    Choose(u8, usize),
    Flats(bool),
    Play,
    Stop,
    AllRoots(bool),
    Find,
    Show(bool),
}

pub struct Match {
    pub root: u8,
    pub pattern: usize,
    pub percent: u32,
}

pub struct Browser {
    pub root: u8,
    pub pattern: usize,
    pub flats: bool,
    pub query: String,
    pub tags: Vec<&'static str>,
    pub all_roots: bool,
    pub matches: Option<Vec<Match>>,
    pub error: String,
    player: Option<Player>,
}

fn selected_pitches(app: &App) -> u16 {
    let Some(span) = Span::selected(app) else {
        return 0;
    };
    let track = app.doc.track;
    let t = &app.doc.score.tracks[track];
    let mut mask = 0;
    for (bar, measure) in t
        .bars
        .iter()
        .enumerate()
        .take(span.end.bar + 1)
        .skip(span.start.bar)
    {
        for (v, voice) in measure.voices.iter().enumerate() {
            let mut tick = 0;
            for (i, beat) in voice.beats.iter().enumerate() {
                if span.contains(track, v, bar, i, tick) && !beat.effects.dead_slapped {
                    for n in beat.notes.iter().filter(|n| !n.dead) {
                        mask |= 1 << (sounding(t, n) % 12);
                    }
                }
                tick += beat.ticks();
            }
        }
    }
    mask
}

impl Browser {
    pub fn new(v: &Views) -> Self {
        Self {
            root: v.root,
            pattern: v.pattern,
            flats: v.flats,
            query: String::new(),
            tags: vec![],
            all_roots: true,
            matches: None,
            error: String::new(),
            player: None,
        }
    }
    pub fn filtered(&self, lang: Language) -> Vec<usize> {
        let query = self.query.trim().to_lowercase();
        SCALES
            .iter()
            .enumerate()
            .filter(|(_, (name, _, tags))| {
                self.tags.iter().all(|t| tags.contains(t))
                    && (lang.tr(name).to_lowercase().contains(&query)
                        || Language::English.tr(name).to_lowercase().contains(&query))
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn find(&self, app: &App) -> Vec<Match> {
        let notes = selected_pitches(app);
        let mut results = Vec::new();
        if notes == 0 {
            return results;
        }
        for root in 0..12 {
            if !self.all_roots && root != self.root {
                continue;
            }
            for (pattern, (_, steps, _)) in SCALES.iter().enumerate() {
                let mask = chord::pitch_mask(root, steps);
                // Set overlap discounts both missing and extra pitches, independent of octaves.
                let common = (notes & mask).count_ones();
                if common > 0 {
                    results.push(Match {
                        root,
                        pattern,
                        percent: 100 * common / (notes | mask).count_ones(),
                    });
                }
            }
        }
        results.sort_by_key(|m| Reverse(m.percent));
        results
    }

    pub fn preview(&self, track: &Track) -> Sequence {
        let beats: Vec<_> = SCALES[self.pattern]
            .1
            .iter()
            .copied()
            .chain([12])
            .map(|f| Beat {
                notes: vec![Note::new(0, f)],
                ..Default::default()
            })
            .collect();
        let count = beats.len() as u8;
        let part = Track {
            strings: vec![60 + self.root],
            midi: track.midi,
            ..Default::default()
        };
        crate::preview::isolated(&part, beats, 160, count)
    }

    pub fn update(&mut self, app: &mut App, action: Action) -> bool {
        use Action::*;
        self.error.clear();
        match action {
            Query(q) => self.query = q,
            Tag(t) => {
                if self.tags.contains(&t) {
                    self.tags.retain(|&k| k != t)
                } else {
                    self.tags.push(t)
                }
            }
            Reset => {
                self.query.clear();
                self.tags.clear();
            }
            Choose(root, i) => {
                self.player = None;
                if !self.all_roots && root != self.root {
                    self.matches = None;
                }
                self.root = root;
                self.pattern = i;
            }
            Flats(on) => self.flats = on,
            AllRoots(on) => {
                self.all_roots = on;
                self.matches = None;
            }
            Find => {
                self.matches = if self.matches.is_some() {
                    None
                } else {
                    Some(self.find(app))
                }
            }
            Play => {
                let seq = self.preview(&app.doc.score.tracks[app.doc.track]);
                if let Err(e) = app.audition(&mut self.player, seq) {
                    self.error = e;
                }
            }
            Stop => self.player = None,
            Show(piano) => {
                let v = &mut app.instruments;
                v.root = self.root;
                v.pattern = self.pattern;
                v.flats = self.flats;
                v.scale = true;
                if piano {
                    v.keyboard = true;
                } else {
                    v.fretboard = true;
                }
                return true;
            }
        }
        false
    }
}
