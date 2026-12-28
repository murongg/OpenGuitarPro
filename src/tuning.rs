//! Keep string order in TAB order, including re-entrant tunings such as ukulele.
use crate::{App, Change, Selection, harmonics, pitch};
use cecilia_audio::{Player, Sequence};
use cecilia_core::{Beat, Chord, Note, SlideKind, Track};

mod library;
pub use library::{Library, Operation};

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Recall(usize),
    Manage(Operation),
    Name(String),
    Confirm,
    Shift(bool),
    Flats(bool),
    Preset(&'static str),
    Count(usize),
    Pitch(usize, u8),
    Capo(u8),
    Partial(u8),
    Clamp(usize),
    Preview(Option<usize>),
    Keep,
    Adjust,
    Reset,
}

pub struct Editor {
    pub library: Library,
    pub flats: bool,
    pub strings: Vec<u8>,
    pub capo: u8,
    pub partial: cecilia_core::PartialCapo,
    pub neck: u8,
    pub warning: String,
    player: Option<Player>,
}

pub(crate) fn links_next(n: &Note) -> bool {
    n.effects.hammer_pull
        || n.effects
            .slides
            .iter()
            .any(|s| matches!(s, SlideKind::Legato | SlideKind::Shift))
}

impl Editor {
    pub fn new(t: &Track) -> Self {
        Self {
            library: Library::default(),
            flats: true,
            strings: t.strings.clone(),
            capo: t.capo,
            partial: t.partial,
            neck: if t.fret_count == 0 { 24 } else { t.fret_count },
            warning: String::new(),
            player: None,
        }
    }

    pub fn can_shift(&self, up: bool) -> bool {
        self.strings.iter().all(|&p| {
            if up {
                p < 127u8.saturating_sub(self.neck)
            } else {
                p > 0
            }
        })
    }

    pub fn update(&mut self, action: Action, app: &mut App) -> bool {
        use Action::*;
        let index = app.doc.track;
        let track = &app.doc.score.tracks[index];
        self.warning.clear();
        if self.library.prompt.is_some() {
            match action {
                Name(v) if self.library.prompt != Some(Operation::Delete) => self.library.name = v,
                Confirm => {
                    if let Err(e) = self.library.confirm(&self.strings) {
                        self.warning = e.into();
                    }
                }
                _ => {}
            }
            return false;
        }
        match action {
            Manage(op) => self.library.begin(op),
            Recall(i) if i < self.library.saved.len() => {
                let strings = &self.library.saved[i].strings;
                if strings.iter().any(|&n| n > 127u8.saturating_sub(self.neck)) {
                    self.warning = "Check strings, capo and tuning".into();
                    return false;
                }
                self.strings.clone_from(strings);
                self.library.selected = Some(i);
            }
            Flats(flats) => self.flats = flats,
            Shift(up) if self.can_shift(up) => {
                for p in &mut self.strings {
                    *p = if up { *p + 1 } else { *p - 1 };
                }
            }
            Preset(name) => {
                if let Some(strings) = cecilia_convert::tuning_preset(name) {
                    self.library.selected = None;
                    self.strings = strings;
                }
            }
            Count(n @ 3..=10) => {
                self.strings.truncate(n);
                while self.strings.len() < n {
                    let lowest = self.strings.last().copied().unwrap_or(45);
                    self.strings.push(lowest.saturating_sub(5));
                }
            }
            Pitch(i, p) if i < self.strings.len() && p <= 127u8.saturating_sub(self.neck) => {
                self.strings[i] = p
            }
            Capo(c) if c <= self.neck => {
                self.capo = c;
                self.partial.fret = self.partial.fret.min(self.neck - c);
            }
            Partial(f) if f <= self.neck => self.partial.fret = f.saturating_sub(self.capo),
            Clamp(i) if i < self.strings.len() && i < 16 => self.partial.strings ^= 1 << i,
            Preview(i) if i.is_none_or(|i| i < self.strings.len()) => {
                let seq = self.preview(track, i);
                if let Err(err) = app.audition(&mut self.player, seq) {
                    self.warning = err;
                }
            }
            Reset => {
                self.library.selected = None;
                self.strings.clone_from(&track.strings);
                self.capo = track.capo;
                self.partial = track.partial;
                self.flats = true;
                self.player = None;
            }
            Keep | Adjust => {
                if track.strings == self.strings
                    && track.capo == self.capo
                    && track.partial == self.partial
                {
                    return true;
                }
                match self.retune(track, matches!(action, Adjust), app.language) {
                    Ok(next) => {
                        app.edit(Change::Parts(vec![(index, next)], vec![]));
                        return true;
                    }
                    Err(err) => self.warning = err,
                }
            }
            _ => {}
        }
        // Dropping a string must not silently re-clamp it when a longer preset is chosen later.
        if self.strings.len() < 16 {
            self.partial.strings &= (1 << self.strings.len()) - 1;
        }
        false
    }

