//! Resolve a written accidental against its letter, independently of fret movement.
use crate::{App, Change, Document, Selection, voices::beat_range};
use cecilia_core::{Harmonic, KeySignature, Note, Track, staff};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug)]
pub enum Action {
    Set(i8),
    Cycle,
    Semitone(bool),
    Fret(u8),
}

pub fn auto(midi: u8, key: i8) -> i8 {
    // The normal sharp/flat tables miss diatonic E♯, B♯, C♭ and F♭.
    match (key, midi % 12) {
        (6.., 5) | (7.., 0) => 1,
        (..=-6, 11) | (..=-7, 4) => -1,
        _ => staff::spell(i32::from(midi), key).1 as i8,
    }
}

pub fn spelling(midi: u8, key: i8, alter: Option<i8>) -> (usize, i8, i32) {
    let (step, alt, octave) = staff::spell_with(
        i32::from(midi),
        key,
        alter.or_else(|| Some(auto(midi, key))),
    );
    (step as usize, alt as i8, octave)
}

pub fn name(doc: &Document, n: Selection) -> String {
    let Some(note) = doc.beat(n).note_on_string(n.string) else {
        return String::new();
    };
    if note.dead {
        return "X".into();
    }
    let mut sounding = note.clone();
    sounding.fret = crate::harmonics::sounding_fret(note);
    let midi = doc.score.tracks[n.beat.track].pitch_of(&sounding);
    let key = doc.score.master_bars[n.beat.bar].key_signature.accidentals;
    label(midi, key, note.alter)
}

pub fn label(midi: u8, key: i8, alter: Option<i8>) -> String {
    let (step, alt, octave) = spelling(midi, key, alter);
    format!("{}{octave}", class_name(step, alt))
}

pub fn class_name(step: usize, alt: i8) -> String {
    let letter = ["C", "D", "E", "F", "G", "A", "B"][step];
    let sign = ["𝄫", "♭", "", "♯", "𝄪"][(alt + 2) as usize];
    format!("{letter}{sign}")
}

pub fn refret(
    note: &mut Note,
    fret: u8,
    max: u8,
    partial: cecilia_core::PartialCapo,
) -> Result<(), &'static str> {
    if let Some(tr) = &mut note.effects.trill {
        let string = note.string as usize;
        let position = |f| i16::from(partial.sounding(string, f));
        let aux = position(tr.fret) + position(fret) - position(note.fret);
        tr.fret = u8::try_from(aux)
            .ok()
            .filter(|&f| f <= max)
            .and_then(|f| partial.tab(string, f))
            .ok_or("Trill fret out of range")?;
    }
    // Tap stores an absolute touch fret. The interval follows a change in pitch.
    if let Some(Harmonic::Tapped { fret: touch }) = &mut note.effects.harmonic {
        *touch = touch
            .checked_sub(note.fret)
            .and_then(|distance| fret.checked_add(distance))
            .ok_or("Tapped fret out of range")?;
    }
    note.fret = fret;
    note.alter = None;
    Ok(())
}

fn change(track: &Track, key: i8, n: &mut Note, action: Action) -> Result<(), &'static str> {
    let midi = track.pitch_of(n);
    let current = spelling(midi, key, n.alter).1;
    let (delta, alter) = match action {
        Action::Fret(value) => (
            i8::try_from(
                i16::from(track.partial.sounding(n.string as usize, value))
                    - i16::from(track.partial.sounding(n.string as usize, n.fret)),
            )
            .map_err(|_| "Fret out of range")?,
            None,
        ),
        Action::Set(a @ -2..=2) => (a - current, Some(a)),
        Action::Set(_) => return Err("Invalid accidental"),
        Action::Semitone(up) => (if up { 1 } else { -1 }, None),
        Action::Cycle => {
            // Advance one letter, wrapping to the earliest available spelling.
            let alt = (-2..current)
                .rev()
                .chain((current + 1..=2).rev())
                .find(|&a| spelling(midi, key, Some(a)).1 == a);
            let Some(alt) = alt else { return Ok(()) };
            (0, Some(alt))
        }
    };
    if delta == 0 && alter == Some(current) {
        return Ok(());
    }
    let max = track.available_frets();
    let fret = match action {
        Action::Fret(value) => Some(value),
        _ if delta == 0 => Some(n.fret),
        _ => track
            .partial
            .sounding(n.string as usize, n.fret)
            .checked_add_signed(delta)
            .and_then(|f| track.partial.tab(n.string as usize, f)),
    }
    .filter(|f| *f <= max)
    .ok_or("Note outside fret range. Score unchanged")?;
    if midi.checked_add_signed(delta).is_none_or(|p| p > 127) {
        return Err("Pitch outside MIDI range");
    }
    refret(n, fret, max, track.partial)?;
    n.alter = alter;
    Ok(())
}

