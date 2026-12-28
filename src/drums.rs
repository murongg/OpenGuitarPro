//! Percussion note identity, staff selection and the legacy GP5 string mask.
use crate::{App, Change, Document, Msg, Selection, Tool};
use cecilia_core::{
    Notation, Note, Score, Track,
    drums::{LINES, position},
};
use cecilia_engrave::{StaffPos, display::BeatRef};

// MIDI keys address real hits. Only the cursor can address an empty TAB row.
const EMPTY: u8 = 128;
impl Document {
    fn drum_rows(&self, beat: BeatRef) -> &[(u8, u8)] {
        self.layout
            .beats
            .get(&beat)
            .and_then(|b| {
                b.staves.iter().find_map(|staff| match staff {
                    StaffPos::Strings { drum_keys, .. } => Some(drum_keys.as_slice()),
                    _ => None,
                })
            })
            .unwrap_or_default()
    }
    pub fn tab_row(&self, n: Selection) -> u8 {
        if !self.score.tracks[n.beat.track].is_percussion() {
            return n.string;
        }
        if n.string >= EMPTY {
            return n.string - EMPTY;
        }
        self.drum_rows(n.beat)
            .iter()
            .find(|&&(_, k)| k == n.string)
            .map_or_else(|| cecilia_core::drums::lane(key(n)), |&(row, _)| row)
    }
    pub fn tab_string(&self, b: BeatRef, row: u8) -> u8 {
        if !self.score.tracks[b.track].is_percussion() {
            return row;
        }
        self.drum_rows(b)
            .iter()
            .find(|&&(r, _)| r == row)
            .map_or(EMPTY.saturating_add(row), |&(_, k)| k)
    }
    pub fn drum_cursor_valid(&self, n: Selection) -> bool {
        if n.string < EMPTY {
            return true;
        }
        let row = usize::from(n.string - EMPTY);
        self.layout
            .beats
            .get(&self.anchor(n.beat))
            .is_some_and(|b| {
                b.staves
                    .iter()
                    .any(|s| matches!(s, StaffPos::Strings { ys, .. } if row < ys.len()))
            })
    }
}
const BOTTOM: i32 = 30;

pub fn prepare(track: &mut Track) {
    // GPIF groups crash and ride in one lane. Use the MIDI key as the editing
    // address so hitting or deleting either never replaces the other.
    for note in track
        .bars
        .iter_mut()
        .flat_map(|b| &mut b.voices)
        .flat_map(|v| &mut v.beats)
        .flat_map(|b| &mut b.notes)
    {
        note.string = note.fret;
    }
}

pub fn legacy(score: &mut Score) -> Result<(), String> {
    for t in score.tracks.iter_mut().filter(|t| t.is_percussion()) {
        // GP5 encodes at most one note per bit of a seven-position mask.
        let mut lanes = 6;
        for beat in t
            .bars
            .iter_mut()
            .flat_map(|b| &mut b.voices)
            .flat_map(|v| &mut v.beats)
        {
            if beat.notes.len() > 7 {
                return Err("GP5 allows seven drum notes per beat. Use .gp".into());
            }
            lanes = lanes.max(beat.notes.len());
            for (i, q) in beat.notes.iter_mut().enumerate() {
                q.string = i as u8;
            }
        }
        t.strings = vec![0; lanes];
    }
    Ok(())
}

type DrumBeat = (usize, usize, usize, u32, u32, Vec<(u8, Option<u8>)>);
fn hits(score: &Score) -> impl Iterator<Item = DrumBeat> + '_ {
    score
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| t.is_percussion())
        .flat_map(|(i, t)| {
            t.bars.iter().enumerate().flat_map(move |(j, b)| {
                b.voices.iter().enumerate().flat_map(move |(v, voice)| {
                    voice
                        .beats
                        .iter()
                        .scan(0, move |tick, b| {
                            let from = *tick;
                            *tick += b.ticks();
                            let mut keys = b
                                .notes
                                .iter()
                                .map(|n| (n.fret, n.drum_row))
                                .collect::<Vec<_>>();
                            keys.sort_unstable();
                            Some((i, j, v, from, b.ticks(), keys))
                        })
                        .filter(|h| !h.5.is_empty())
                })
            })
        })
}

pub fn preserved(source: &Score, saved: &Score) -> bool {
    source
        .tracks
        .iter()
        .map(Track::is_percussion)
        .eq(saved.tracks.iter().map(Track::is_percussion))
        && hits(source).eq(hits(saved))
}

pub fn key(n: Selection) -> u8 {
    match n.string {
        0 => 38,
        EMPTY.. => [49, 42, 38, 50, 43, 36]
            .get((n.string - EMPTY) as usize)
            .copied()
            .unwrap_or(38),
        k => k,
    }
}
pub fn line(n: Selection) -> i32 {
    BOTTOM + position(key(n))
}

pub fn unsupported(msg: &Msg) -> bool {
    if let Msg::Mark(action) = msg {
        return !crate::marks::supports_drums(action);
    }
    matches!(
        msg,
        Msg::Chord
            | Msg::Library
            | Msg::Tuning
            | Msg::Harmonic
            | Msg::BodyHit(_)
            | Msg::SustainPedal
            | Msg::Wah(_)
            | Msg::Whammy
            | Msg::Bend
            | Msg::Trill
            | Msg::Fingering(_)
            | Msg::Scales
            | Msg::AutoPosition
            | Msg::ResonanceOptions(_)
            | Msg::Tie
            | Msg::TieBeat
            | Msg::Pitch(_)
            | Msg::Octave(_)
            | Msg::Notation(cecilia_core::Notation::Jianpu | cecilia_core::Notation::Slash)
            | Msg::Stroke(_)
            | Msg::BarVibrato(_)
            | Msg::Tool(
                Tool::Dead
                    | Tool::Natural
                    | Tool::Slide(_)
                    | Tool::Vibrato
                    | Tool::WideVibrato
                    | Tool::Resonance(_)
                    | Tool::Hammer
                    | Tool::Tap(_)
                    | Tool::LeftTap
                    | Tool::Pick(_)
            )
    )
}

