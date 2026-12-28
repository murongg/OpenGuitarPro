//! Additional palette marks. Modal edits stay in the draft until Return.
use crate::{App, Change};
use Action::*;
use cecilia_core::{BarClef, ScaleDiagram, ScalePoint, Tuplet};

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Clef,
    ClefShape(u8),
    Octave(i8),
    Barre,
    Fret(u8),
    Half(bool),
    Rasgueado,
    Pattern(u8),
    Scale,
    Title(String),
    Strings(u8),
    Frets(u8),
    First(u8),
    Vertical,
    Markers,
    Point(u8, u8),
    Style(u8),
    Label(String),
    Reset,
    Remove,
    StringNumber,
    Slash,
    Legato,
    Ornament(u8),
    Bracket,
    Quintuplet,
}
pub const FIVE: Tuplet = Tuplet {
    enters: 5,
    times: 4,
};
pub enum Draft {
    Clef(BarClef),
    Barre(u8, bool),
    Rasgueado(u8),
    Scale {
        diagram: ScaleDiagram,
        style: u8,
        label: String,
    },
}
pub struct Editor {
    pub draft: Draft,
    pub existing: bool,
}

pub fn supports_drums(action: &Action) -> bool {
    matches!(action, Bracket | Quintuplet | Slash)
}

pub fn state(a: &App, action: &Action) -> Option<bool> {
    let n = a.selected?;
    if a.playing || !a.doc.editable(n) || (a.drums() && !supports_drums(action)) {
        return None;
    }
    let b = a.doc.beat(n);
    let fx = &b.effects;
    let note = b.note_on_string(n.string);
    Some(match action {
        Clef => a.doc.score.tracks[n.beat.track].bars[n.beat.bar]
            .clef
            .is_some(),
        Scale if !b.empty => fx.scale.is_some(),
        Bracket if b.duration.tuplet.is_some() => fx.bracket,
        Quintuplet => a.current_tuplet() == Some(FIVE),
        Slash if !b.notes.is_empty() => fx.slashed,
        Legato if !b.notes.is_empty() => fx.legato,
        Barre if !b.notes.is_empty() => fx.barre.is_some(),
        Rasgueado if !b.notes.is_empty() => fx.rasgueado,
        StringNumber => note?.effects.show_string,
        Ornament(k) if (1..=4).contains(k) => {
            note.filter(|q| !q.dead && !q.tie)?.effects.ornament == *k
        }
        _ => return None,
    })
}