    pub fn preview(&self, track: &Track, only: Option<usize>) -> Sequence {
        let beats: Vec<_> = (0..self.strings.len())
            .rev()
            .filter(|&i| only.is_none_or(|s| s == i))
            .map(|i| Beat {
                notes: vec![Note::new(i as u8, 0)],
                ..Default::default()
            })
            .collect();
        let count = beats.len().max(1) as u8;
        let part = Track {
            strings: self.strings.clone(),
            capo: self.capo,
            partial: self.partial,
            midi: track.midi,
            ..Default::default()
        };
        crate::preview::isolated(&part, beats, 120, count)
    }

    fn retune(
        &self,
        source: &Track,
        adjust: bool,
        lang: crate::locale::Language,
    ) -> Result<Track, String> {
        if !(3..=10).contains(&self.strings.len())
            || self.capo > self.neck
            || self.partial.fret > self.neck.saturating_sub(self.capo)
            || self
                .strings
                .iter()
                .any(|&p| u16::from(p) + u16::from(self.neck) > 127)
        {
            return Err("Check strings, capo and tuning".into());
        }
        let mut part = source.clone();
        part.strings.clone_from(&self.strings);
        part.capo = self.capo;
        part.partial = self.partial;
        let mut links = Vec::<Vec<(u8, u8, bool)>>::new();
        for (bar, b) in part.bars.iter_mut().enumerate() {
            links.resize_with(b.voices.len(), Vec::new);
            let mut order = Vec::new();
            for (v, voice) in b.voices.iter().enumerate() {
                let mut tick = 0;
                for (i, beat) in voice.beats.iter().enumerate() {
                    order.push((tick, v, i));
                    tick += beat.ticks();
                }
            }
            order.sort_unstable();
            // A sustained note still occupies its string when another voice enters.
            let mut until = [0; 10];
            for (tick, v, i) in order {
                let beat = &mut b.voices[v].beats[i];
                let problem = |reason: &str| lang.beat_error(bar, v, i, reason);
                let original = &source.bars[bar].voices[v].beats[i];
                let previous = &mut links[v];
                let mut reserved = 0;
                if adjust {
                    for (s, &end) in until.iter().enumerate() {
                        if end > tick {
                            reserved |= 1 << s;
                        }
                    }
                }
                let following = source.bars[bar].voices[v].beats[i + 1..].iter().chain(
                    source.bars[bar + 1..]
                        .iter()
                        .filter_map(|b| b.voices.get(v))
                        .flat_map(|v| &v.beats),
                );
                self.place(
                    &mut beat.notes,
                    source,
                    adjust,
                    previous,
                    reserved,
                    following,
                )
                .map_err(problem)?;
                if let Some(chord) = &mut beat.chord {
                    self.diagram(chord, source, adjust).map_err(problem)?;
                }
                previous.clear();
                for (old, new) in original.notes.iter().zip(&beat.notes) {
                    until[new.string as usize] = tick + beat.ticks();
                    previous.push((old.string, new.string, links_next(old)));
                }
            }
        }
        Ok(part)
    }

