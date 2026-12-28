//! Both instrument views address the active voice, independently of the displayed staves.
use crate::{App, Msg, Selection, scales::SCALES};
use cecilia_core::{Note, Track};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    Beat,
    Bar,
    Next,
}

#[derive(Default)]
pub struct Views {
    pub drums: bool,
    pub drum_group: usize,
    pub fretboard: bool,
    pub keyboard: bool,
    pub left: bool,
    pub hide_hover: bool,
    pub scope: Scope,
    pub scale: bool,
    pub flats: bool,
    pub root: u8,
    pub pattern: usize,
    pub plain_root: bool,
}

#[derive(Debug, Clone, Copy)]
pub enum Action {
    Drum(u8),
    DrumGroup(usize),
    Fretboard,
    Keyboard,
    LeftHanded,
    Scale,
    Root(u8),
    Pattern(usize),
    Highlight,
    Hover,
    Display(Scope),
    Fret(u8, u8),
    Advance(u8, u8),
    Key(u8),
}

impl Views {
    pub fn names(&self) -> &'static [&'static str; 12] {
        crate::scales::names(self.flats)
    }

    pub fn scale_mark(&self, pitch: u8) -> Option<bool> {
        let interval = (pitch % 12 + 12 - self.root) % 12;
        (self.scale && SCALES[self.pattern].1.contains(&interval))
            .then_some(interval == 0 && !self.plain_root)
    }
}

pub struct Mark {
    pub string: u8,
    pub fret: u8,
    pub pitch: u8,
    pub current: bool,
}

pub(crate) fn sounding(track: &Track, note: &Note) -> u8 {
    track.pitch_of(&Note::new(
        note.string,
        crate::harmonics::sounding_fret(note),
    ))
}

pub fn fret_for(track: &Track, string: u8, pitch: u8) -> Option<u8> {
    let open = track
        .strings
        .get(string as usize)?
        .checked_add(track.capo)?;
    let fret = pitch.checked_sub(open)?;
    if pitch > 127 || fret > track.available_frets() {
        return None;
    }
    track.partial.tab(string as usize, fret)
}

impl App {
    fn instrument_target(&self) -> Option<Selection> {
        if !self.playing && self.listening.is_none() {
            if self.simile_cursor.is_some() {
                return None;
            }
            if let Some(n) = self.selected {
                return Some(n);
            }
        }
        let beat = if self.playing || self.listening.is_some() {
            self.doc.instrument_beat(self.display_time())?
        } else {
            self.doc.at_playhead(self.position, self.doc.active_voice)?
        };
        Some(Selection {
            beat,
            string: self.doc.first_string(beat),
        })
    }

