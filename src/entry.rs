//! On the standard staff the caret has a written pitch even before a note exists.
use crate::{App, Document, Selection, instruments::fret_for, pitch, tuning};
use cecilia_core::{Notation, Note, Staff, Track, Voice, staff};

impl Document {
    pub fn standard_staff(&self, track: usize) -> Option<usize> {
        self.score.tracks[track]
            .staves()
            .iter()
            .position(|s| matches!(s, Staff::Standard(_)))
    }

    fn offset(&self, n: Selection) -> i32 {
        let clef = self.score.tracks[n.beat.track].staff_clef();
        let transpose = if self.concert { 0 } else { clef.transpose() };
        transpose - 12 * i32::from(self.score.tracks[n.beat.track].bar_clef(n.beat.bar).octave)
            + self.beat(n).effects.ottava.written_offset()
    }

    fn key_at(&self, n: Selection) -> i8 {
        self.score.master_bars[n.beat.bar].key_signature.accidentals
    }

    fn written(&self, n: Selection, note: &Note) -> i32 {
        let midi = self.score.tracks[n.beat.track].pitch_of(note);
        let (step, _, octave) = pitch::spelling(midi, self.key_at(n), note.alter);
        (octave + self.offset(n) / 12) * 7 + step as i32
    }

    fn sounding(&self, n: Selection, line: i32) -> Option<u8> {
        u8::try_from(staff::letter_midi(line, self.key_at(n)) - self.offset(n))
            .ok()
            .filter(|&p| p <= 127)
    }
}

impl App {
    pub fn input_mode(&self) -> Notation {
        let t = &self.doc.score.tracks[self.doc.track];
        let mask = crate::notation::flags(t);
        [
            self.input,
            Notation::Tab,
            Notation::Standard,
            Notation::Jianpu,
        ]
        .into_iter()
        .find(|&kind| mask & crate::notation::bit(kind) != 0)
        .unwrap_or(Notation::Slash)
    }

    pub fn on_standard(&self) -> bool {
        self.input_mode() == Notation::Standard
    }

    pub fn cycle_input(&mut self, reverse: bool) {
        if self.playing {
            return;
        }
        let t = &self.doc.score.tracks[self.doc.track];
        let modes: Vec<_> = t
            .staves()
            .into_iter()
            .map(|s| s.notation())
            .filter(|s| *s != Notation::Slash)
            .collect();
        let input = self.input_mode();
        let Some(at) = modes.iter().position(|&mode| mode == input) else {
            return;
        };
        self.input = modes[(at + if reverse { modes.len() - 1 } else { 1 }) % modes.len()];
    }

    pub fn sync_number_cursor(&mut self) {
        let Some(mut n) = self.selected else { return };
        if self.range_anchor.is_some()
            || self.input_mode() != Notation::Jianpu
            || self.doc.stack_numbers && self.doc.fret(n).is_some()
        {
            return;
        }
        let t = &self.doc.score.tracks[n.beat.track];
        if let Some(low) = self.doc.beat(n).notes.iter().min_by_key(|q| t.pitch_of(q)) {
            n.string = low.string;
            self.selected = Some(n);
        }
    }

    pub fn number_octave(&self, n: Selection) -> i32 {
        let origin = self.doc.score.master_bars[n.beat.bar]
            .key_signature
            .numbered_origin();
        let line = self
            .doc
            .beat(n)
            .note_on_string(n.string)
            .map(|q| self.doc.written(n, q))
            .or(self.empty_line)
            .unwrap_or(origin);
        (line - origin).div_euclid(7)
    }

