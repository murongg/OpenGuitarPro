//! Per-string let-ring and palm-mute assistants.
use crate::{App, assistant::Scope};
use cecilia_core::{Note, TrackKind};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Ring,
    Palm,
}

impl Kind {
    pub fn marked(self, note: &Note) -> bool {
        match self {
            Self::Ring => note.effects.let_ring,
            Self::Palm => note.effects.palm_mute,
        }
    }
    pub fn set(self, note: &mut Note, enabled: bool) {
        match self {
            Self::Ring => note.effects.let_ring = enabled,
            Self::Palm => note.effects.palm_mute = enabled,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Action {
    All(bool),
    Cycle(usize),
}

pub struct Editor {
    pub kind: Kind,
    pub strings: Vec<(u8, Option<bool>)>,
    pub scope: Scope,
    pub all: bool,
}

impl Editor {
    pub fn open(app: &App, kind: Kind) -> Option<Self> {
        let t = &app.doc.score.tracks[app.doc.track];
        if app.playing || t.kind != TrackKind::Fretted || !app.doc.editable(app.selected?) {
            return None;
        }
        let has_selection = app.range_anchor.is_some();
        Some(Self {
            kind,
            strings: t.strings.iter().map(|&midi| (midi, None)).collect(),
            scope: Scope::new(t.bars.len(), has_selection),
            all: false,
        })
    }

    pub fn update(&mut self, action: Action) {
        self.scope.warning = None;
        match action {
            Action::All(v) => self.all = v,
            Action::Cycle(i) => {
                if let Some((_, state)) = self.strings.get_mut(i) {
                    *state = match *state {
                        None => Some(true),
                        Some(true) => Some(false),
                        Some(false) => None,
                    };
                }
            }
        }
    }

    pub fn commit(&self, app: &mut App) -> Result<(), &'static str> {
        let focus = app.selected.ok_or("Select a beat first")?;
        let track = &app.doc.score.tracks[app.doc.track];
        let (bars, span) = self.scope.resolve(app)?;
        if self.strings.iter().all(|(_, v)| v.is_none()) {
            return Ok(());
        }
        if crate::simile::splits_pair(track, bars.clone()) {
            return Err("Select repeats and source bars or expand repeats");
        }
        let mut changes = vec![];
        for i in bars {
            let bar = &track.bars[i];
            if bar.simile.is_some() {
                continue; // Repeated bars are refreshed from their source during the edit.
            }
            for (vi, voice) in bar.voices.iter().enumerate() {
                if !self.all && vi != focus.beat.voice {
                    continue;
                }
                let mut tick = 0u32;
                let mut changed = None;
                for (j, b) in voice.beats.iter().enumerate() {
                    let at = tick;
                    tick = tick.saturating_add(b.ticks());
                    if span
                        .as_ref()
                        .is_some_and(|s| !s.contains(app.doc.track, vi, i, j, at))
                    {
                        continue;
                    }
                    for (index, n) in b.notes.iter().enumerate() {
                        if let Some(&(_, Some(on))) = self.strings.get(n.string as usize)
                            && self.kind.marked(n) != on
                            && !(on && n.dead)
                        {
                            let copy = changed.get_or_insert_with(|| voice.clone());
                            self.kind.set(&mut copy.beats[j].notes[index], on);
                        }
                    }
                }
                if let Some(v) = changed {
                    changes.push((i, vi, v));
                }
            }
        }
        app.apply_beats(focus, changes);
        Ok(())
    }
}
