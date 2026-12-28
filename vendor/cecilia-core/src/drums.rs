//! General MIDI drum kit: lanes for tablature-style display and entry keys.

/// Display lane of a drum note, top to bottom: cymbals, hi-hat, snare, high toms, low toms,
/// bass drum.
pub fn lane(key: u8) -> u8 {
    match key {
        35 | 36 => 5,
        41 | 43 | 45 => 4,
        37..=40 => 2,
        47 | 48 | 50 => 3,
        42 | 44 | 46 => 1,
        _ => 0,
    }
}

/// Short labels of the lanes.
pub const LANES: [&str; 6] = ["CY", "HH", "SN", "T1", "FT", "BD"];

/// Whether the instrument is a cymbal or hi-hat (drawn with an x).
pub fn is_cymbal(key: u8) -> bool {
    matches!(key, 42 | 44 | 46 | 49 | 51 | 52 | 53 | 55 | 57 | 59)
}

/// The instrument a letter enters on a drum track, as a MIDI key.
pub fn key_for_letter(c: char) -> Option<u8> {
    Some(match c {
        'k' => 36, // bass drum
        's' => 38, // snare
        'h' => 42, // closed hi-hat
        'o' => 46, // open hi-hat
        'p' => 44, // pedal hi-hat
        'c' => 49, // crash
        'd' => 51, // ride (r stays rest)
        't' => 50, // high tom
        'm' => 47, // mid tom
        'f' => 43, // floor tom
        _ => return None,
    })
}

/// Name of a General MIDI drum key.
pub fn name(key: u8) -> &'static str {
    match key {
        35 | 36 => "bass drum",
        37 => "side stick",
        38 | 40 => "snare",
        39 => "clap",
        41 | 43 => "floor tom",
        45 | 47 => "mid tom",
        48 | 50 => "high tom",
        42 => "closed hi-hat",
        44 => "pedal hi-hat",
        46 => "open hi-hat",
        49 | 57 => "crash",
        51 | 59 => "ride",
        53 => "ride bell",
        52 => "china",
        55 => "splash",
        _ => "percussion",
    }
}

/// Percussion staff from pedal hi-hat (below the staff) to crash (above).
/// Keys in each group follow the numeric articulation shortcuts.
pub const LINES: [&[u8]; 12] = [
    &[44, 78, 79, 86, 87],
    &[60, 61, 62, 63, 64],
    &[36, 35, 27],
    &[43, 41, 65, 66, 28],
    &[45, 67, 68, 29, 30],
    &[47, 75, 76, 77, 31],
    &[38, 37, 40, 39, 58],
    &[48, 56, 73, 74, 32, 33, 34],
    &[50, 54, 69, 70, 82, 85],
    &[51, 53, 59, 71, 72, 83, 84],
    &[42, 46],
    &[49, 57, 52, 55, 80, 81],
];

pub fn position(key: u8) -> i32 {
    LINES
        .iter()
        .position(|keys| keys.contains(&key))
        .map_or(8, |i| i as i32 - 1)
}
