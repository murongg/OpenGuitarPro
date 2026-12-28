//! Chord symbols, pitch classes and the tones required for playable voicings.
use cecilia_core::Chord;

pub const ROOTS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
pub(crate) const FLATS: [&str; 12] = [
    "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B",
];
pub const TYPES: &[(&str, &[u8])] = &[
    ("", &[0, 4, 7]),
    ("m", &[0, 3, 7]),
    ("7", &[0, 4, 7, 10]),
    ("maj7", &[0, 4, 7, 11]),
    ("m7", &[0, 3, 7, 10]),
    ("5", &[0, 7]),
    ("sus2", &[0, 2, 7]),
    ("sus4", &[0, 5, 7]),
    ("dim", &[0, 3, 6]),
    ("aug", &[0, 4, 8]),
    ("6", &[0, 4, 7, 9]),
    ("m6", &[0, 3, 7, 9]),
    ("add9", &[0, 4, 7, 14]),
    ("madd9", &[0, 3, 7, 14]),
    ("dim7", &[0, 3, 6, 9]),
    ("m7b5", &[0, 3, 6, 10]),
    ("7b5", &[0, 4, 6, 10]),
    ("7#5", &[0, 4, 8, 10]),
    ("7b9", &[0, 4, 7, 10, 13]),
    ("7#9", &[0, 4, 7, 10, 15]),
    ("9", &[0, 4, 7, 10, 14]),
    ("maj9", &[0, 4, 7, 11, 14]),
    ("m9", &[0, 3, 7, 10, 14]),
    ("11", &[0, 4, 7, 10, 14, 17]),
    ("maj11", &[0, 4, 7, 11, 14, 17]),
    ("m11", &[0, 3, 7, 10, 14, 17]),
    ("13", &[0, 4, 7, 10, 14, 17, 21]),
    ("maj13", &[0, 4, 7, 11, 14, 17, 21]),
    ("m13", &[0, 3, 7, 10, 14, 17, 21]),
];

