mod formula;
pub(crate) use formula::{FLATS, pitch_mask};
mod voicing;

use crate::{App, Change, Selection};
use cecilia_audio::{Player, Sequence};
use cecilia_core::{Barre, Beat, Chord, Note, PartialCapo, Track};

pub use cecilia_engrave::layout::diagrams::Sizing;
pub use formula::{Formula, ROOTS, TYPES, identify, parse};

#[derive(Clone, Copy, Debug, Default)]
pub struct Style {
    pub placement: Placement,
    pub sizing: Sizing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Placement {
    #[default]
    Top,
    Above,
    Both,
    Names,
}

impl Placement {
    pub fn header(self) -> bool {
        matches!(self, Self::Top | Self::Both)
    }
    pub fn inline(self) -> bool {
        matches!(self, Self::Above | Self::Both)
    }
}

impl std::fmt::Display for Placement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Top => "Above score",
            Self::Above => "Beats",
            Self::Both => "Both",
            Self::Names => "Names only",
        })
    }
}

#[derive(Clone, Debug)]
pub enum Action {
    Name(String),
    Display(cecilia_core::ChordDisplay),
    Build(Formula),
    Tone(u8),
    Automatic,
    Finger(usize, u8),
    PickFinger(u8),
    Assign(Option<u8>),
    Position(u8),
    Candidate(usize),
    Use(Chord),
    Reset,
    ToggleBarre,
    Remove,
    Write(bool),
    Preview,
    New,
}

pub struct Editor {
    pub fingerings: cecilia_core::FingeringStyle,
    pub shape: Chord,
    pub library: bool,
    pub used: Vec<Chord>,
    pub choices: Vec<Chord>,
    pub offset: u8,
    pub limit: u8,
    pub tuning: Vec<u8>,
    partial: PartialCapo,
    write: Option<bool>,
    pub finger_string: Option<u8>,
    pub existing: bool,
    pub warning: String,
    pub selected: Selection,
    manual_name: bool,
    player: Option<Player>,
}

pub use cecilia_engrave::layout::diagrams::all as diagrams;

pub fn collection(track: &Track) -> Vec<Chord> {
    cecilia_engrave::layout::diagrams::unique(track)
        .cloned()
        .collect()
}

pub(crate) fn position(frets: &[Option<u8>]) -> u8 {
    let stopped = frets.iter().flatten().copied().filter(|&f| f != 0);
    if stopped.clone().any(|f| f > 5) {
        stopped.min().unwrap_or(1) - 1
    } else {
        0
    }
}

// The tuning and transpose solvers return one placement per sounding string in input order.
pub fn refit(shape: &mut Chord, notes: &[Note], strings: usize) -> Result<(), &'static str> {
    let mut frets = vec![None; strings];
    let mut fingers = std::collections::BTreeMap::new();
    let played = shape.frets.iter().enumerate().filter(|(_, f)| f.is_some());
    for ((i, _), note) in played.zip(notes) {
        frets[usize::from(note.string)] = Some(note.fret);
        if let Some(&finger) = shape.fingers.get(&(i as u8)) {
            if note.fret == 0 {
                return Err("Open strings cannot retain fingering");
            }
            fingers.insert(note.string, finger);
        }
    }
    shape.frets = frets;
    shape.fingers = fingers;
    Ok(())
}

// Formula helpers add the TAB fret to each base pitch. Only open strings need an offset.
pub fn shape_tuning<'a>(
    base: &'a [u8],
    partial: PartialCapo,
    shape: &Chord,
) -> std::borrow::Cow<'a, [u8]> {
    let mut tuning = std::borrow::Cow::Borrowed(base);
    for (i, f) in shape.frets.iter().take(base.len()).enumerate() {
        if *f == Some(0) && partial.open(i) > 0 {
            tuning.to_mut()[i] = base[i].saturating_add(partial.open(i));
        }
    }
    tuning
}