impl App {
    pub fn drums(&self) -> bool {
        self.doc.score.tracks[self.doc.track].is_percussion()
    }

    pub fn reject_drum_tool(&mut self, msg: &Msg) -> bool {
        if self.drums() && unsupported(msg) {
            self.status = "Not available for drums".into();
            return true;
        }
        false
    }

    pub fn drum_on_line(&self, n: Selection, line: i32) -> u8 {
        self.doc
            .beat(n)
            .notes
            .iter()
            .find(|q| position(q.fret) == line - BOTTOM)
            .map_or(n.string, |q| q.fret)
    }

    pub fn select_drum_line(&mut self, mut n: Selection, line: i32) {
        let Some(keys) = LINES.get((line - BOTTOM + 1) as usize) else {
            return;
        };
        if self.staff_line(n) != line {
            n.string = self.drum_on_line(
                Selection {
                    string: keys[0],
                    ..n
                },
                line,
            );
        }
        self.focus_note(n);
    }

    pub fn drum_label(&self, n: Selection, lang: crate::locale::Language) -> String {
        if self.input_mode() == Notation::Tab
            && (self.pending.is_some() || self.doc.fret(n).is_none())
        {
            return format!("MIDI  {}", self.entry_label(n));
        }
        let k = key(n);
        format!("{}  ·  {}", lang.tr(name(k)), k)
    }

    pub fn sync_drum_cursor(&mut self) {
        let Some(mut n) = self.selected else { return };
        if self.input_mode() == Notation::Tab {
            if self.doc.fret(n).is_none() {
                n.string = self.doc.tab_string(n.beat, self.doc.tab_row(n));
            }
        } else if n.string >= EMPTY {
            n.string = key(n);
            n.string = self.drum_on_line(n, line(n));
        }
        self.selected = Some(n);
    }

    pub fn drum_digit(&mut self, d: u8) {
        let Some(n) = self.selected else { return };
        if self.input_mode() == Notation::Tab {
            if let Some((first, ..)) = self.pending.take() {
                let k = first * 10 + d;
                if (27..=87).contains(&k) {
                    self.hit_drum(n, k, false);
                    return;
                }
            } else if (2..=8).contains(&d) {
                self.pending = Some((d, iced::time::Instant::now(), self.history.len()));
                return;
            }
            self.status = "Enter MIDI number 27–87".into();
            return;
        }
        let keys = LINES[(position(key(n)) + 1) as usize];
        if let Some(&k) = d.checked_sub(1).and_then(|i| keys.get(i as usize)) {
            self.hit_drum(n, k, false);
        } else {
            self.status = self
                .language
                .format("Use digits 1–{}", &[format_args!("{}", keys.len())]);
        }
    }

    pub fn hit_drum(&mut self, mut n: Selection, k: u8, toggle: bool) {
        if !(27..=87).contains(&k) || !self.doc.editable(n) {
            return;
        }
        let row = (!toggle && self.input_mode() == Notation::Tab)
            .then(|| self.doc.tab_row(n))
            .filter(|&r| r < 6);
        let mut b = self.doc.beat(n).clone();
        if b.note_on_string(k).is_some() {
            n.string = k;
            self.focus_note(n);
            if toggle {
                let _ = self.update(Msg::Delete);
            }
            return;
        }
        if !toggle && let Some(q) = b.notes.iter_mut().find(|q| q.string == n.string) {
            q.string = k;
            q.fret = k;
            q.drum_row = row.or(q.drum_row);
        } else {
            let mut q = Note::new(k, k);
            q.drum_row = row;
            q.velocity = self.doc.entry_velocity(n);
            b.notes.push(q);
            b.empty = false;
        }
        n.string = k;
        self.edit(Change::Note(n, Box::new(b)));
    }
}

const NAMES: [&str; 61] = [
    "High Q",
    "Slap",
    "Scratch",
    "Reverse scratch",
    "Sticks",
    "Square",
    "Metronome",
    "Bell",
    "Bass drum",
    "Kick",
    "Rim",
    "Snare",
    "Clap",
    "Electric snare",
    "Low floor tom",
    "Closed hi-hat",
    "Floor tom",
    "Pedal hi-hat",
    "Low tom",
    "Open hi-hat",
    "Mid tom",
    "High mid tom",
    "Crash",
    "High tom",
    "Ride",
    "China",
    "Ride bell",
    "Tambourine",
    "Splash",
    "Cowbell",
    "Crash 2",
    "Vibraslap",
    "Ride 2",
    "High bongo",
    "Low bongo",
    "Mute conga",
    "High conga",
    "Low conga",
    "High timbale",
    "Low timbale",
    "High agogo",
    "Low agogo",
    "Cabasa",
    "Maracas",
    "Short whistle",
    "Long whistle",
    "Short guiro",
    "Long guiro",
    "Claves",
    "High woodblock",
    "Low woodblock",
    "Mute cuica",
    "Open cuica",
    "Mute triangle",
    "Triangle",
    "Shaker",
    "Bells",
    "Chimes",
    "Castanets",
    "Mute surdo",
    "Surdo",
];

pub fn name(k: u8) -> &'static str {
    k.checked_sub(27)
        .and_then(|i| NAMES.get(i as usize))
        .copied()
        .unwrap_or("Percussion")
}