    pub fn enter_number(&mut self, digit: u8) -> Result<(), &'static str> {
        let Some(n) = self.selected.filter(|&n| self.doc.editable(n)) else {
            return Ok(());
        };
        let beat = self.doc.beat(n);
        match digit {
            0 if beat.notes.len() > 1 => {
                return Err("Press R to replace the entire chord with a rest");
            }
            0 if !beat.notes.is_empty()
                && connected(&self.doc.score.tracks[n.beat.track], n).len() > 1 =>
            {
                return Err("Remove ties or legato before inserting a rest");
            }
            0 => {
                let _ = self.update(crate::Msg::Tool(crate::Tool::Rest));
                return Ok(());
            }
            1..=7 => (),
            _ => return Err("1–7 Degree, 0 Rest, ↑↓ Octave"),
        }
        let key = self.doc.score.master_bars[n.beat.bar].key_signature;
        let line = key.numbered_origin() + self.number_octave(n) * 7 + i32::from(digit) - 1;
        let p = self.doc.sounding(n, line).ok_or("Pitch out of range")?;
        if beat
            .note_on_string(n.string)
            .is_some_and(|q| !q.dead && self.doc.score.tracks[n.beat.track].pitch_of(q) == p)
        {
            return Ok(());
        }
        self.put_pitch(n, p, None)
    }

    pub fn number_octave_step(&mut self, up: bool) -> Result<(), &'static str> {
        let Some(n) = self.selected.filter(|&n| self.doc.editable(n)) else {
            return Ok(());
        };
        let t = &self.doc.score.tracks[n.beat.track];
        if let Some(note) = self.doc.beat(n).note_on_string(n.string) {
            let p = t
                .pitch_of(note)
                .checked_add_signed(if up { 12 } else { -12 })
                .filter(|&p| p <= 127)
                .ok_or("Pitch out of range")?;
            return self.put_pitch(n, p, None);
        }
        let origin = self.doc.score.master_bars[n.beat.bar]
            .key_signature
            .numbered_origin();
        let line = origin + 7 * (self.number_octave(n) + if up { 1 } else { -1 });
        if !(line..line + 7).any(|d| {
            self.doc
                .sounding(n, d)
                .is_some_and(|p| (0..t.strings.len() as u8).any(|s| fret_for(t, s, p).is_some()))
        }) {
            return Err("Octave outside track range");
        }
        self.empty_line = Some(line);
        Ok(())
    }

    pub fn entry_label(&self, n: Selection) -> String {
        if self.doc.score.tracks[n.beat.track].is_percussion() {
            if self.input_mode() == Notation::Tab {
                if let Some((first, ..)) = self.pending {
                    return format!("{first}_");
                }
                if self.doc.fret(n).is_none() {
                    return "—".into();
                }
            }
            return crate::drums::key(n).to_string();
        }
        if self.on_standard()
            && self.doc.fret(n).is_none()
            && let Some(midi) = self.doc.sounding(n, self.staff_line(n))
        {
            return pitch::label(midi, self.doc.key_at(n), None);
        }
        pitch::name(&self.doc, n)
    }

    pub fn staff_line(&self, n: Selection) -> i32 {
        if self.doc.score.tracks[n.beat.track].is_percussion() {
            return crate::drums::line(n);
        }
        if let Some(q) = self.doc.beat(n).note_on_string(n.string) {
            return self.doc.written(n, q);
        }
        self.empty_line.unwrap_or_else(|| {
            self.doc.score.tracks[n.beat.track]
                .bar_clef(n.beat.bar)
                .bottom()
                + 4
        })
    }

    pub fn select_line(&mut self, mut n: Selection, line: i32) {
        if self.drums() {
            return self.select_drum_line(n, line);
        }
        let t = &self.doc.score.tracks[n.beat.track];
        let beat = self.doc.beat(n);
        let existing = beat
            .notes
            .iter()
            .filter(|q| self.doc.written(n, q) == line)
            .min_by_key(|q| q.string != n.string);
        if let Some(q) = existing {
            n.string = q.string;
        } else {
            let midi = self.doc.sounding(n, line);
            let Some(s) = (0..t.strings.len() as u8)
                .filter(|&s| beat.note_on_string(s).is_none())
                .min_by_key(|&s| {
                    (
                        midi.and_then(|p| fret_for(t, s, p)).unwrap_or(u8::MAX),
                        s != n.string,
                    )
                })
            else {
                // The click may already have activated another track. Never edit the old cursor.
                self.pause();
                self.clear_selection();
                if let Some(time) = self.doc.time(n.beat) {
                    self.seek(time);
                }
                self.status = "All strings in use. Select a note".into();
                return;
            };
            n.string = s;
        }
        self.focus_note(n);
        self.empty_line = Some(line);
    }

    pub fn move_line(&mut self, delta: i8) {
        let Some(n) = self.selected else { return };
        let line = self.staff_line(n);
        let t = &self.doc.score.tracks[n.beat.track];
        let mut next = line - i32::from(delta);
        // A full chord has no spare string to represent an empty position.
        let beat = self.doc.beat(n);
        if beat.notes.len() >= t.strings.len() {
            let Some(d) = beat
                .notes
                .iter()
                .map(|q| self.doc.written(n, q))
                .filter(|&d| if delta < 0 { d > line } else { d < line })
                .min_by_key(|d| d.abs_diff(line))
            else {
                return;
            };
            next = d;
        }
        let lowest = t
            .strings
            .iter()
            .enumerate()
            .map(|(i, &p)| p.saturating_add(t.partial.open(i)))
            .min();
        let (Some(low), Some(&high)) = (lowest, t.strings.iter().max()) else {
            return;
        };
        if self.doc.sounding(n, next).is_some_and(|p| {
            // A mouse click can start outside the playable range, especially with a capo.
            if delta < 0 {
                p <= high
                    .saturating_add(t.capo)
                    .saturating_add(t.available_frets())
            } else {
                p >= low.saturating_add(t.capo)
            }
        }) {
            self.select_line(n, next);
        }
    }

    pub fn enter_string(&mut self, digit: u8) -> Result<(), &'static str> {
        let Some(n) = self.selected.filter(|&n| self.doc.editable(n)) else {
            return Ok(());
        };
        let t = &self.doc.score.tracks[n.beat.track];
        let beat = self.doc.beat(n);
        let requested = digit.checked_sub(1);
        if digit as usize > t.strings.len() {
            return Err("Missing string on track");
        }
        let p = if let Some(q) = beat.note_on_string(n.string) {
            t.pitch_of(q)
        } else {
            self.doc
                .sounding(n, self.staff_line(n))
                .ok_or("Pitch out of range")?
        };
        self.put_pitch(n, p, requested)
    }

    fn put_pitch(
        &mut self,
        n: Selection,
        p: u8,
        requested: Option<u8>,
    ) -> Result<(), &'static str> {
        let t = &self.doc.score.tracks[n.beat.track];
        let beat = self.doc.beat(n);
        if let Some(q) = beat.note_on_string(n.string) {
            if q.dead {
                return Err("Edit dead notes in TAB");
            }
            let chain = connected(t, n);
            let tuning = tuning::Editor::new(t);
            let shift = i16::from(p) - i16::from(t.pitch_of(q));
            let head = self.doc.tie_head(n)?.beat;
            if shift != 0
                && !self.doc.stack_numbers
                && self.input_mode() == Notation::Jianpu
                && beat
                    .notes
                    .iter()
                    .any(|other| other.string != q.string && t.pitch_of(other) <= p)
            {
                return Err("Expand the chord before adding notes");
            }
            // Keep a same-string link intact without transposing the other end of a slide.
            let mut tied = false;
            let group: Vec<_> = chain
                .into_iter()
                .map(|(bar, i)| {
                    let note = t.bars[bar].voices[n.beat.voice].beats[i]
                        .note_on_string(n.string)
                        .unwrap();
                    tied = (bar, i) == (head.bar, head.beat) || (tied && note.tie);
                    (bar, i, if tied { shift } else { 0 })
                })
                .collect();
            let place = |note: &Note, s: u8, delta: i16| {
                let mut next = tuning.placement(note, t, s as usize, true, delta)?;
                if delta % 12 != 0 {
                    next.alter = None;
                }
                Some(next)
            };
            let fits = |s: u8| {
                group.iter().all(|&(bar, i, delta)| {
                    let b = &t.bars[bar].voices[n.beat.voice].beats[i];
                    (s == n.string || b.note_on_string(s).is_none())
                        && b.note_on_string(n.string)
                            .and_then(|q| place(q, s, delta))
                            .is_some()
                })
            };
            let string = (0..t.strings.len() as u8)
                .filter(|&s| requested.is_none_or(|r| r == s) && fits(s))
                .filter_map(|s| Some((s, place(q, s, shift)?.fret)))
                .min_by_key(|&(s, f)| (f, s != n.string))
                .map(|(s, _)| s)
                .ok_or("String occupied or pitch cannot be kept")?;
            if string == n.string && shift == 0 {
                return Ok(());
            }
            let mut changes: Vec<(usize, usize, Voice)> = vec![];
            for (bar, i, delta) in group {
                if changes.last().is_none_or(|v| v.0 != bar) {
                    changes.push((bar, n.beat.voice, t.bars[bar].voices[n.beat.voice].clone()));
                }
                let beat = &mut changes.last_mut().unwrap().2.beats[i];
                let q = beat
                    .notes
                    .iter_mut()
                    .find(|q| q.string == n.string)
                    .unwrap();
                *q = place(q, string, delta).ok_or("Cannot play on this string")?;
            }
            self.check_voice_changes(&changes)?;
            self.splice_voices(Selection { string, ..n }, changes, None);
        } else {
            let (string, fret) = (0..t.strings.len() as u8)
                .filter(|&s| requested.is_none_or(|r| r == s) && beat.note_on_string(s).is_none())
                .filter_map(|s| Some((s, fret_for(t, s, p)?)))
                .min_by_key(|&(s, f)| (f, s != n.string))
                .ok_or("Pitch unavailable here. Press 0 for automatic string")?;
            self.write_fret(Selection { string, ..n }, fret, false);
        }
        Ok(())
    }
}

