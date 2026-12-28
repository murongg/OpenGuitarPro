//! Guitar Pro stores notation choices per part, shared by the full score and track view.
use crate::{App, Change};
use cecilia_core::{Notation, Score, Staff, Track};

pub fn bit(kind: Notation) -> u8 {
    match kind {
        Notation::Standard => 1,
        Notation::Tab => 2,
        Notation::Slash => 4,
        Notation::Jianpu => 8,
    }
}

pub fn flags(t: &Track) -> u8 {
    t.staves()
        .iter()
        .fold(0, |mask, s| mask | bit(s.notation()))
}

fn staves(t: &Track, mask: u8) -> Vec<Staff> {
    let mut all = t.default_staves();
    if t.is_percussion() {
        all.push(Staff::Tab);
    } else {
        all.extend([Staff::Slash, Staff::Jianpu]);
    }
    all.retain(|s| mask & bit(s.notation()) != 0);
    if all == t.default_staves() {
        vec![]
    } else {
        all
    }
}

impl App {
    pub fn toggle_notation(&mut self, kind: Notation) {
        let score = &self.doc.score;
        let part = score.part_tracks(self.doc.track);
        let mask = flags(&score.tracks[self.doc.track]) ^ bit(kind);
        if mask == 0 {
            self.status = "Keep at least one notation".into();
            return;
        }
        let next = score.tracks[part.clone()]
            .iter()
            .map(|t| staves(t, mask))
            .collect();
        self.edit(Change::Staves(part.start, next));
    }
}

pub fn read_parts(data: &[u8], score: &mut Score) {
    // Only the first view has one mask per part. Never allocate from archive counts.
    let parts = score.parts();
    if data.len() < 9 + parts.len()
        || data[..4] == [0; 4]
        || data[5..9] != (parts.len() as u32).to_be_bytes()
    {
        return;
    }
    for (part, &value) in parts.into_iter().zip(&data[9..]) {
        let mask = match value & 15 {
            0 => 1,
            m => m,
        };
        for t in &mut score.tracks[part] {
            if crate::tracks::editable(t) {
                t.staves = staves(t, mask);
            }
        }
    }
}

// Patch only Cecilia's own freshly generated full-score and one-part views.
pub fn write_parts(data: &mut [u8], score: &Score) -> Result<(), &'static str> {
    let parts = score.parts();
    let count = parts.len();
    if data.len() != 13 + count * 7 || data[5..9] != (count as u32).to_be_bytes() {
        return Err("Track layout mismatch");
    }
    let (full, individual) = data[9..].split_at_mut(count);
    for ((part, mask), view) in parts
        .into_iter()
        .zip(full)
        .zip(individual.chunks_exact_mut(6))
    {
        let t = &score.tracks[part.start];
        if crate::tracks::editable(t) {
            *mask = flags(t);
            view[5] = *mask;
        }
    }
    Ok(())
}
