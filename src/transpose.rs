//! Transpose attacks in written time. A change of string is resolved before the score is touched.
use crate::{App, Change, chord, harmonics, pitch, tuning, voices::Span};
use cecilia_core::{Chord, KeySignature, Note, Score, Track, TrackKind, staff};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Semitones,
    Chromatic,
    Diatonic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    Diminished,
    Minor,
    Perfect,
    Major,
    Augmented,
}

impl std::fmt::Display for Quality {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use Quality::*;
        f.write_str(match self {
            Diminished => "Dim",
            Minor => "Min",
            Perfect => "Perfect",
            Major => "Maj",
            Augmented => "Aug",
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Settings {
    pub mode: Mode,
    pub semitones: i8,
    pub degree: u8,
    pub quality: Quality,
    pub down: bool,
    pub octaves: u8,
    pub selection: bool,
    pub all: bool,
    pub keys: bool,
    pub chords: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::Semitones,
            semitones: 1,
            degree: 3,
            quality: Quality::Major,
            down: false,
            octaves: 0,
            selection: false,
            all: false,
            keys: false,
            chords: false,
        }
    }
}

pub struct Editor {
    pub options: Settings,
    pub range: Option<String>,
    pub warning: String,
}

impl Editor {
    pub fn open(a: &App) -> Self {
        let lang = a.language;
        let range = a.playback_span().map(|(a, b)| {
            lang.format(
                "Bars {}–{}",
                &[
                    format_args!("{}", a.beat.bar + 1),
                    format_args!("{}", b.beat.bar + 1),
                ],
            )
        });
        Self {
            options: Settings {
                selection: range.is_some(),
                ..Default::default()
            },
            range,
            warning: String::new(),
        }
    }
}

impl Settings {
    pub fn qualities(degree: u8) -> &'static [Quality] {
        use Quality::*;
        match degree {
            1 => &[Perfect, Augmented],
            4 | 5 => &[Perfect, Diminished, Augmented],
            _ => &[Major, Minor, Diminished, Augmented],
        }
    }

    fn sign(self) -> i32 {
        if self.down { -1 } else { 1 }
    }
    fn steps(self) -> i32 {
        self.sign() * (i32::from(self.degree) - 1 + 7 * i32::from(self.octaves))
    }

    pub fn distance(self) -> i32 {
        use Quality::*;
        if self.mode == Mode::Semitones {
            return i32::from(self.semitones);
        }
        let base = staff::letter_midi(i32::from(self.degree) - 1, 0) - 12;
        let change = match self.quality {
            Major | Perfect => 0,
            Minor => -1,
            Diminished if matches!(self.degree, 1 | 4 | 5) => -1,
            Diminished => -2,
            Augmented => 1,
        };
        self.sign() * (base + change + 12 * i32::from(self.octaves))
    }