    pub fn instrument_action(&mut self, action: Action) {
        use Action::*;
        let drums = self.drums();
        let views = &mut self.instruments;
        match action {
            DrumGroup(i) => views.drum_group = i,
            Fretboard if drums => views.drums ^= true,
            Drum(k) if drums && !self.playing => {
                if let Some(n) = self.instrument_target() {
                    self.hit_drum(n, k, true);
                }
            }
            Drum(_) => (),
            Fret(..) | Advance(..) | Key(_) | Keyboard if drums => (),
            Fretboard => views.fretboard ^= true,
            Keyboard => views.keyboard ^= true,
            LeftHanded => views.left ^= true,
            Hover => views.hide_hover ^= true,
            Scale => views.scale ^= true,
            Highlight => views.plain_root ^= true,
            Root(root) => views.root = root % 12,
            Pattern(i) => views.pattern = i.min(SCALES.len() - 1),
            Display(scope) => views.scope = scope,
            Fret(..) | Advance(..) | Key(_) if self.playing => (),
            Fret(..) | Advance(..) | Key(_) => {
                let Some(mut n) = self.instrument_target().filter(|&n| self.doc.editable(n)) else {
                    self.status = "Select an editable beat on this track".into();
                    return;
                };
                let t = &self.doc.score.tracks[self.doc.track];
                let beat = self.doc.beat(n);
                let (string, fret) = match action {
                    Fret(s, f) | Advance(s, f) => (s, f),
                    Key(p) => {
                        // A piano key doesn't identify a string. Never displace another chord tone.
                        let target = beat
                            .notes
                            .iter()
                            .filter(|q| !q.dead && sounding(t, q) == p)
                            .min_by_key(|q| q.string != n.string)
                            .map(|q| (q.string, q.fret))
                            .or_else(|| {
                                (0..t.strings.len() as u8)
                                    .filter(|&s| beat.note_on_string(s).is_none())
                                    .filter_map(|s| Some((s, fret_for(t, s, p)?)))
                                    .min_by_key(|&(s, f)| (f, s != n.string))
                            });
                        let Some(target) = target else {
                            self.status = "No available string for this pitch".into();
                            return;
                        };
                        target
                    }
                    _ => unreachable!(),
                };
                n.string = string;
                if !self.doc.editable(n) {
                    return;
                }
                let advance = matches!(action, Advance(..));
                if !advance
                    && beat
                        .note_on_string(string)
                        .is_some_and(|q| q.fret == fret && !q.dead)
                {
                    self.focus_note(n);
                    let _ = self.update(Msg::Delete);
                } else if t.strings[string as usize]
                    .saturating_add(t.capo)
                    .saturating_add(t.partial.sounding(string as usize, fret))
                    <= 127
                {
                    if !self.write_fret(n, fret, false) || !advance {
                        return;
                    }
                    // An already present pitch is a successful write without a focus change.
                    self.focus_note(n);
                    self.step(true);
                }
            }
        }
    }

    fn next_instrument_beat(&self, n: Selection) -> Option<&cecilia_core::Beat> {
        let mut b = n.beat;
        let bars = &self.doc.score.tracks[b.track].bars;
        let voice = &bars[b.bar].voices[b.voice];
        b.beat += 1;
        if self.playing || self.listening.is_some() {
            let seq = &self.doc.sequence;
            let tick = seq.tick_at_time(self.display_time());
            let i = seq
                .bars()
                .partition_point(|p| p.start <= tick)
                .checked_sub(1)?;
            let bar = seq.bars()[i];
            let at = if b.beat < voice.beats.len() {
                self.doc
                    .performed(b, self.doc.location(b)?)
                    .tick
                    .min(bar.ticks)
            } else {
                bar.ticks
            };
            let next = seq.time_at_tick(bar.start + u64::from(at));
            let (start, end) = self.selection_onsets().unwrap_or((0., seq.duration));
            // Never preview a note outside the selection at the loop seam.
            let time = if next < end {
                next
            } else if self.looping {
                start
            } else {
                return None;
            };
            b = self.doc.instrument_beat(time)?;
        } else if b.beat >= voice.beats.len() {
            b.bar += 1;
            b.beat = 0;
        }
        bars.get(b.bar)?.voices.get(b.voice)?.beats.get(b.beat)
    }

    pub fn instrument_notes(&self) -> Vec<Mark> {
        let Some(n) = self.instrument_target() else {
            return vec![];
        };
        let t = &self.doc.score.tracks[self.doc.track];
        let b = n.beat;
        let beats = &t.bars[b.bar].voices[b.voice].beats;
        let mut marks = Vec::new();
        let mut add = |beat: &cecilia_core::Beat, current| {
            if beat.effects.dead_slapped {
                return;
            }
            for q in &beat.notes {
                if !q.dead {
                    marks.push(Mark {
                        string: q.string,
                        fret: q.fret,
                        pitch: sounding(t, q),
                        current,
                    });
                }
            }
        };
        if let Some(beat) = beats.get(b.beat) {
            add(beat, true);
        }
        match self.instruments.scope {
            Scope::Beat => (),
            Scope::Bar => {
                for (i, beat) in beats.iter().enumerate() {
                    if i != b.beat {
                        add(beat, false);
                    }
                }
            }
            Scope::Next => {
                if let Some(beat) = self.next_instrument_beat(n) {
                    add(beat, false);
                }
            }
        }
        marks
    }
}
