//! Enumerate playable shapes on the current instrument, including re-entrant tunings.
use super::{Barre, Chord, Formula, formula::Tones, position};

pub(super) fn widest(frets: &[Option<u8>]) -> Option<Barre> {
    let mut widest = None;
    let mut span = 0;
    for (i, &f) in frets.iter().enumerate() {
        let Some(fret @ 1..) = f else {
            continue;
        };
        for (j, &other) in frets.iter().enumerate().skip(i + 1) {
            // A muted, open or lower string breaks the run. Higher stops can sit over the barre.
            if other < f {
                break;
            }
            if other == f && j - i > span {
                widest = Some(Barre {
                    fret,
                    first_string: i as u8,
                    last_string: j as u8,
                });
                span = j - i;
            }
        }
    }
    widest
}

// Prefer separate fingers. Use a barre when a fifth finger would otherwise be needed.
fn fingering(frets: &[Option<u8>]) -> Option<Chord> {
    let mut c = Chord {
        frets: frets.to_vec(),
        first_fret: position(frets),
        ..Default::default()
    };
    let mut stops = frets
        .iter()
        .enumerate()
        .rev()
        .filter_map(|(i, &f)| Some((i as u8, f.filter(|&n| n > 0)?)))
        .collect::<Vec<_>>();
    stops.sort_by_key(|&(_, f)| f);
    if stops.len() > 4 {
        let barre = widest(frets)?;
        let members = c.barre_strings(&barre).collect::<Vec<_>>();
        stops.retain(|&(s, _)| s == barre.last_string || !members.contains(&s));
        if stops.len() > 4 {
            return None;
        }
        c.barres.push(barre);
    }
    for (i, (s, _)) in stops.into_iter().enumerate() {
        c.fingers.insert(s, i as u8 + 1);
    }
    if let Some(b) = c.barres.first() {
        let finger = c.fingers[&b.last_string];
        for s in b.strings() {
            if frets[usize::from(s)] == Some(b.fret) {
                c.fingers.insert(s, finger);
            }
        }
    }
    Some(c)
}

// A barre can cover equal frets across higher stops, but not across lower or muted
// strings. Even the best single barre must leave at most three other fingers in use.
#[derive(Clone, Copy, Default)]
struct Grip {
    runs: [u8; 4],
    pressed: u8,
    longest: u8,
}

impl Grip {
    fn press(&mut self, relative: u8) -> bool {
        self.runs[relative as usize..].fill(0);
        if relative != 0 {
            self.pressed += 1;
            let run = &mut self.runs[relative as usize - 1];
            *run += 1;
            self.longest = self.longest.max(*run);
        }
        self.pressed <= 3 + self.longest
    }
}

struct Window<'a> {
    tuning: &'a [u8],
    partial: cecilia_core::PartialCapo,
    bass: usize,
    tones: Tones,
    foreign_bass: u16,
    start: u8,
    end: u8,
    best: Vec<(usize, Chord)>,
}

impl Window<'_> {
    fn visit(
        &mut self,
        frets: &mut [Option<u8>],
        i: usize,
        seen: u16,
        lowest: u16,
        skipped: bool,
        grip: Grip,
    ) {
        if i == frets.len() || (self.tones.required & !seen).count_ones() as usize > frets.len() - i
        {
            return;
        }
        // An unplayed outer string is free. Allow one muted string within a shape.
        if !skipped {
            let mut muted = grip;
            muted.press(0);
            self.visit(frets, i + 1, seen, lowest, seen != 0, muted);
        }
        for f in self.start..=self.end {
            if f != 0 && f <= self.partial.open(i) {
                continue;
            }
            let pitch = u16::from(self.tuning[i]) + u16::from(self.partial.sounding(i, f));
            let bit = 1 << (pitch % 12);
            // An added slash bass is a single bass note, not another upper chord tone.
            if self.tones.allowed & bit == 0 || self.foreign_bass & seen & bit != 0 {
                continue;
            }
            let mut next = grip;
            if !next.press(f - self.start.saturating_sub(1)) {
                continue;
            }
            frets[i] = Some(f);
            let found = seen | bit;
            let bass = lowest.min(pitch);
            // Each shape belongs to the window beginning at its lowest fret (including open).
            if self.tones.accepts(found)
                // A rootless chord without a slash has no prescribed lowest pitch.
                && (self.tones.allowed & (1 << self.bass) == 0 || usize::from(bass % 12) == self.bass)
                && frets.contains(&Some(self.start))
            {
                self.consider(frets, skipped, found);
            }
            self.visit(frets, i + 1, found, bass, skipped, next);
        }
        frets[i] = None;
    }

    fn consider(&mut self, frets: &[Option<u8>], skipped: bool, found: u16) {
        let muted = frets.iter().filter(|f| f.is_none()).count();
        let high = frets.iter().flatten().max().copied().unwrap_or(0);
        let low = frets
            .iter()
            .flatten()
            .filter(|&&f| f > 0)
            .min()
            .copied()
            .unwrap_or(0);
        let omitted = (self.tones.allowed & !found).count_ones() as usize;
        let cost = omitted * 4
            + muted * 5
            + usize::from(high)
            + usize::from(high - low) * 2
            + usize::from(skipped) * 6;
        let index = self.best.partition_point(|(score, _)| *score <= cost);
        if index >= 4 {
            return;
        }
        if let Some(c) = fingering(frets) {
            self.best.insert(index, (cost, c));
            self.best.truncate(4);
        }
    }
}

pub(super) fn search(
    formula: Formula,
    tones: Tones,
    name: &str,
    tuning: &[u8],
    partial: cecilia_core::PartialCapo,
    limit: u8,
) -> Vec<Chord> {
    // Imported tuning vectors are not constrained by the editor's string picker.
    if tuning.len() > 12 || tuning.len() < tones.required.count_ones() as usize {
        return Vec::new();
    }
    let mut ranked = Vec::new();
    let mut frets = vec![None; tuning.len()];
    for start in 0..=limit {
        let mut window = Window {
            tuning,
            partial,
            bass: formula.bass,
            tones,
            foreign_bass: if formula.inversion().is_none() {
                1 << formula.bass
            } else {
                0
            },
            start,
            end: start.max(1).saturating_add(3).min(limit),
            best: Vec::new(),
        };
        window.visit(&mut frets, 0, 0, u16::MAX, false, Grip::default());
        ranked.extend(window.best);
    }
    ranked.sort_by_key(|(score, _)| *score);
    ranked
        .into_iter()
        .take(32)
        .map(|(_, mut c)| {
            c.name = name.into();
            c.omitted = tones.omitted;
            c
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_reject_impossible_prefixes_but_allow_a_single_barre() {
        let fits = |frets: &[u8]| {
            let mut hand = Grip::default();
            for &fret in frets {
                if !hand.press(fret) {
                    return false;
                }
            }
            true
        };
        assert!(fits(&[1, 2, 3, 4, 1, 1]));
        assert!(fits(&[2, 3, 2, 0, 1, 4]));
        assert!(!fits(&[1, 2, 3, 4, 0, 1]));
        assert!(!fits(&[3, 2, 3, 1, 4]));
        assert!(!fits(&[1, 1, 0, 2, 2, 3, 4]));
    }

    #[test]
    fn oversized_imported_tuning_does_not_enter_the_recursive_search() {
        let tuning = [64, 59, 55, 50, 45, 40].repeat(3);
        assert!(
            search(
                Formula::default(),
                Formula::default().tones(),
                "C",
                &tuning,
                Default::default(),
                3
            )
            .is_empty()
        );
    }
}