    pub fn target(
        self,
        midi: u8,
        key: i8,
        alter: Option<i8>,
    ) -> Result<(u8, Option<i8>), &'static str> {
        let (letter, _, octave) = pitch::spelling(midi, key, alter);
        let d = octave * 7 + letter as i32 + self.steps();
        let dest = match self.mode {
            Mode::Diatonic if self.degree == 1 => i32::from(midi) + self.steps() / 7 * 12,
            Mode::Diatonic => staff::letter_midi(d, key),
            _ => i32::from(midi) + self.distance(),
        };
        if !(0..=127).contains(&dest) {
            return Err("Pitch outside MIDI range");
        }
        // A diminished fifth and an augmented fourth share a fret, but not a staff position.
        let accidental = dest - staff::letter_midi(d, 0);
        let spelling = (self.mode != Mode::Semitones && (-2..=2).contains(&accidental))
            .then_some(accidental as i8);
        Ok((dest as u8, spelling))
    }

    pub fn key(self, mut key: KeySignature) -> KeySignature {
        let shift = self.distance().rem_euclid(12);
        if shift == 0 || self.mode == Mode::Diatonic {
            return key;
        }
        let old = i32::from(key.accidentals);
        // A fifth advances the tonic seven semitones and four letter names.
        key.accidentals = (-7i8..=7)
            .filter(|&k| ((i32::from(k) - old) * 7).rem_euclid(12) == shift)
            .min_by_key(|&k| {
                (
                    self.mode == Mode::Chromatic
                        && ((i32::from(k) - old) * 4 - self.steps()).rem_euclid(7) != 0,
                    k.abs(),
                )
            })
            .unwrap_or(key.accidentals);
        key
    }

    pub fn commit(self, a: &mut App) -> Result<(), String> {
        let unison = match self.mode {
            Mode::Diatonic => self.steps() == 0,
            Mode::Chromatic => self.distance() == 0 && self.steps() == 0,
            Mode::Semitones => self.semitones == 0,
        };
        if unison {
            return Ok(());
        }
        let score = &a.doc.score;
        let span = if self.selection {
            Some(Span::selected(a).ok_or("Select a range to transpose")?)
        } else {
            None
        };
        let range = span
            .as_ref()
            .map_or(0..score.master_bars.len(), |s| s.start.bar..s.end.bar + 1);
        let mut parts = Vec::new();
        for (index, track) in score.tracks.iter().enumerate() {
            if (!self.all && index != a.doc.track) || track.kind == TrackKind::Drums {
                continue;
            }
            if span.is_some() && crate::simile::splits_pair(track, range.clone()) {
                return Err(a.language.format(
                    "Track {} separates a repeat from its source. Expand it first",
                    &[format_args!("{}", index + 1)],
                ));
            }
            let next = self
                .part(index, score, span.as_ref(), a.language)
                .map_err(|e| {
                    a.language.format(
                        "Track {} · {e}",
                        &[
                            format_args!("{}", index + 1),
                            format_args!("{}", a.language.tr(&e)),
                        ],
                    )
                })?;
            if &next != track {
                parts.push((index, next));
            }
        }
        let mut keys = vec![];
        if self.keys && self.all && self.mode != Mode::Diatonic {
            for bar in range {
                let old = score.master_bars[bar].key_signature;
                let new = self.key(old);
                if old != new {
                    keys.push((bar, new));
                }
            }
        }
        if !parts.is_empty() || !keys.is_empty() {
            a.edit(Change::Parts(parts, keys));
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Link {
    group: usize,
    shift: i16,
    alter: Option<i8>,
    slur: bool,
}

#[derive(Default)]
struct Fingering {
    positions: Vec<(usize, usize, usize, usize)>,
    choices: Vec<Vec<Note>>,
}

fn choices(
    board: &tuning::Editor,
    track: &Track,
    n: &Note,
    shift: i16,
    alter: Option<i8>,
) -> Vec<Note> {
    let mut options: Vec<_> = (0..track.strings.len())
        .filter_map(|s| board.placement(n, track, s, true, shift))
        .map(|mut note| {
            note.alter = alter;
            note
        })
        .collect();
    options.sort_by_key(|p| (p.string != n.string, p.fret.abs_diff(n.fret)));
    options
}

impl Settings {
    fn part(
        self,
        track: usize,
        score: &Score,
        span: Option<&Span>,
        lang: crate::locale::Language,
    ) -> Result<Track, String> {
        let source = &score.tracks[track];
        let mut part = source.clone();
        let fretted = source.kind == TrackKind::Fretted;
        if fretted && !(1..=10).contains(&source.strings.len()) {
            return Err("Unsupported string count".into());
        }
        let board = tuning::Editor::new(source);
        let mut links = Vec::<BTreeMap<u8, Link>>::new();
        let mut allowed = Vec::<u16>::new();
        let mut attacks = BTreeMap::new();
        for (bar, b) in part.bars.iter_mut().enumerate() {
            let key = score
                .master_bars
                .get(bar)
                .ok_or("Track and bar counts differ")?
                .key_signature
                .accidentals;
            links.resize_with(b.voices.len(), BTreeMap::new);
            for (v, voice) in b.voices.iter_mut().enumerate() {
                let mut tick = 0;
                for (i, beat) in voice.beats.iter_mut().enumerate() {
                    let selected = span.is_none_or(|s| s.contains(track, v, bar, i, tick));
                    let problem = |e: &str| lang.beat_error(bar, v, i, e);
                    if selected
                        && self.chords
                        && fretted
                        && let Some(c) = &mut beat.chord
                    {
                        self.diagram(c, source, &board, key).map_err(problem)?;
                    }
                    let previous = std::mem::take(&mut links[v]);
                    // Grace beats share a tick with the main attack but are played separately.
                    let order = if beat.ticks() == 0 {
                        (v, i)
                    } else {
                        (usize::MAX, 0)
                    };
                    for (index, n) in beat.notes.iter_mut().enumerate() {
                        if fretted && usize::from(n.string) >= source.strings.len() {
                            return Err(problem("Invalid string"));
                        }
                        let lane = if fretted { n.string } else { n.fret };
                        let prev = previous.get(&lane);
                        let (shift, alter) = if n.tie {
                            prev.map_or((0, n.alter), |p| (p.shift, p.alter))
                        } else if selected && !n.dead {
                            let mut sounding = n.clone();
                            sounding.fret = harmonics::sounding_fret(n);
                            let midi = source.pitch_of(&sounding);
                            let (to, alt) = self.target(midi, key, n.alter).map_err(problem)?;
                            (i16::from(to) - i16::from(midi), alt)
                        } else {
                            (0, n.alter)
                        };
                        let group = prev.filter(|p| n.tie || p.slur).map_or_else(
                            || {
                                allowed.push(u16::MAX);
                                allowed.len() - 1
                            },
                            |p| p.group,
                        );
                        links[v].insert(
                            lane,
                            Link {
                                group,
                                shift,
                                alter,
                                slur: tuning::links_next(n),
                            },
                        );
                        if !fretted {
                            if shift == 0 && n.alter == alter {
                                continue;
                            }
                            let fret = u8::try_from(i16::from(n.fret) + shift)
                                .map_err(|_| problem("Note out of range"))?;
                            pitch::refret(n, fret, 127, Default::default()).map_err(problem)?;
                            n.alter = alter;
                            continue;
                        }
                        let options = if shift == 0 {
                            n.alter = alter;
                            vec![n.clone()]
                        } else {
                            choices(&board, source, n, shift, alter)
                        };
                        // A slide, hammer or tie can cross the selection and a barline. Pick one
                        // string capable of playing the whole chain before placing the attack.
                        allowed[group] &= options.iter().fold(0, |mask, n| mask | (1 << n.string));
                        if allowed[group] == 0 {
                            return Err(problem("No string or fret preserves pitch and technique"));
                        }
                        let chord = attacks
                            .entry((bar, tick, order))
                            .or_insert_with(Fingering::default);
                        chord.positions.push((v, i, index, group));
                        chord.choices.push(options);
                    }
                    tick += beat.ticks();
                }
            }
        }
        let mut until = [(0, 0); 10];
        for ((bar, tick, _), chord) in attacks {
            chord
                .apply(
                    &board,
                    &mut part.bars[bar],
                    bar,
                    tick,
                    &mut allowed,
                    &mut until,
                )
                .map_err(|e| {
                    lang.format(
                        "Bar {} · Beat {:.2}  {e}",
                        &[
                            format_args!("{}", bar + 1),
                            format_args!("{:.2}", 1. + f64::from(tick) / 960.),
                            format_args!("{}", lang.tr(e)),
                        ],
                    )
                })?;
        }
        // A simile always performs its source, even across a change of key.
        let changed = part
            .bars
            .iter()
            .zip(&source.bars)
            .enumerate()
            .filter_map(|(i, (a, b))| (a != b && a.simile.is_none()).then_some(i))
            .collect::<Vec<_>>();
        crate::simile::sync(&mut part, changed);
        Ok(part)
    }

    fn diagram(
        self,
        shape: &mut Chord,
        t: &Track,
        board: &tuning::Editor,
        key: i8,
    ) -> Result<(), &'static str> {
        let tuning: Vec<_> = t.strings.iter().map(|n| n.saturating_add(t.capo)).collect();
        let recognized = chord::parse(&shape.name)
            .filter(|f| f.matches_shape(&chord::shape_tuning(&tuning, t.partial, shape), shape));
        let mut notes = Vec::new();
        let mut rows = Vec::new();
        for (s, &fret) in shape.frets.iter().enumerate() {
            let Some(fret) = fret else {
                continue;
            };
            if s >= t.strings.len() {
                return Err("Invalid chord string");
            }
            let note = Note::new(s as u8, fret);
            let midi = t.pitch_of(&note);
            let (to, alt) = self.target(midi, key, None)?;
            rows.push(choices(
                board,
                t,
                &note,
                i16::from(to) - i16::from(midi),
                alt,
            ));
            notes.push(note);
        }
        if notes.is_empty() {
            return Ok(());
        }
        let fitted = board.fit(rows, 0)?;
        for barre in &mut shape.barres {
            if self.mode == Mode::Diatonic
                || notes
                    .iter()
                    .zip(&fitted)
                    .any(|(n, moved)| n.string != moved.string)
            {
                return Err("Cannot keep barre. Exclude chords");
            }
            barre.fret = u8::try_from(i32::from(barre.fret) + self.distance())
                .ok()
                .filter(|&f| f > 0 && f <= t.available_frets())
                .ok_or("Barre out of range")?;
        }
        crate::chord::refit(shape, &fitted, t.strings.len())?;
        shape.first_fret = chord::position(&shape.frets);
        // GPIF lacks a manual-name flag. Rename only labels confirmed by the actual voicing.
        if let Some(formula) = recognized {
            let flats = self
                .key(KeySignature {
                    accidentals: key,
                    minor: false,
                })
                .accidentals
                < 0;
            // Am7/C and C6 share their pitches. Respect the chosen root when shifting both notes.
            let new = if self.mode == Mode::Diatonic {
                // A diatonic shift can change the chord quality and its degrees.
                shape.omitted = 0;
                chord::identify(
                    &chord::shape_tuning(&tuning, t.partial, shape),
                    &shape.frets,
                    flats,
                )
            } else {
                let mut shifted = formula.shift(self.distance().rem_euclid(12) as usize);
                shifted.flats = flats;
                shifted.name()
            };
            if new.is_empty() {
                return Err("Transposed chord unknown");
            }
            shape.name = new;
        }
        Ok(())
    }
}

impl Fingering {
    fn apply(
        mut self,
        board: &tuning::Editor,
        measure: &mut cecilia_core::Bar,
        bar: usize,
        tick: u32,
        allowed: &mut [u16],
        until: &mut [(usize, u32); 10],
    ) -> Result<(), &'static str> {
        let reserved = until
            .iter()
            .enumerate()
            .filter(|(_, end)| **end > (bar, tick))
            .fold(0, |bits, (s, _)| bits | (1 << s));
        for (row, &(_, _, _, group)) in self.choices.iter_mut().zip(&self.positions) {
            row.retain(|n| allowed[group] & (1 << n.string) != 0);
        }
        // Match simultaneous attacks together, so one voice cannot take the only
        // playable string for another. Leave untouched voices outside the span alone.
        let fixed = self
            .positions
            .iter()
            .zip(&self.choices)
            .all(|(&(v, i, j, _), row)| {
                row.as_slice() == std::slice::from_ref(&measure.voices[v].beats[i].notes[j])
            });
        let notes = if fixed {
            self.choices.into_iter().flatten().collect()
        } else {
            board.fit(self.choices, reserved)?
        };
        for (n, (v, i, j, group)) in notes.into_iter().zip(self.positions) {
            let beat = &mut measure.voices[v].beats[i];
            let s = n.string as usize;
            until[s] = until[s].max((bar, tick + beat.ticks()));
            allowed[group] = 1 << s;
            beat.notes[j] = n;
        }

        Ok(())
    }
}
