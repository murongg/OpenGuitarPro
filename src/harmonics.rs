use crate::{App, Change, Selection};
use cecilia_core::{
    Harmonic::{self, *},
    Note,
};

/// Relative touch fret and sounding semitones. Higher partials lie between frets.
pub const NODES: [(f32, u8); 7] = [
    (12., 12),
    (7., 19),
    (5., 24),
    (4., 28),
    (3.2, 31),
    (2.7, 34),
    (2.4, 36),
];

pub(crate) fn node_interval(fret: u8) -> u8 {
    match fret {
        3 => 31,
        4 | 9 | 16 => 28,
        5 => 24,
        7 => 19,
        _ => fret,
    }
}

pub fn sounding_fret(note: &Note) -> u8 {
    match note.effects.harmonic {
        // shortcut: Pinch and Semi store no interval in Cecilia. Use GP8's octave default.
        Some(Pinch | Semi) => note.fret.saturating_add(12),
        Some(Natural) => node_interval(note.fret),
        Some(Artificial { semitones }) => note.fret.saturating_add(semitones),
        Some(Tapped { fret }) => note
            .fret
            .saturating_add(node_interval(fret.saturating_sub(note.fret))),
        _ => note.fret,
    }
}

pub struct Editor {
    selection: Selection,
    pub pitch: u8,
    pub fret: u8,
    pub value: Harmonic,
    pub existing: bool,
}

impl Editor {
    pub fn open(app: &App) -> Option<Self> {
        let selection = app.selected?;
        let note = app.doc.beat(selection).note_on_string(selection.string)?;
        if note.tie {
            return None;
        }
        let existing = note.effects.harmonic.filter(|h| *h != Natural);
        Some(Self {
            selection,
            pitch: app.doc.score.tracks[selection.beat.track].pitch_of(note),
            fret: note.fret,
            value: existing.unwrap_or(Artificial { semitones: 12 }),
            existing: existing.is_some(),
        })
    }

    pub fn touch_fret(&self) -> Option<f32> {
        match self.value {
            Artificial { semitones } => NODES
                .iter()
                .find(|(_, s)| *s == semitones)
                .map(|(f, _)| f32::from(self.fret) + f),
            Tapped { fret } => Some(fret.into()),
            Pinch | Semi => Some(f32::from(self.fret) + 12.),
            _ => None,
        }
    }

    pub fn commit(&self, app: &mut App, remove: bool) {
        let n = self.selection;
        let mut beat = app.doc.beat(n).clone();
        let Some(note) = beat.notes.iter_mut().find(|note| note.string == n.string) else {
            return;
        };
        if remove && !self.existing {
            return;
        }
        note.effects.harmonic = (!remove).then_some(self.value);
        if !remove {
            note.dead = false;
        }
        if beat != *app.doc.beat(n) {
            app.edit(Change::Note(n, Box::new(beat)));
        }
    }
}