    pub(crate) fn placement(
        &self,
        old: &Note,
        source: &Track,
        string: usize,
        adjust: bool,
        shift: i16,
    ) -> Option<Note> {
        let before =
            i16::from(*source.strings.get(old.string as usize)?) + i16::from(source.capo) + shift;
        let after = i16::from(self.strings[string]) + i16::from(self.capo);
        let limit = self.neck.checked_sub(self.capo)?;
        let src = |fret| source.partial.sounding(old.string as usize, fret);
        let dst = |fret| self.partial.sounding(string, fret);
        let mut note = old.clone();
        note.string = string as u8;
        if adjust && !note.dead {
            let delta = before - after;
            let shift = |f| {
                u8::try_from(i16::from(src(f)) + delta)
                    .ok()
                    .filter(|&f| f <= limit)
                    .and_then(|f| self.partial.tab(string, f))
            };
            let fret =
                if old.effects.harmonic == Some(cecilia_core::Harmonic::Natural) && delta != 0 {
                    // Natural harmonics can only move to another node with the requested pitch.
                    [3, 4, 5, 7, 9, 12, 16, 19, 24].into_iter().find(|&f| {
                        f <= limit
                            && i16::from(harmonics::node_interval(f))
                                == i16::from(harmonics::sounding_fret(old)) + delta
                    })?
                } else {
                    shift(old.fret)?
                };
            // Trills use independent TAB positions, so a clamped open note has no linear fret delta.
            let trill = note.effects.trill.take();
            pitch::refret(&mut note, fret, limit, self.partial).ok()?;
            if let Some(mut tr) = trill {
                tr.fret = shift(tr.fret)?;
                note.effects.trill = Some(tr);
            }
            note.alter = old.alter;
            if let Some(g) = &mut note.effects.grace
                && !g.dead
            {
                g.fret = shift(g.fret)?;
            }
            // A natural harmonic's touch point does not move chromatically with its fret.
            if before + i16::from(src(harmonics::sounding_fret(old)))
                != after + i16::from(dst(harmonics::sounding_fret(&note)))
            {
                return None;
            }
        } else if before != after || src(old.fret) != dst(note.fret) {
            note.alter = None;
        }
        // A tapped harmonic's touch point may extend beyond the last fretted position.
        if note.fret > limit
            || note.effects.trill.is_some_and(|tr| tr.fret > limit)
            || note.effects.grace.is_some_and(|g| g.fret > limit)
            || after + i16::from(dst(harmonics::sounding_fret(&note))) > 127
        {
            return None;
        }
        Some(note)
    }