pub fn open(a: &mut App, action: Action) -> Option<Editor> {
    let existing = state(a, &action)?;
    let n = a.selected?;
    let t = &a.doc.score.tracks[n.beat.track];
    let b = a.doc.beat(n);
    let fx = &b.effects;
    let draft = match action {
        Clef => Draft::Clef(t.bar_clef(n.beat.bar)),
        Scale => Draft::Scale {
            diagram: fx
                .scale
                .as_deref()
                .cloned()
                .unwrap_or_else(|| ScaleDiagram {
                    title: String::new(),
                    strings: t.strings.len().clamp(1, 12) as u8,
                    frets: 5,
                    first: 1,
                    vertical: false,
                    markers: false,
                    points: vec![],
                }),
            style: 0,
            label: String::new(),
        },
        Barre => {
            let (f, h) = fx.barre.unwrap_or((1, false));
            Draft::Barre(f, h)
        }
        Rasgueado => {
            Draft::Rasgueado(
                fx.rasgueado_pattern
                    .unwrap_or(if existing { 0 } else { 10 }),
            )
        }
        Quintuplet => {
            a.set_tuplet((!existing).then_some(FIVE));
            return None;
        }
        _ => {
            let range = a.range_anchor.is_some();
            a.edit_beats(|b| {
                if b.empty {
                    return;
                }
                match action {
                    Bracket if b.duration.tuplet.is_some() => b.effects.bracket = !existing,
                    Slash if !b.notes.is_empty() => b.effects.slashed = !existing,
                    Legato if !b.notes.is_empty() => b.effects.legato = !existing,
                    StringNumber | Ornament(_) => {
                        for note in &mut b.notes {
                            if !range && note.string != n.string {
                                continue;
                            }
                            match action {
                                StringNumber => note.effects.show_string = !existing,
                                Ornament(k) if !note.dead && !note.tie => {
                                    note.effects.ornament = if existing { 0 } else { k };
                                }
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
            });
            return None;
        }
    };
    Some(Editor { draft, existing })
}

impl Editor {
    pub fn update(&mut self, action: Action) {
        match (&mut self.draft, action) {
            (Draft::Clef(c), ClefShape(v)) => c.shape = v.min(3),
            (Draft::Clef(c), Octave(v)) => c.octave = v.clamp(-2, 2),
            (Draft::Barre(f, _), Fret(v)) => *f = v.clamp(1, 36),
            (Draft::Barre(_, h), Half(v)) => *h = v,

            (Draft::Rasgueado(p), Pattern(i)) => *p = i.min(17),
            (
                Draft::Scale {
                    diagram: d,
                    style,
                    label,
                },
                a,
            ) => {
                match a {
                    Title(v) => d.title = v.chars().take(64).collect(),
                    Label(v) => *label = v.chars().take(4).collect(),
                    Style(v) => *style = v.min(2),
                    Strings(v) => d.strings = v.clamp(1, 12),
                    Frets(v) => d.frets = v.clamp(1, 24),
                    First(v) => d.first = v.clamp(1, 36),
                    Vertical => d.vertical = !d.vertical,
                    Markers => d.markers = !d.markers,
                    Reset => d.points.clear(),
                    Point(string, fret) if string < d.strings && fret <= d.frets => {
                        let point = ScalePoint {
                            string,
                            fret,
                            style: *style,
                            label: label.clone(),
                        };
                        if let Some(i) = d
                            .points
                            .iter()
                            .position(|p| p.string == string && p.fret == fret)
                        {
                            if d.points[i] == point {
                                d.points.remove(i);
                            } else {
                                d.points[i] = point
                            }
                        } else {
                            d.points.push(point)
                        }
                    }
                    _ => {}
                }
                d.points
                    .retain(|p| p.string < d.strings && p.fret <= d.frets);
            }
            _ => {}
        }
    }

    pub fn commit(&self, a: &mut App, remove: bool) {
        let Some(n) = a.selected else { return };
        let id = n.beat;
        if let Draft::Clef(c) = self.draft {
            let clef = (!remove).then_some(c);
            if a.doc.score.tracks[id.track].bars[id.bar].clef != clef {
                a.edit(Change::Clef(id.track, id.bar, clef));
            }
            return;
        }
        if let Draft::Scale { diagram, .. } = &self.draft {
            let mut b = a.doc.beat(n).clone();
            b.effects.scale = (!remove).then(|| Box::new(diagram.clone()));
            if b != *a.doc.beat(n) {
                a.edit(Change::Note(n, Box::new(b)));
            }
            return;
        }
        a.edit_beats(|b| {
            if b.notes.is_empty() {
                return;
            }
            let fx = &mut b.effects;
            match self.draft {
                Draft::Barre(f, h) => fx.barre = (!remove).then_some((f, h)),
                Draft::Rasgueado(p) => {
                    fx.rasgueado = !remove;
                    fx.rasgueado_pattern = (!remove).then_some(p);
                }
                _ => {}
            }
        });
    }
}

// Compare only explicit marks. Importers can add blank voices or reorder chord notes.
pub fn preserved(score: &cecilia_core::Score, saved: &cecilia_core::Score) -> bool {
    for (ti, t) in score.tracks.iter().enumerate() {
        for (bi, bar) in t.bars.iter().enumerate() {
            let dst = saved.tracks.get(ti).and_then(|t| t.bars.get(bi));
            if bar.clef.is_some() && bar.clef != dst.and_then(|b| b.clef) {
                return false;
            }
            for (vi, v) in bar.voices.iter().enumerate() {
                let mut other = dst
                    .and_then(|b| b.voices.get(vi))
                    .into_iter()
                    .flat_map(|v| &v.beats)
                    .filter(|b| !b.empty);
                for b in v.beats.iter().filter(|b| !b.empty) {
                    let q = other.next();
                    let fx = &b.effects;
                    if fx.rasgueado_pattern.is_some()
                        || fx.barre.is_some()
                        || fx.legato
                        || fx.slashed
                        || fx.scale.is_some()
                        || fx.bracket
                    {
                        let Some(g) = q.map(|q| &q.effects) else {
                            return false;
                        };
                        if fx.rasgueado_pattern != g.rasgueado_pattern
                            || fx.barre != g.barre
                            || fx.legato != g.legato
                            || fx.slashed != g.slashed
                            || fx.scale != g.scale
                            || fx.bracket != g.bracket
                        {
                            return false;
                        }
                    }
                    for n in &b.notes {
                        let f = &n.effects;
                        if f.show_string || f.ornament != 0 {
                            let Some(g) = q
                                .and_then(|q| q.note_on_string(n.string))
                                .map(|n| &n.effects)
                            else {
                                return false;
                            };
                            if f.show_string != g.show_string || f.ornament != g.ornament {
                                return false;
                            }
                        }
                    }
                }
            }
        }
    }
    true
}