pub(crate) fn pitch_mask(root: u8, intervals: &[u8]) -> u16 {
    intervals
        .iter()
        .fold(0, |mask, i| mask | 1 << ((root + i) % 12))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Formula {
    pub root: usize,
    pub kind: usize,
    pub bass: usize,
    pub flats: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct Tones {
    pub allowed: u16,
    pub required: u16,
    pub omitted: u8,
}

impl Tones {
    pub fn accepts(self, notes: u16) -> bool {
        notes & self.required == self.required && notes & !self.allowed == 0
    }
}

impl Formula {
    pub fn inversion(self) -> Option<usize> {
        TYPES[self.kind]
            .1
            .iter()
            .position(|&n| (self.root + usize::from(n)) % 12 == self.bass)
    }

    pub fn inverted(self, index: usize) -> Option<Self> {
        let &interval = TYPES[self.kind].1.get(index)?;
        let mut next = self.with_bass((self.root + usize::from(interval)) % 12);
        if matches!(interval, 3 | 6 | 10 | 13) && ROOTS[self.root] == FLATS[self.root] {
            next.flats = true;
        }
        Some(next)
    }

    pub fn with_bass(self, bass: usize) -> Self {
        Self { bass, ..self }
    }

    pub fn with_kind(self, kind: usize) -> Self {
        let next = Self { kind, ..self };
        if let Some(i) = self.inversion() {
            next.inverted(i)
                .unwrap_or_else(|| next.with_bass(self.root))
        } else {
            next
        }
    }

    pub fn extension(self, index: usize) -> Option<Self> {
        let series = [
            ["7", "9", "11", "13"],
            ["m7", "m9", "m11", "m13"],
            ["maj7", "maj9", "maj11", "maj13"],
        ];
        let current = match TYPES[self.kind].0 {
            "" => "7",
            "m" => "m7",
            suffix => suffix,
        };
        let family = series.iter().find(|row| row.contains(&current))?;
        let suffix = family.get(index)?;
        let kind = TYPES.iter().position(|(s, _)| s == suffix)?;
        Some(self.with_kind(kind))
    }

    pub fn degrees(self) -> impl Iterator<Item = (u8, u16)> {
        TYPES[self.kind].1.iter().map(move |&interval| {
            (
                self.degree(interval),
                1 << ((self.root + usize::from(interval)) % 12),
            )
        })
    }

    fn degree(self, interval: u8) -> u8 {
        match interval {
            0 => 1,
            2 => 2,
            3 | 4 => 3,
            5 => 4,
            6..=8 => 5,
            9 if TYPES[self.kind].0 != "dim7" => 6,
            9..=11 => 7,
            13..=15 => 9,
            17 => 11,
            21 => 13,
            _ => unreachable!("unknown chord interval"),
        }
    }

    fn slot(degree: u8) -> u8 {
        // A suspension replaces the third. A sixth takes the seventh's slot.
        1 << if degree == 4 { 1 } else { degree / 2 }
    }

    fn exact(self, omitted: u8) -> Option<Tones> {
        let mut notes = 0;
        let mut slots = 0;
        for (degree, bit) in self.degrees() {
            let slot = Self::slot(degree);
            slots |= slot;
            if omitted & slot == 0 {
                notes |= bit;
            }
        }
        if notes == 0 || omitted & !slots != 0 {
            return None;
        }
        if self.root != self.bass {
            let bass = 1 << self.bass;
            if self.inversion().is_some() && notes & bass == 0 {
                return None;
            }
            notes |= bass;
        }
        Some(Tones {
            required: notes,
            allowed: notes,
            omitted,
        })
    }

    pub(super) fn voiced(self, tuning: &[u8], shape: &Chord) -> Option<Tones> {
        if shape.omitted == 0 {
            return self.matches(tuning, &shape.frets).then(|| self.tones());
        }
        let (notes, bass) = sounding(tuning, &shape.frets);
        let tones = self.exact(shape.omitted)?;
        (tones.accepts(notes) && (tones.allowed & (1 << self.bass) == 0 || bass == self.bass))
            .then_some(tones)
    }

    pub fn matches_shape(self, tuning: &[u8], shape: &Chord) -> bool {
        self.voiced(tuning, shape).is_some()
    }

    // On a short instrument the full chord may have no candidates. Let the user
    // uncheck a tone before the first fingering exists.
    pub fn components(self, tuning: &[u8], shape: &Chord) -> Vec<(u8, bool)> {
        let notes = if shape.frets.iter().all(Option::is_none) {
            self.tones().required
        } else if self.matches_shape(tuning, shape) {
            sounding(tuning, &shape.frets).0
        } else {
            return Vec::new();
        };
        self.degrees()
            .map(|(degree, bit)| (degree, notes & bit != 0))
            .collect()
    }

    pub fn sounding_bass(self, tuning: &[u8], shape: &Chord) -> usize {
        if shape.omitted & 1 != 0 && self.matches_shape(tuning, shape) {
            sounding(tuning, &shape.frets).1
        } else {
            self.bass
        }
    }

    pub(crate) fn toggle(self, parts: &[(u8, bool)], degree: u8) -> Option<Tones> {
        if !parts.iter().any(|&(d, _)| d == degree) {
            return None;
        }
        let mut omitted = 0;
        for &(d, present) in parts {
            let keep = if d == degree { !present } else { present };
            if !keep {
                omitted |= Self::slot(d);
            }
        }
        self.exact(omitted)
    }

    pub fn omissions(lang: crate::locale::Language, parts: &[(u8, bool)]) -> String {
        let omitted = parts
            .iter()
            .filter(|(_, on)| !*on)
            .map(|(degree, _)| degree.to_string())
            .collect::<Vec<_>>();
        match omitted.as_slice() {
            [] => String::new(),
            [one] if one == "1" => lang.tr("Omit root").into(),
            _ => lang.format(
                "Omit {}",
                &[format_args!(
                    "{}",
                    omitted.join(match lang {
                        crate::locale::Language::Chinese
                        | crate::locale::Language::Traditional
                        | crate::locale::Language::Japanese => "、",
                        _ => ", ",
                    })
                )],
            ),
        }
    }

    // Compound intervals keep their letter: a sharp ninth and a minor third
    // share a fret but belong on different staff positions.
    pub fn spelling(self, pc: usize) -> Option<(usize, i8)> {
        use cecilia_core::staff;
        let intervals = TYPES[self.kind].1;
        let &interval = intervals
            .iter()
            .find(|&&n| (self.root + n as usize) % 12 == pc)?;
        let steps = i32::from(self.degree(interval)) - 1;
        let root = staff::letter_step(self.pitches()[self.root].chars().next()?)?;
        let degree = root + steps;
        let alter = self.root as i32 + 12 + i32::from(interval) - staff::letter_midi(degree, 0);
        (-2..=2)
            .contains(&alter)
            .then_some(((degree % 7) as usize, alter as i8))
    }

    pub fn pitches(self) -> &'static [&'static str; 12] {
        if self.flats { &FLATS } else { &ROOTS }
    }

    pub fn name(self) -> String {
        let names = self.pitches();
        let mut name = format!("{}{}", names[self.root], TYPES[self.kind].0);
        if self.root != self.bass {
            name.push('/');
            name.push_str(names[self.bass]);
        }
        name
    }

    pub fn matches(self, tuning: &[u8], frets: &[Option<u8>]) -> bool {
        let (notes, bass) = sounding(tuning, frets);
        self.bass == bass && self.tones().accepts(notes)
    }

    pub fn shift(self, steps: usize) -> Self {
        Self {
            root: (self.root + steps) % 12,
            bass: (self.bass + steps) % 12,
            ..self
        }
    }

    pub(super) fn tones(self) -> Tones {
        let intervals = TYPES[self.kind].1;
        let root = self.root as u8;
        let allowed = pitch_mask(root, intervals) | 1 << self.bass;
        // Extended shapes may omit a perfect fifth and intermediate extensions.
        // A slash bass is always required, even when that tone is otherwise optional.
        let required = if intervals.len() >= 5 {
            pitch_mask(
                root,
                &[
                    0,
                    intervals[1],
                    intervals[3],
                    intervals[intervals.len() - 1],
                ],
            ) | 1 << self.bass
        } else {
            allowed
        };
        Tones {
            allowed,
            required,
            omitted: 0,
        }
    }
}

pub fn parse(name: &str) -> Option<Formula> {
    let name = name.trim().replace('♭', "b").replace('♯', "#");
    let (chord, low) = name
        .split_once('/')
        .map_or((name.as_str(), None), |(c, b)| (c.trim(), Some(b.trim())));
    let pitch = |note: &str| (0..12).find(|&i| note == ROOTS[i] || note == FLATS[i]);
    for (kind, (suffix, _)) in TYPES.iter().enumerate() {
        if let Some(note) = chord.strip_suffix(suffix)
            && let Some(root) = pitch(note)
        {
            let bass = if let Some(note) = low {
                pitch(note)?
            } else {
                root
            };
            return Some(Formula {
                root,
                kind,
                bass,
                flats: note.contains('b') || low.is_some_and(|s| s.contains('b')),
            });
        }
    }
    None
}

fn sounding(tuning: &[u8], frets: &[Option<u8>]) -> (u16, usize) {
    let mut mask = 0u16;
    let mut bass = u16::MAX;
    for (s, f) in tuning.iter().zip(frets) {
        if let Some(f) = f {
            let pitch = *s as u16 + *f as u16;
            mask |= 1 << (pitch % 12);
            bass = bass.min(pitch);
        }
    }
    (mask, usize::from(bass % 12))
}

pub fn identify(tuning: &[u8], frets: &[Option<u8>], flats: bool) -> String {
    let (mask, bass) = sounding(tuning, frets);
    let mut abbreviated = None;
    for i in 0..12 {
        let root = (bass + i) % 12;
        for (kind, (_, intervals)) in TYPES.iter().enumerate() {
            let formula = Formula {
                root,
                kind,
                bass,
                flats,
            };
            let full = pitch_mask(root as u8, intervals);
            if full == mask {
                return formula.name();
            }
            // Prefer any exact interpretation to an abbreviated one. Never infer
            // an extra slash bass when identifying a manually entered voicing.
            if abbreviated.is_none()
                && intervals.len() >= 5
                && mask & !full == 0
                && formula.tones().accepts(mask)
            {
                abbreviated = Some(formula);
            }
        }
    }
    abbreviated.map(Formula::name).unwrap_or_default()
}