    fn place<'a>(
        &self,
        notes: &mut [Note],
        source: &Track,
        adjust: bool,
        previous: &[(u8, u8, bool)],
        reserved: u16,
        following: impl Iterator<Item = &'a Beat> + Clone,
    ) -> Result<(), &'static str> {
        if notes.is_empty() {
            return Ok(());
        }
        if notes.len() > self.strings.len() {
            return Err("More notes than strings");
        }
        let mut choices = Vec::with_capacity(notes.len());
        for n in notes.iter() {
            let fixed = if !adjust || n.dead {
                Some(n.string)
            } else {
                previous
                    .iter()
                    .find(|&&(s, _, link)| s == n.string && (n.tie || link))
                    .map(|&(_, new, _)| new)
            };
            let mut row: Vec<_> = (0..self.strings.len())
                .filter(|&i| fixed.is_none_or(|s| i == s as usize))
                .filter_map(|i| self.placement(n, source, i, adjust, 0))
                .collect();
            // Choose a string for the entire slur before committing its first note.
            if fixed.is_none() {
                let mut last = n;
                for beat in following.clone() {
                    let Some(next) = beat.note_on_string(n.string) else {
                        break;
                    };
                    if !next.tie && !links_next(last) {
                        break;
                    }
                    row.retain(|p| {
                        self.placement(next, source, p.string as usize, true, 0)
                            .is_some()
                    });
                    last = next;
                }
            }
            row.sort_by_key(|p| (p.string != n.string, p.fret.abs_diff(n.fret)));
            choices.push(row);
        }
        let fitted = self.fit(choices, reserved).map_err(|_| {
            if adjust {
                "Adjust tuning or capo to keep pitch and technique"
            } else {
                "String or fret out of range. Adapt fingering"
            }
        })?;
        for (dst, note) in notes.iter_mut().zip(fitted) {
            *dst = note;
        }
        Ok(())
    }

    pub(crate) fn fit(
        &self,
        mut choices: Vec<Vec<Note>>,
        reserved: u16,
    ) -> Result<Vec<Note>, &'static str> {
        let mut used = vec![None; self.strings.len()];
        for i in 0..choices.len() {
            let mut seen = reserved;
            if !assign(i, &choices, &mut used, &mut seen) {
                return Err("Cannot keep all notes and techniques");
            }
        }
        for (s, owner) in used.into_iter().enumerate() {
            if let Some(i) = owner {
                choices[i].retain(|n| n.string as usize == s);
            }
        }
        // Matching assigns exactly one distinct string to every input note.
        Ok(choices.into_iter().flatten().collect())
    }

    fn diagram(&self, shape: &mut Chord, source: &Track, adjust: bool) -> Result<(), &'static str> {
        let mut notes: Vec<_> = shape
            .frets
            .iter()
            .enumerate()
            .filter_map(|(i, f)| Some(Note::new(i as u8, (*f)?)))
            .collect();
        self.place(&mut notes, source, adjust, &[], 0, std::iter::empty())?;
        for barre in &mut shape.barres {
            let mut fret = None;
            for s in barre.first_string.min(barre.last_string)
                ..=barre.first_string.max(barre.last_string)
            {
                let n = Note::new(s, barre.fret);
                let pos = self
                    .strings
                    .get(s as usize)
                    .and_then(|_| self.placement(&n, source, s as usize, adjust, 0));
                let Some(p) = pos.filter(|p| p.fret > 0 && fret.is_none_or(|f| f == p.fret)) else {
                    return Err("Cannot preserve barre");
                };
                fret = Some(p.fret);
            }
            if let Some(f) = fret {
                barre.fret = f;
            }
        }
        crate::chord::refit(shape, &notes, self.strings.len())?;
        if adjust {
            shape.first_fret = crate::chord::position(&shape.frets);
        }
        Ok(())
    }
}

// A chord must use distinct strings. Reassign an earlier note if it blocks a later one.
fn assign(i: usize, choices: &[Vec<Note>], used: &mut [Option<usize>], seen: &mut u16) -> bool {
    for n in &choices[i] {
        let s = n.string as usize;
        if *seen & (1 << s) != 0 {
            continue;
        }
        *seen |= 1 << s;
        if used[s].is_none_or(|other| assign(other, choices, used, seen)) {
            used[s] = Some(i);
            return true;
        }
    }
    false
}

pub fn follow_note(n: &mut Selection, old: &Track, new: &Track) {
    // Retuning never reorders notes inside a beat, even when it changes their strings.
    let b = n.beat;
    if let Some(beat) = old.bars[b.bar].voices[b.voice].beats.get(b.beat)
        && let Some(i) = beat.notes.iter().position(|v| v.string == n.string)
    {
        n.string = new.bars[b.bar].voices[b.voice].beats[b.beat].notes[i].string;
    } else {
        n.string = n.string.min(new.strings.len().saturating_sub(1) as u8);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "opens the audio output device"]
    fn audio_device_tuning_auditions_without_moving_score() {
        let mut a = App::new();
        let _ = a.update(crate::Msg::Cell(0, 2));
        let selection = a.selected;
        let position = a.position;
        let mut ed = Editor::new(&a.doc.score.tracks[0]);
        ed.update(Action::Preset("drop-d"), &mut a);
        ed.update(Action::Capo(2), &mut a);
        ed.update(Action::Preview(Some(5)), &mut a);
        assert!(ed.warning.is_empty(), "{}", ed.warning);
        let p = ed.player.as_ref().unwrap();
        let now = std::time::Instant::now();
        while p.position() < 0.20 && now.elapsed().as_secs() < 3 {
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
        p.pause();
        assert!(p.position() >= 0.20);
        assert_eq!(a.selected, selection);
        assert_eq!(a.position, position);
        assert!(!a.dirty() && a.player.is_none());
    }
}