impl App {
    pub fn octave_state(&self, kind: cecilia_core::Ottava) -> Option<bool> {
        let n = self
            .selected
            .filter(|n| !self.playing && self.doc.editable(*n))?;
        if self.range_anchor.is_none() {
            let b = self.doc.beat(n);
            return (!b.empty).then_some(b.effects.ottava == kind);
        }
        self.selected_beats()
            .filter(|b| !b.empty)
            .map(|b| b.effects.ottava == kind)
            .reduce(|a, b| a && b)
    }

    pub fn set_key(&mut self, value: KeySignature) {
        if !(-7..=7).contains(&value.accidentals) {
            return;
        }
        let range = self.bar_scope(|b| b.key_signature);
        if self.doc.score.master_bars[range.clone()]
            .iter()
            .any(|b| b.key_signature != value)
        {
            self.edit(Change::Key(range.start, vec![value; range.len()]));
        }
    }

    pub fn concert(&mut self, on: bool) {
        if on != self.doc.concert {
            self.doc.concert = on;
            self.doc.switch(self.doc.track);
            self.cache.get_mut().clear();
            self.follow();
        }
    }

    pub fn pitch_edit(&mut self, action: Action) -> Result<(), &'static str> {
        let (first, last) = self.selected_span().ok_or("Choose a note first")?;
        let range = self.range_anchor.is_some();
        // Only a single cursor can reach back past the left boundary of an edit.
        let first = if range {
            first
        } else {
            self.doc.tie_head(first)?
        };
        let b = first.beat;
        let track = &self.doc.score.tracks[b.track];
        let mut changes = Vec::new();
        let mut ties = BTreeMap::new();
        let mut found = false;
        for (i, bar) in track.bars.iter().enumerate().skip(b.bar) {
            if i > last.beat.bar && ties.is_empty() {
                break;
            }
            if bar.simile.is_some() {
                if i > last.beat.bar {
                    break;
                }
                return Err("Expand repeats or edit in parts");
            }
            let key = self.doc.score.master_bars[i].key_signature.accidentals;
            let old = &bar.voices[b.voice];
            let mut voice = old.clone();
            let span = beat_range(first, last, i, voice.beats.len());
            for (j, beat) in voice.beats.iter_mut().enumerate() {
                if i > last.beat.bar && ties.is_empty() {
                    break;
                }
                let selected = i <= last.beat.bar && span.contains(&j);
                let prev = std::mem::take(&mut ties);
                for n in &mut beat.notes {
                    if n.dead {
                        continue;
                    }
                    let source = n.fret;
                    if n.tie {
                        if let Some(&(old_fret, fret, alt)) = prev.get(&n.string)
                            && old_fret == source
                        {
                            refret(n, fret, track.available_frets(), track.partial)?;
                            n.alter = alt;
                        } else {
                            continue;
                        }
                    } else if selected && (range || n.string == first.string) {
                        change(track, key, n, action)?;
                        found = true;
                    } else {
                        continue;
                    }
                    // Carry an edited attack beyond the range without transposing it twice.
                    ties.insert(n.string, (source, n.fret, n.alter));
                }
            }
            if voice != *old {
                changes.push((i, b.voice, voice));
            }
        }
        if !found {
            return Err("Select a pitched starting note");
        }
        self.apply_beats(self.selected.unwrap(), changes);
        Ok(())
    }
}
