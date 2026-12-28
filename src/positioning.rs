//! Choose equal-pitch TAB positions for a phrase, keeping each voice playable against the others.
use crate::{App, Change, assistant::Scope, simile, tuning};
use cecilia_core::{Beat, Note, Track, TrackKind};

struct Shape {
    notes: Vec<Note>,
    position: u8,
    cost: u64,
    previous: usize,
}

impl Shape {
    fn new(notes: Vec<Note>, original: &[Note], previous: &[Shape]) -> Self {
        let frets = notes
            .iter()
            .filter(|n| !n.dead && n.fret != 0)
            .map(|n| n.fret);
        let low = frets.clone().min().unwrap_or(0);
        let high = frets.max().unwrap_or(0);
        let position = low.midpoint(high);
        let span = u64::from(high - low);
        // A few frets of reach are cheaper than a shift. An open string needs no shift.
        let (previous, cost) = previous
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let travel = if position == 0 || p.position == 0 {
                    0
                } else {
                    position.abs_diff(p.position).saturating_sub(2)
                };
                (i, p.cost + 6 * u64::from(travel))
            })
            .min_by_key(|&(_, cost)| cost)
            .unwrap_or_default();
        let cost = cost + span * span * 3 + u64::from(high) + u64::from(notes != original);
        Self {
            notes,
            position,
            cost,
            previous,
        }
    }
}

fn shapes(
    board: &tuning::Editor,
    t: &Track,
    beat: &Beat,
    locked: u16,
    reserved: u16,
    previous: &[Shape],
) -> Vec<Shape> {
    let mut candidates = vec![Shape::new(beat.notes.clone(), &beat.notes, previous)];
    if beat.effects.barre.is_some()
        || beat.effects.stroke.is_some()
        || beat.effects.rasgueado
        || beat.chord.is_some()
    {
        return candidates;
    }
    let mut rows: Vec<Vec<Note>> = beat
        .notes
        .iter()
        .map(|n| {
            if n.dead
                || n.tie
                || !n.effects.slides.is_empty()
                || n.effects.left_finger.is_some()
                || n.effects.right_finger.is_some()
                || n.effects.bend.is_some()
                || n.effects.left_hand_tap
                || locked & (1 << n.string) != 0
            {
                return vec![n.clone()];
            }
            (0..t.strings.len())
                .filter(|s| locked & (1 << s) == 0)
                .filter_map(|s| board.placement(n, t, s, true, 0))
                .collect()
        })
        .collect();
    if let [row] = rows.as_mut_slice() {
        candidates.extend(
            row.drain(..)
                .filter(|n| n != &beat.notes[0] && reserved & (1 << n.string) == 0)
                .map(|n| Shape::new(vec![n], &beat.notes, previous)),
        );
        return candidates;
    }
    let mut positions: Vec<_> = rows.iter().flatten().map(|n| n.fret).collect();
    positions.sort_unstable();
    positions.dedup();
    // Match at each possible hand position instead of enumerating every chord permutation.
    for fret in positions {
        for (row, n) in rows.iter_mut().zip(&beat.notes) {
            row.sort_unstable_by_key(|p| (p.fret.abs_diff(fret), p.string != n.string, p.string));
        }
        if let Ok(notes) = board.fit(rows.clone(), reserved)
            && !candidates.iter().any(|c| c.notes == notes)
        {
            candidates.push(Shape::new(notes, &beat.notes, previous));
        }
    }
    candidates
}

fn strings(beat: &Beat) -> u16 {
    beat.notes.iter().fold(0, |mask, n| mask | (1 << n.string))
}

pub fn commit(app: &mut App, scope: &Scope) -> Result<(), &'static str> {
    let (bars, span) = scope.resolve(app)?;
    let track = app.doc.track;
    let source = &app.doc.score.tracks[track];
    if source.kind != TrackKind::Fretted {
        return Err("Automatic positioning requires a fretted instrument");
    }
    if !(1..=10).contains(&source.strings.len()) {
        return Err("Unsupported string count");
    }
    if simile::splits_pair(source, bars.clone()) {
        return Err("Select repeats and source bars or expand repeats");
    }
    for n in source
        .bars
        .iter()
        .flat_map(|b| &b.voices)
        .flat_map(|v| &v.beats)
        .flat_map(|b| &b.notes)
    {
        if usize::from(n.string) >= source.strings.len() {
            return Err("Invalid string");
        }
    }
    let board = tuning::Editor::new(source);
    let mut part = source.clone();
    for v in 0..source
        .bars
        .iter()
        .map(|b| b.voices.len())
        .max()
        .unwrap_or(0)
    {
        let mut phrase = Vec::<(usize, usize, Vec<Shape>)>::new();
        let mut beats = source
            .bars
            .iter()
            .enumerate()
            .flat_map(|(bar, b)| {
                b.voices.get(v).into_iter().flat_map(move |voice| {
                    voice
                        .beats
                        .iter()
                        .enumerate()
                        .map(move |(i, beat)| (bar, i, beat))
                })
            })
            .peekable();
        let mut ringing = 0u16;
        let mut incoming = 0;
        let mut tick = 0;
        while let Some((bar, i, beat)) = beats.next() {
            if i == 0 {
                tick = 0;
            }
            let start = tick;
            tick += beat.ticks();
            let mut locked = ringing | incoming;
            // Playback releases a ringing string on its next attack in this voice.
            // Process both sides of the selection so a range cannot cut a link.
            incoming = 0;
            for n in &beat.notes {
                let bit = 1 << n.string;
                if !n.tie {
                    ringing &= !bit;
                }
                if n.effects.let_ring {
                    ringing |= bit;
                    locked |= bit;
                }
                if tuning::links_next(n) || beat.effects.legato {
                    incoming |= bit;
                    locked |= bit;
                }
            }
            if let Some((_, _, next)) = beats.peek() {
                for n in next.notes.iter().filter(|n| n.tie) {
                    locked |= 1 << n.string;
                }
            }
            if !bars.contains(&bar)
                || source.bars[bar].simile.is_some()
                || beat.notes.is_empty()
                || span
                    .as_ref()
                    .is_some_and(|s| !s.contains(track, v, bar, i, start))
            {
                continue;
            }
            let mut reserved = 0;
            for (other, voice) in part.bars[bar].voices.iter().enumerate() {
                if v == other {
                    continue;
                }
                let mut at = 0;
                for b in &voice.beats {
                    if at >= tick.max(start + 1) {
                        break;
                    }
                    if at + b.ticks().max(1) > start {
                        reserved |= strings(b);
                    }
                    at += b.ticks();
                }
            }
            let prev = phrase.last().map_or(&[][..], |(_, _, p)| p.as_slice());
            phrase.push((bar, i, shapes(&board, source, beat, locked, reserved, prev)));
        }
        let Some(mut best) = phrase.last().and_then(|(_, _, row)| {
            row.iter()
                .enumerate()
                .min_by_key(|(_, c)| c.cost)
                .map(|(i, _)| i)
        }) else {
            continue;
        };
        for (bar, i, mut row) in phrase.into_iter().rev() {
            let chosen = row.swap_remove(best);
            part.bars[bar].voices[v].beats[i].notes = chosen.notes;
            best = chosen.previous;
        }
    }
    if part != *source {
        simile::sync(&mut part, bars.filter(|&i| source.bars[i].simile.is_none()));
        app.edit(Change::Parts(vec![(track, part)], vec![]));
    }
    Ok(())
}