// A tie, slide or hammer-on must keep its two ends on the same string, even across a barline.
fn connected(t: &Track, n: Selection) -> Vec<(usize, usize)> {
    let b = n.beat;
    let voice = |bar: usize| &t.bars[bar].voices[b.voice].beats;
    let linked = |(bar, i): (usize, usize), (next, j): (usize, usize)| {
        let Some(left) = voice(bar).get(i).and_then(|b| b.note_on_string(n.string)) else {
            return false;
        };
        let Some(right) = voice(next).get(j).and_then(|b| b.note_on_string(n.string)) else {
            return false;
        };
        !left.dead && !right.dead && (right.tie || tuning::links_next(left))
    };
    let mut group = vec![(b.bar, b.beat)];
    let (mut bar, mut i) = (b.bar, b.beat);
    while i > 0 || (bar > 0 && t.bars[bar - 1].simile.is_none()) {
        let prev = if i > 0 {
            (bar, i - 1)
        } else {
            (bar - 1, voice(bar - 1).len().saturating_sub(1))
        };
        if !linked(prev, (bar, i)) {
            break;
        }
        group.push(prev);
        (bar, i) = prev;
    }
    group.reverse();
    (bar, i) = (b.bar, b.beat);
    while i + 1 < voice(bar).len() || t.bars.get(bar + 1).is_some_and(|v| v.simile.is_none()) {
        let next = if i + 1 < voice(bar).len() {
            (bar, i + 1)
        } else {
            (bar + 1, 0)
        };
        if !linked((bar, i), next) {
            break;
        }
        group.push(next);
        (bar, i) = next;
    }
    group
}