impl Editor {
    pub fn tuning_for(&self, shape: &Chord) -> std::borrow::Cow<'_, [u8]> {
        shape_tuning(&self.tuning, self.partial, shape)
    }

    pub fn open(app: &App, selected: Selection, library: bool) -> Self {
        let track = &app.doc.score.tracks[app.doc.track];
        let beat = app.doc.beat(selected);
        let mut frets = vec![None; track.strings.len()];
        for note in &beat.notes {
            if !note.dead
                && !note.tie
                && let Some(slot) = frets.get_mut(note.string as usize)
            {
                *slot = Some(note.fret);
            }
        }
        // A diagram may annotate a deliberate rest or an independent melody.
        let write = (!beat.empty || beat.chord.is_some()).then_some(false);
        let existing = beat.chord.is_some();
        let mut shape = beat.chord.clone().unwrap_or_else(|| Chord {
            first_fret: position(&frets),
            frets,
            ..Chord::default()
        });
        shape.frets.resize(track.strings.len(), None);
        let limit = track.available_frets();
        let mut editor = Self {
            fingerings: app.doc.score.fingerings,
            offset: shape.first_fret.min(limit.saturating_sub(5)),
            shape,
            library,
            used: app.doc.chords.clone(),
            choices: vec![],
            limit,
            partial: track.partial,
            tuning: track
                .strings
                .iter()
                .map(|s| s.saturating_add(track.capo))
                .collect(),
            selected,
            write,
            existing,
            manual_name: existing,
            finger_string: None,
            warning: String::new(),
            player: None,
        };
        editor.suggest();
        editor
    }

    fn suggest(&mut self) {
        if !self.manual_name {
            self.shape.name = identify(&self.tuning_for(&self.shape), &self.shape.frets, false);
        }
        self.choices = parse(&self.shape.name).map_or_else(Vec::new, |formula| {
            voicing::search(
                formula,
                formula
                    .voiced(&self.tuning_for(&self.shape), &self.shape)
                    .unwrap_or_else(|| formula.tones()),
                &self.shape.name,
                &self.tuning,
                self.partial,
                self.limit,
            )
        });
    }

    pub fn barre(&self) -> Option<cecilia_core::Barre> {
        voicing::widest(&self.shape.frets)
    }

    fn barre_finger(&self, b: &Barre) -> Option<u8> {
        self.shape
            .barre_strings(b)
            .find_map(|s| self.shape.fingers.get(&s).copied())
    }

    fn clear_barre(&mut self, b: &Barre) {
        for s in b.strings() {
            if self.shape.frets.get(usize::from(s)) == Some(&Some(b.fret)) {
                self.shape.fingers.remove(&s);
            }
        }
    }

    fn set_fret(&mut self, i: usize, f: u8) {
        let s = i as u8;
        let stop = (self.shape.frets[i] != Some(f)).then_some(f);
        self.shape.fingers.remove(&s);
        for b in std::mem::take(&mut self.shape.barres) {
            if b.strings().contains(&s) {
                let end = s == b.first_string || s == b.last_string;
                if stop < Some(b.fret) || (end && stop != Some(b.fret)) {
                    self.clear_barre(&b);
                    continue;
                }
                // A higher stop leaves the barre underneath. Returning to it restores the shared finger.
                if stop == Some(b.fret)
                    && let Some(id) = self.barre_finger(&b)
                {
                    self.shape.fingers.insert(s, id);
                }
            }
            self.shape.barres.push(b);
        }
        self.shape.frets[i] = stop;
        self.shape.first_fret = position(&self.shape.frets);
    }

    fn assign(&mut self, string: u8, finger: Option<u8>) {
        let shape = &mut self.shape;
        let Some(Some(fret @ 1..)) = shape.frets.get(usize::from(string)).copied() else {
            return;
        };
        let current = shape
            .barres
            .iter()
            .find(|b| b.fret == fret && b.strings().contains(&string))
            .map_or(string..=string, |b| b.strings());
        let mut span = Barre {
            fret,
            first_string: *current.start(),
            last_string: *current.end(),
        };
        if let Some(f) = finger {
            if f > 4 {
                return;
            }
            for (&s, &id) in &shape.fingers {
                if id == f {
                    span.first_string = span.first_string.min(s);
                    span.last_string = span.last_string.max(s);
                }
            }
            // A single finger can only reach another string by forming a playable barre.
            for s in span.first_string..=span.last_string {
                let stop = shape.frets.get(usize::from(s)).copied().flatten();
                let in_current = current.contains(&s);
                let other = shape.fingers.get(&s);
                if stop < Some(fret)
                    || (other == Some(&f) && stop != Some(fret))
                    || (!in_current && stop == Some(fret) && other.is_some_and(|&d| d != f))
                {
                    self.warning = "Finger already used".into();
                    return;
                }
            }
        }
        let members = shape.barre_strings(&span).collect::<Vec<_>>();
        for s in members {
            if let Some(f) = finger {
                shape.fingers.insert(s, f);
            } else {
                shape.fingers.remove(&s);
            }
        }
        if finger.is_some() && span.first_string != span.last_string {
            shape.barres.retain(|b| {
                b.fret != fret
                    || b.last_string < span.first_string
                    || b.first_string > span.last_string
            });
            shape.barres.push(span);
            shape.barres.sort_by_key(|b| b.first_string);
        }
    }

    pub fn has_notes(&self) -> bool {
        self.shape.frets.iter().any(Option::is_some)
    }

    pub fn writes_notes(&self) -> bool {
        // Only a new, empty beat follows diagram visibility until the user chooses explicitly.
        self.write.unwrap_or(self.shape.display.diagram)
    }

    fn build(
        &mut self,
        lang: crate::locale::Language,
        formula: Formula,
        tones: formula::Tones,
        name: String,
    ) {
        let choices = voicing::search(
            formula,
            tones,
            &name,
            &self.tuning,
            self.partial,
            self.limit,
        );
        if choices.is_empty() {
            self.warning = lang.format(
                "No voicing for {name}. Original kept.",
                &[format_args!("{name}")],
            );
            return;
        }
        self.manual_name = true;
        self.choices = choices;
        self.select_candidate(0);
    }

    fn select_candidate(&mut self, index: usize) {
        if let Some(c) = self.choices.get(index) {
            let display = self.shape.display;
            self.shape = c.clone();
            self.shape.display = display;
            self.offset = self.shape.first_fret.min(self.limit.saturating_sub(5));
        }
    }

    fn write_notes(&self, beat: &mut Beat, key: i8) {
        let tuning = self.tuning_for(&self.shape);
        let formula = parse(&self.shape.name).filter(|f| f.matches_shape(&tuning, &self.shape));
        let velocity = beat.dynamic_velocity();
        let picking = crate::ornament::picking(beat);
        beat.notes = self
            .shape
            .frets
            .iter()
            .enumerate()
            .filter_map(|(i, f)| {
                let mut note = Note::new(i as u8, (*f)?);
                let midi = tuning[i].saturating_add(note.fret);
                note.alter = formula
                    .and_then(|f| f.spelling(usize::from(midi % 12)))
                    .map(|(_, alter)| alter)
                    .filter(|&a| a != crate::pitch::auto(midi, key));
                note.velocity = velocity;
                note.effects.tremolo_picking = picking;
                Some(note)
            })
            .collect();
    }

    pub fn preview_sequence(&self, track: &Track) -> Sequence {
        let mut beat = Beat::default();
        self.write_notes(&mut beat, 0);
        crate::preview::isolated(track, vec![beat], 90, 4)
    }

    fn preview(&mut self, app: &App) -> Result<(), String> {
        let seq = self.preview_sequence(&app.doc.score.tracks[app.doc.track]);
        app.audition(&mut self.player, seq)
    }

    pub fn update(&mut self, action: Action, app: &mut App) -> bool {
        self.warning.clear();
        let picked = self.finger_string.take();
        match action {
            Action::PickFinger(i)
                if matches!(self.shape.frets.get(usize::from(i)), Some(Some(1..))) =>
            {
                self.finger_string = Some(i);
                return false;
            }
            Action::Assign(finger) => {
                if let Some(i) = picked {
                    self.assign(i, finger);
                }
                return false;
            }
            Action::Build(formula) => {
                self.build(app.language, formula, formula.tones(), formula.name());
                return false;
            }
            Action::Automatic => {
                if let Some(f) = parse(&self.shape.name) {
                    self.build(app.language, f, f.tones(), self.shape.name.clone());
                }
                return false;
            }
            Action::Tone(degree) => {
                if let Some(f) = parse(&self.shape.name)
                    && let Some(tones) = f.toggle(
                        &f.components(&self.tuning_for(&self.shape), &self.shape),
                        degree,
                    )
                {
                    self.build(app.language, f, tones, self.shape.name.clone());
                }
                return false;
            }
            Action::Display(display) => {
                self.shape.display = display;
                return false;
            }
            Action::Name(name) => {
                self.manual_name = !name.is_empty();
                self.shape.omitted = 0;
                self.shape.name = name;
            }
            Action::Finger(i, f) if f <= self.limit && i < self.tuning.len() => {
                self.set_fret(i, f);
                if self.shape.omitted != 0
                    && !parse(&self.shape.name).is_some_and(|f| {
                        f.matches_shape(&self.tuning_for(&self.shape), &self.shape)
                    })
                {
                    self.shape.omitted = 0;
                }
            }
            Action::ToggleBarre => {
                if self.shape.barres.is_empty() {
                    if let Some(b) = self.barre() {
                        let finger = self.barre_finger(&b);
                        let s = b.first_string;
                        self.shape.barres.push(b);
                        self.assign(s, finger);
                    }
                } else {
                    for b in std::mem::take(&mut self.shape.barres) {
                        self.clear_barre(&b);
                    }
                }
                return false;
            }
            Action::Position(offset) => {
                self.offset = offset.min(self.limit.saturating_sub(5));
                return false;
            }
            Action::Use(c) if c.frets.len() == self.tuning.len() => {
                self.library = false;
                self.offset = c.first_fret.min(self.limit.saturating_sub(5));
                self.shape = c;
                self.manual_name = true;
            }
            Action::Candidate(i) => {
                self.select_candidate(i);
                return false;
            }
            Action::Reset => {
                self.shape = Chord {
                    frets: vec![None; self.tuning.len()],
                    ..Default::default()
                };
                self.manual_name = false;
                self.offset = 0;
            }
            Action::Write(value) => {
                self.write = Some(value);
                return false;
            }
            Action::Preview if self.has_notes() => {
                if let Err(e) = self.preview(app) {
                    self.warning = e;
                }
                return false;
            }
            Action::New => {
                self.library = false;
                return false;
            }
            Action::Remove if self.existing => return self.commit(app, true),
            _ => return false,
        }
        self.suggest();
        false
    }

    pub fn commit(&mut self, app: &mut App, remove: bool) -> bool {
        if self.library {
            return false;
        }
        let n = self.selected;
        let mut beat = app.doc.beat(n).clone();
        if remove {
            beat.chord = None;
        } else {
            self.shape.name = self.shape.name.trim().into();
            if !self.has_notes() && self.shape.name.is_empty() {
                self.warning = "Enter a chord or choose a shape".into();
                return false;
            }
            if self.shape.frets.iter().flatten().any(|&f| f > self.limit) {
                self.warning = "Voicing outside fret range".into();
                return false;
            }
            if self.writes_notes() && self.has_notes() {
                self.write_notes(
                    &mut beat,
                    app.doc.score.master_bars[n.beat.bar]
                        .key_signature
                        .accidentals,
                );
            }
            beat.empty = false;
            beat.chord = Some(self.shape.clone());
        }
        if beat != *app.doc.beat(n) {
            app.edit(Change::Note(n, Box::new(beat)));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires an audio output device and briefly auditions an isolated chord"]
    fn audio_device_previews_without_moving_the_score() {
        let mut app = App::new();
        let _ = app.update(crate::Msg::Cell(0, 2));
        let selected = app.selected.unwrap();
        let position = app.position;
        let mut ed = Editor::open(&app, selected, false);
        ed.update(Action::Name("Am".into()), &mut app);
        ed.update(Action::Candidate(0), &mut app);
        ed.update(Action::Preview, &mut app);
        assert!(ed.warning.is_empty(), "{}", ed.warning);
        let player = ed.player.as_ref().unwrap();
        let start = std::time::Instant::now();
        while player.position() < 0.25 && start.elapsed().as_secs() < 3 {
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        player.pause();
        eprintln!(
            "chord preview {:.3}s, score still at {:.3}s",
            player.position(),
            app.position
        );
        assert!(player.position() >= 0.25);
        assert_eq!(app.position, position);
        assert_eq!(app.selected, Some(selected));
        assert!(!app.playing && app.player.is_none() && app.history.is_empty());
    }
}
