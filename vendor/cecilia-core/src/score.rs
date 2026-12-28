use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{Duration, DurationValue, TICKS_PER_QUARTER};

/// Unsupported source-format data kept for lossless round-trips, keyed by `format.field`.
pub type Extras = BTreeMap<String, String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MixPoint {
    pub bar: usize,
    /// Millionths of the written bar, as in GPIF. Meter edits keep the same fraction.
    pub position: u32,
    pub value: i16,
    pub linear: bool,
}

impl MixPoint {
    pub const UNIT: u32 = 1_000_000;
    pub fn at(self) -> f64 {
        self.bar as f64 + f64::from(self.position) / f64::from(Self::UNIT)
    }
    pub fn sample(curve: &[Self], at: f64) -> Option<f32> {
        let i = curve.partition_point(|p| p.at() <= at);
        let p = curve.get(i.saturating_sub(1))?;
        let mut v = f32::from(p.value);
        if i > 0
            && p.linear
            && let Some(next) = curve.get(i)
        {
            let f = (at - p.at()) / (next.at() - p.at());
            v += (f32::from(next.value) - v) * f as f32;
        }
        Some(v)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Automation {
    pub volume: Vec<MixPoint>,
    pub pan: Vec<MixPoint>,
}
impl Automation {
    pub fn is_empty(&self) -> bool {
        self.volume.is_empty() && self.pan.is_empty()
    }
    pub fn gains(&self, at: f64, base: [f32; 2]) -> [f32; 2] {
        let volume = MixPoint::sample(&self.volume, at).unwrap_or(100.) / 100.;
        if let Some(p) = MixPoint::sample(&self.pan, at) {
            let pan = (p + 100.) / 200.;
            let gain = volume * base[0].hypot(base[1]);
            [gain * (1. - pan).sqrt(), gain * pan.sqrt()]
        } else {
            base.map(|v| v * volume)
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Score {
    #[serde(default)]
    pub fingerings: FingeringStyle,
    #[serde(default, skip_serializing_if = "Automation::is_empty")]
    pub automation: Automation,
    pub meta: Metadata,
    /// Initial tempo in quarter notes per minute.
    pub tempo: u32,
    pub master_bars: Vec<MasterBar>,
    pub tracks: Vec<Track>,
    pub lyrics: Option<Lyrics>,
    /// The first bar is a pickup (anacrusis) lasting only as long as its contents.
    pub anacrusis: bool,
    /// Audio track synchronised to the score.
    pub audio: Option<AudioSync>,
    /// Page size, margins and the header and footer templates (printing).
    #[serde(default)]
    pub page: PageSetup,
    /// Manual page-layout overrides (design mode); only the native format keeps them.
    #[serde(
        default,
        skip_serializing_if = "crate::design::DesignOverrides::is_empty"
    )]
    pub design: crate::design::DesignOverrides,
    pub extras: Extras,
}

/// Indexes in the score stylesheet. Finger numbers on notes always remain 0..4.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FingeringStyle {
    pub left: u8,
    pub right: u8,
}

impl FingeringStyle {
    pub const LEFT: [[char; 5]; 2] = [['T', '1', '2', '3', '4'], ['P', '1', '2', '3', '4']];
    pub const RIGHT: [[char; 5]; 4] = [
        ['p', 'i', 'm', 'a', 'c'],
        ['p', 'i', 'm', 'a', 'x'],
        ['p', 'i', 'm', 'a', 'e'],
        ['t', 'i', 'm', 'a', 'o'],
    ];
    pub fn left(self) -> [char; 5] {
        Self::LEFT
            .get(self.left as usize)
            .copied()
            .unwrap_or(Self::LEFT[0])
    }
    pub fn right(self) -> [char; 5] {
        Self::RIGHT
            .get(self.right as usize)
            .copied()
            .unwrap_or(Self::RIGHT[0])
    }
}

/// Whole micrometres keep custom spacing and fractional presets exact across edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffSpacing {
    pub microns: u16,
    pub scale_fonts: bool,
    pub rhythm_tenths: u8,
}
impl Default for StaffSpacing {
    fn default() -> Self {
        Self {
            microns: 1500,
            scale_fonts: true,
            rhythm_tenths: 5,
        }
    }
}
impl StaffSpacing {
    pub fn valid(self) -> bool {
        (800..=3000).contains(&self.microns) && self.rhythm_tenths <= 10
    }
    pub fn factor(self) -> f64 {
        f64::from(self.microns.clamp(800, 3000)) / 1500.
    }
    pub fn font_factor(self) -> f64 {
        if self.scale_fonts { self.factor() } else { 1. }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffGroups {
    pub tab: bool,
    pub families: bool,
    pub separator: bool,
}

impl Default for StaffGroups {
    fn default() -> Self {
        Self {
            tab: true,
            families: false,
            separator: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackNameStyle {
    pub single: bool,
    pub multi: bool,
    /// GP placement codes: 0 first system, 1 first on each page, 2 every system.
    pub single_mode: u8,
    pub multi_mode: u8,
    pub first_short: bool,
    pub other_short: bool,
    pub first_horizontal: bool,
    pub other_horizontal: bool,
}

impl Default for TrackNameStyle {
    fn default() -> Self {
        Self {
            single: true,
            multi: true,
            single_mode: 0,
            multi_mode: 1,
            first_short: true,
            other_short: true,
            first_horizontal: true,
            other_horizontal: false,
        }
    }
}

/// Stave dimensions use hundredths (line thickness) and tenths (gap) of a staff space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemStyle {
    #[serde(default)]
    pub groups: StaffGroups,
    #[serde(default)]
    pub names: TrackNameStyle,
    pub thickness: u8,
    pub gap: u16,
    pub indent_mm: u8,
    pub slash_lines: bool,
    pub slash_barlines: bool,
    pub extend_barlines: bool,
    pub repeat_clef: bool,
    pub system_time: bool,
    pub section_time: bool,
}

impl Default for SystemStyle {
    fn default() -> Self {
        Self {
            groups: Default::default(),
            names: Default::default(),
            thickness: 13,
            gap: 40,
            indent_mm: 0,
            slash_lines: true,
            slash_barlines: true,
            extend_barlines: false,
            repeat_clef: true,
            system_time: false,
            section_time: false,
        }
    }
}

impl SystemStyle {
    pub fn valid(self) -> bool {
        (1..=100).contains(&self.thickness)
            && self.gap <= 500
            && self.indent_mm <= 100
            && self.names.single_mode <= 2
            && self.names.multi_mode <= 2
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BarNumbers {
    #[default]
    All,
    System,
    Hidden,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextStyle {
    pub bars: BarNumbers,
    pub lyrics_above: bool,
    pub hide_lyrics: bool,
    pub tempo_decimals: bool,
}

/// Page layout of the printed score, as Guitar Pro keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageSetup {
    #[serde(default)]
    pub text: TextStyle,
    #[serde(default)]
    pub captions: crate::captions::Captions,
    #[serde(default)]
    pub spacing: StaffSpacing,
    #[serde(default)]
    pub systems: SystemStyle,
    /// Page size in millimetres.
    pub width: u32,
    pub height: u32,
    /// Margins in millimetres.
    pub margin_left: u32,
    pub margin_right: u32,
    pub margin_top: u32,
    pub margin_bottom: u32,
    /// Size of the score on the page, in percent.
    pub scale: u32,
    /// Which of the header and footer templates are shown (Guitar Pro's flag bits).
    pub header_flags: u16,
    /// Title, subtitle, artist, album, words, music, words and music, copyright (two lines)
    /// and page number templates, with `%TITLE%`-style placeholders.
    pub templates: [String; 10],
}

impl Default for PageSetup {
    fn default() -> Self {
        Self {
            text: Default::default(),
            captions: Default::default(),
            spacing: Default::default(),
            systems: Default::default(),
            width: 210,
            height: 297,
            margin_left: 10,
            margin_right: 10,
            margin_top: 15,
            margin_bottom: 10,
            scale: 100,
            header_flags: 0x01FF,
            templates: [
                "%TITLE%",
                "%SUBTITLE%",
                "%ARTIST%",
                "%ALBUM%",
                "Words by %WORDS%",
                "Music by %MUSIC%",
                "Words & Music by %WORDSMUSIC%",
                "Copyright %COPYRIGHT%",
                "All Rights Reserved - International Copyright Secured",
                "Page %N%/%P%",
            ]
            .map(String::from),
        }
    }
}

/// A recorded audio track and the points that align it with the score.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioSync {
    /// Path of the audio file, relative to the score file or inside its container.
    pub file: Option<String>,
    /// Sample offset of the audio relative to the start of the score (44.1 kHz frames).
    pub frame_padding: i64,
    pub points: Vec<SyncPoint>,
    /// A chant score's sync: points on notes (by [`crate::chant::ChantNote::id`]). `points` is
    /// then derived from these for the cached bars after every change and not saved.
    #[serde(default)]
    pub chant_points: Vec<ChantSyncPoint>,
    /// A modern score's sync: points on beats (by [`Beat::id`]). `points` is then derived from
    /// these (and `note_anchors`), as for a chant.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub beat_points: Vec<BeatSyncPoint>,
    /// A chant's timing note by note, derived from `chant_points` (not saved): for the start
    /// tick of every note in the performance, the audio frame it is at and the tempo (quarter
    /// notes a minute) after it. The player times the notes by these, so that each sounds
    /// where the waveform's ruler puts it; `points` stays as the bars' (progress, seeking).
    #[serde(skip)]
    pub note_anchors: Vec<(u64, i64, f64)>,
    /// Audio bytes stored inside the score file (GP7/8 backing tracks, `.cc` archives);
    /// `file` then names the entry. Not part of the JSON model.
    #[serde(skip)]
    pub embedded: Option<std::sync::Arc<Vec<u8>>>,
}

/// Aligns the start of a chant note with a position in the audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChantSyncPoint {
    /// The note's stable id.
    pub note: u32,
    /// Audio position in 44.1 kHz frames (including the audio's padding, as [`SyncPoint`]).
    pub frame: i64,
}

/// Aligns the start of a beat of a modern score with a position in the audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BeatSyncPoint {
    /// The beat's stable id ([`Beat::id`]).
    pub beat: u32,
    /// Audio position in 44.1 kHz frames (with the audio's padding, as [`SyncPoint`]).
    pub frame: i64,
}

/// Aligns the start of a bar occurrence (in playback order) with a position in the audio.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SyncPoint {
    pub bar: usize,
    /// Which repetition of the bar (0 = first time it is played).
    pub occurrence: u32,
    /// Audio position in 44.1 kHz frames.
    pub frame: i64,
    /// Tempo of the recording from this point, in quarter notes per minute.
    pub tempo: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Metadata {
    pub title: String,
    pub subtitle: String,
    pub artist: String,
    pub album: String,
    pub words: String,
    pub music: String,
    pub copyright: String,
    pub tab_author: String,
    pub instructions: String,
    pub notices: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeSignature {
    pub numerator: u8,
    pub denominator: u8,
}

impl Default for TimeSignature {
    fn default() -> Self {
        Self {
            numerator: 4,
            denominator: 4,
        }
    }
}

impl TimeSignature {
    pub fn bar_ticks(&self) -> u32 {
        let den = self.denominator.max(1) as u32;
        self.numerator as u32 * TICKS_PER_QUARTER * 4 / den
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeySignature {
    /// Number of sharps (positive) or flats (negative).
    pub accidentals: i8,
    pub minor: bool,
}

impl KeySignature {
    /// First degree without octave dots, as a written diatonic staff position.
    pub fn numbered_origin(self) -> i32 {
        // One fifth advances four letters. The relative minor starts on the sixth.
        4 * 7 + (i32::from(self.accidentals) * 4 + if self.minor { 5 } else { 0 }).rem_euclid(7)
    }

    pub fn name(self) -> &'static str {
        const MINOR: [&str; 15] = [
            "Abm", "Ebm", "Bbm", "Fm", "Cm", "Gm", "Dm", "Am", "Em", "Bm", "F#m", "C#m", "G#m",
            "D#m", "A#m",
        ];
        if self.minor {
            MINOR[(self.accidentals.clamp(-7, 7) + 7) as usize]
        } else {
            self.major_name()
        }
    }

    /// Major key sharing this signature.
    pub fn major_name(self) -> &'static str {
        const MAJOR: [&str; 15] = [
            "Cb", "Gb", "Db", "Ab", "Eb", "Bb", "F", "C", "G", "D", "A", "E", "B", "F#", "C#",
        ];
        MAJOR[(self.accidentals.clamp(-7, 7) + 7) as usize]
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TripletFeel {
    #[default]
    None,
    Eighth,
    Sixteenth,
    DottedEighth,
    DottedSixteenth,
    ScottishEighth,
    ScottishSixteenth,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marker {
    pub title: String,
    pub color: Color,
    /// Section letter (Guitar Pro's `A`, `B` …), shown boxed before the title.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub letter: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Direction {
    Coda,
    DoubleCoda,
    Segno,
    SegnoSegno,
    Fine,
    DaCapo,
    DaCapoAlCoda,
    DaCapoAlDoubleCoda,
    DaCapoAlFine,
    DaSegno,
    DaSegnoAlCoda,
    DaSegnoAlDoubleCoda,
    DaSegnoAlFine,
    DaSegnoSegno,
    DaSegnoSegnoAlCoda,
    DaSegnoSegnoAlDoubleCoda,
    DaSegnoSegnoAlFine,
    DaCoda,
    DaDoubleCoda,
}

impl Direction {
    /// Every direction, in the order the palette lists them.
    pub const ALL: [Direction; 19] = [
        Direction::Fine,
        Direction::Segno,
        Direction::SegnoSegno,
        Direction::Coda,
        Direction::DoubleCoda,
        Direction::DaCapo,
        Direction::DaCapoAlCoda,
        Direction::DaCapoAlDoubleCoda,
        Direction::DaCapoAlFine,
        Direction::DaSegno,
        Direction::DaSegnoAlCoda,
        Direction::DaSegnoAlDoubleCoda,
        Direction::DaSegnoAlFine,
        Direction::DaSegnoSegno,
        Direction::DaSegnoSegnoAlCoda,
        Direction::DaSegnoSegnoAlDoubleCoda,
        Direction::DaSegnoSegnoAlFine,
        Direction::DaCoda,
        Direction::DaDoubleCoda,
    ];

    /// The name as typed in `:direction`, e.g. `da-capo-al-coda`.
    pub fn name(self) -> &'static str {
        match self {
            Direction::Coda => "coda",
            Direction::DoubleCoda => "double-coda",
            Direction::Segno => "segno",
            Direction::SegnoSegno => "double-segno",
            Direction::Fine => "fine",
            Direction::DaCapo => "da-capo",
            Direction::DaCapoAlCoda => "da-capo-al-coda",
            Direction::DaCapoAlDoubleCoda => "da-capo-al-double-coda",
            Direction::DaCapoAlFine => "da-capo-al-fine",
            Direction::DaSegno => "dal-segno",
            Direction::DaSegnoAlCoda => "dal-segno-al-coda",
            Direction::DaSegnoAlDoubleCoda => "dal-segno-al-double-coda",
            Direction::DaSegnoAlFine => "dal-segno-al-fine",
            Direction::DaSegnoSegno => "dal-double-segno",
            Direction::DaSegnoSegnoAlCoda => "dal-double-segno-al-coda",
            Direction::DaSegnoSegnoAlDoubleCoda => "dal-double-segno-al-double-coda",
            Direction::DaSegnoSegnoAlFine => "dal-double-segno-al-fine",
            Direction::DaCoda => "da-coda",
            Direction::DaDoubleCoda => "da-double-coda",
        }
    }

    pub fn parse(s: &str) -> Option<Direction> {
        let s = s.trim().to_lowercase().replace([' ', '_'], "-");
        Direction::ALL.into_iter().find(|d| d.name() == s)
    }

    /// Return target (None for the beginning) and optional instruction after the jump.
    pub fn return_jump(self) -> Option<(Option<Self>, Option<Self>)> {
        use Direction::*;
        let to = match self {
            DaCapo | DaCapoAlCoda | DaCapoAlDoubleCoda | DaCapoAlFine => None,
            DaSegno | DaSegnoAlCoda | DaSegnoAlDoubleCoda | DaSegnoAlFine => Some(Segno),
            DaSegnoSegno | DaSegnoSegnoAlCoda | DaSegnoSegnoAlDoubleCoda | DaSegnoSegnoAlFine => {
                Some(SegnoSegno)
            }
            _ => return None,
        };
        let until = match self {
            DaCapoAlCoda | DaSegnoAlCoda | DaSegnoSegnoAlCoda => Some(Coda),
            DaCapoAlDoubleCoda | DaSegnoAlDoubleCoda | DaSegnoSegnoAlDoubleCoda => Some(DoubleCoda),
            DaCapoAlFine | DaSegnoAlFine | DaSegnoSegnoAlFine => Some(Fine),
            _ => None,
        };
        Some((to, until))
    }

    /// The text printed over the bar, e.g. "D.C. al Coda".
    pub fn label(self) -> &'static str {
        match self {
            Direction::Coda => "Coda",
            Direction::DoubleCoda => "Coda Coda",
            Direction::Segno => "Segno",
            Direction::SegnoSegno => "Segno Segno",
            Direction::Fine => "Fine",
            Direction::DaCapo => "D.C.",
            Direction::DaCapoAlCoda => "D.C. al Coda",
            Direction::DaCapoAlDoubleCoda => "D.C. al Double Coda",
            Direction::DaCapoAlFine => "D.C. al Fine",
            Direction::DaSegno => "D.S.",
            Direction::DaSegnoAlCoda => "D.S. al Coda",
            Direction::DaSegnoAlDoubleCoda => "D.S. al Double Coda",
            Direction::DaSegnoAlFine => "D.S. al Fine",
            Direction::DaSegnoSegno => "D.S.S.",
            Direction::DaSegnoSegnoAlCoda => "D.S.S. al Coda",
            Direction::DaSegnoSegnoAlDoubleCoda => "D.S.S. al Double Coda",
            Direction::DaSegnoSegnoAlFine => "D.S.S. al Fine",
            Direction::DaCoda => "To Coda",
            Direction::DaDoubleCoda => "To Double Coda",
        }
    }
}

/// Bar properties shared by all tracks.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MasterBar {
    pub time_signature: TimeSignature,
    pub key_signature: KeySignature,
    pub repeat_start: bool,
    /// Total number of plays when this bar closes a repeat (2 = play twice).
    pub repeat_end: Option<u8>,
    /// Bit mask of alternate endings this bar belongs to (bit 0 = 1st ending).
    pub alternate_endings: u8,
    pub marker: Option<Marker>,
    pub directions: Vec<Direction>,
    pub triplet_feel: TripletFeel,
    pub double_bar: bool,
    /// Tempo changes within this bar, ordered by tick.
    pub tempo_changes: Vec<TempoChange>,
    /// Holds are shared by all parts at a written offset, including rests.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fermatas: Vec<Fermata>,
    /// Free time: the bar lasts as long as its contents, regardless of time signature.
    pub free_time: bool,
    /// Silence after a free-time bar's contents, in ticks: the breath at a chant division.
    #[serde(default, skip_serializing_if = "crate::chant::is_zero")]
    pub pause: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FermataKind {
    Short,
    Medium,
    Long,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Fermata {
    pub tick: u32,
    pub kind: FermataKind,
    pub length: f64,
}

/// A tempo change at a tick offset within a bar.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TempoChange {
    pub tick: u32,
    /// Quarter notes per minute.
    pub bpm: f64,
}

impl MasterBar {
    /// Empty free-time bars and pickups retain a full measure until the first beat.
    pub fn flexible_ticks(&self, longest: u32) -> u32 {
        if longest == 0 {
            self.ticks()
        } else {
            longest + self.pause
        }
    }

    /// Does the written note starting at tick share a beam with its predecessor?
    pub fn joins_beam(&self, left: &Beat, right: &Beat, tick: u32) -> bool {
        if right.beam == BeamMode::Break || !left.beamable() || !right.beamable() {
            return false;
        }
        if matches!(right.beam, BeamMode::Force | BeamMode::BreakSecondary) {
            return true;
        }
        let ts = self.time_signature;
        let unit = if ts.denominator == 8 && ts.numerator.is_multiple_of(3) {
            1440
        } else if ts.denominator == 2 {
            1920
        } else {
            960
        };
        tick.saturating_sub(left.ticks()) / unit == (tick + right.ticks()).saturating_sub(1) / unit
    }

    pub fn ticks(&self) -> u32 {
        self.time_signature.bar_ticks()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackKind {
    #[default]
    Fretted,
    Drums,
    Pitched,
    Chant,
}

/// Clef of a standard staff, when the source file names one (otherwise chosen from the range).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StaffClef {
    Treble,
    Bass,
    /// Treble clef sounding an octave lower than written (guitar notation).
    Treble8vb,
    /// Bass clef sounding an octave lower than written (bass guitar notation).
    Bass8vb,
}

impl StaffClef {
    pub fn is_bass(self) -> bool {
        matches!(self, StaffClef::Bass | StaffClef::Bass8vb)
    }

    /// Whether the music sounds an octave below where it is written.
    pub fn octave_down(self) -> bool {
        matches!(self, StaffClef::Treble8vb | StaffClef::Bass8vb)
    }

    pub fn new(bass: bool, octave_down: bool) -> Self {
        match (bass, octave_down) {
            (false, false) => StaffClef::Treble,
            (true, false) => StaffClef::Bass,
            (false, true) => StaffClef::Treble8vb,
            (true, true) => StaffClef::Bass8vb,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MidiSettings {
    pub program: u8,
    pub channel: u8,
    pub effect_channel: u8,
    pub bank: u8,
    /// 0..=127
    pub volume: u8,
    /// 0..=127, 64 = centre
    pub pan: u8,
}

impl Default for MidiSettings {
    fn default() -> Self {
        Self {
            program: 25,
            channel: 0,
            effect_channel: 1,
            bank: 0,
            volume: 100,
            pan: 64,
        }
    }
}

/// Nine bipolar controls in panel order, -1000..=1000 with 0 at noon.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Equalizer {
    pub enabled: bool,
    pub knobs: [i16; 9],
}

impl Equalizer {
    pub fn value(self, knob: usize) -> f32 {
        let x = f32::from(self.knobs[knob].clamp(-1000, 1000)) / 1000.;
        match knob {
            2 => 250. * (2. * x).exp2(),
            3 => (2. * x).exp2(),
            5 => 1000. * (2. * x).exp2(),
            7 => 4000. * (1.5 * x).exp2(),
            _ => 12. * x,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayingStyle {
    #[default]
    Pick,
    Fingers,
    Picking,
    BassSlap,
    /// Preserve a source application's unknown playing style on save.
    Other(String),
}

/// GPIF counts the partial fret from the full capo. Bit zero is TAB string one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartialCapo {
    pub fret: u8,
    pub strings: u16,
}

impl PartialCapo {
    pub fn open(self, string: usize) -> u8 {
        if string < 16 && self.strings & (1 << string) != 0 {
            self.fret
        } else {
            0
        }
    }

    // Only the open string changes pitch. Fretted TAB positions still count from the full capo.
    pub fn sounding(self, string: usize, fret: u8) -> u8 {
        if fret == 0 { self.open(string) } else { fret }
    }

    pub fn tab(self, string: usize, fret: u8) -> Option<u8> {
        let open = self.open(string);
        (fret >= open).then_some(if fret == open { 0 } else { fret })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Track {
    #[serde(default, skip_serializing_if = "Automation::is_empty")]
    pub automation: Automation,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub short_name: String,
    pub kind: TrackKind,
    /// Open-string MIDI pitches, index 0 = highest-sounding string (string 1 in tab).
    pub strings: Vec<u8>,
    pub fret_count: u8,
    pub capo: u8,
    #[serde(default)]
    pub partial: PartialCapo,
    pub midi: MidiSettings,
    #[serde(default)]
    pub equalizer: Equalizer,
    #[serde(default)]
    pub playing_style: PlayingStyle,
    #[serde(default)]
    pub piano_mode: bool,
    #[serde(default)]
    pub auto_let_ring: bool,
    #[serde(default)]
    pub auto_brush: bool,
    /// Metrical emphasis, from off (0) to very strong (5).
    #[serde(default)]
    pub auto_accentuation: u8,
    /// Additional damping for palm-muted notes, in percent.
    #[serde(default)]
    pub palm_intensity: u8,
    pub color: Color,
    /// Colour chosen in cecilia for the tracks panel (otherwise the theme gives one). Kept apart
    /// from `color`, which files set to a default nobody chose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_color: Option<Color>,
    pub mute: bool,
    pub solo: bool,
    /// One bar per master bar. On a chant track these hold the transcription of `chant`.
    pub bars: Vec<Bar>,
    /// A further staff of the part begun by the previous track, as files store multi-staff
    /// instruments (a piano's left hand). Only readers and writers see such tracks: they are
    /// merged into one track after reading ([`Score::merge_staves`]) and split again for
    /// writing ([`Score::split_grand`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub extra_staff: bool,
    /// Clef of the standard staff when the source file sets one that differs from the default
    /// ([`Track::staff_clef`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clef: Option<StaffClef>,
    /// Chant notation (chant tracks only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chant: Option<Box<crate::chant::Chant>>,
    /// The staves showing the track's notes, top first; empty means the default
    /// ([`Track::default_staves`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub staves: Vec<Staff>,
    /// Lyrics attached to the staves, by staff position (shorter than `staves` means none for
    /// the rest). Without any attached lyrics a track shows its own below its top staff.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub staff_lyrics: Vec<Option<StaffLyrics>>,
    /// The track's lyrics as lyrics text ([`crate::gabcplus`]): the source of the syllables
    /// on its beats, which are laid out from it again after every edit.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub lyrics_text: String,
    pub extras: Extras,
}

/// A staff showing a track's notes; a track has one or more, top first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Staff {
    /// Standard notation.
    Standard(Clef),
    /// Tablature (with a rhythm row below it depending on the `ui.tab_rhythm` option).
    Tab,
    /// Rhythm slashes.
    Slash,
    /// Numbered musical notation.
    Jianpu,
}

/// Whether a tab shows a rhythm row (the `ui.tab_rhythm` option).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TabRhythm {
    /// Only when the track has no standard or slash staff to show the rhythm.
    #[default]
    Auto,
    On,
    Off,
}

impl TabRhythm {
    /// As typed in the option: `auto`, `on` or `off` (anything else is `auto`).
    pub fn parse(s: &str) -> TabRhythm {
        match s {
            "on" => TabRhythm::On,
            "off" => TabRhythm::Off,
            _ => TabRhythm::Auto,
        }
    }

    /// Whether the tab staves of `track` show the rhythm row.
    pub fn shows(self, track: &Track) -> bool {
        match self {
            TabRhythm::On => true,
            TabRhythm::Off => false,
            TabRhythm::Auto => !track.has_notation_staff(),
        }
    }
}

/// The kind of notation a staff holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Notation {
    Standard,
    Tab,
    Slash,
    Jianpu,
}

impl Notation {
    /// Every notation, as typed after `:notation`.
    pub const NAMES: [&str; 4] = ["standard", "tab", "slash", "jianpu"];
}

/// Lyrics shown with a staff: those of any track (the staff's own by default), aligned with the
/// beats of the staff, above or below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffLyrics {
    /// Track the lyrics come from; `None` is the staff's own track.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<usize>,
    /// Above the staff rather than below it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub above: bool,
}

/// Clef of a standard staff. Fretted tracks read an octave above their sound (the small 8
/// under the clef).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Clef {
    Treble,
    Bass,
    /// The percussion clef of drum staves: lines carry no pitch.
    Neutral,
    /// Treble and bass staves joined by a brace: notes from `split` (a MIDI pitch) up on the
    /// treble staff, lower ones on the bass staff.
    Grand {
        split: u8,
    },
}

/// Default split of a grand staff: C3 (MIDI 48).
pub const GRAND_SPLIT: u8 = 48;

impl Clef {
    /// Parses `treble`, `bass`, `neutral` or `grand [split note]`.
    pub fn parse(s: &str) -> Result<Clef, String> {
        let words: Vec<&str> = s.split_whitespace().collect();
        Ok(match words.as_slice() {
            ["treble"] => Clef::Treble,
            ["bass"] => Clef::Bass,
            ["neutral"] => Clef::Neutral,
            ["grand"] => Clef::Grand { split: GRAND_SPLIT },
            ["grand", note] => Clef::Grand {
                split: parse_pitch(note)
                    .ok_or_else(|| format!("'{note}' is not a note (e.g. C4, F#3)"))?,
            },
            _ => {
                return Err(format!(
                    "'{s}' is not a clef (treble, bass, grand [split], neutral)"
                ));
            }
        })
    }

    pub fn name(self) -> String {
        match self {
            Clef::Treble => "treble".into(),
            Clef::Bass => "bass".into(),
            Clef::Neutral => "neutral".into(),
            Clef::Grand { split } if split == GRAND_SPLIT => "grand".into(),
            Clef::Grand { split } => format!("grand {}", pitch_name(split)),
        }
    }
}

/// Scientific pitch name of a MIDI pitch (middle C = C4), with sharps.
pub fn pitch_name(midi: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!("{}{}", NAMES[midi as usize % 12], midi as i32 / 12 - 1)
}

/// MIDI pitch of a note name such as `C4`, `F#3`, `Bb2` (middle C = C4), or a number.
pub fn parse_pitch(s: &str) -> Option<u8> {
    if let Ok(n) = s.parse::<u8>() {
        return (n <= 127).then_some(n);
    }
    let mut chars = s.chars();
    let step = match chars.next()?.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest: String = chars.collect();
    let (alter, octave) = match rest.chars().next() {
        Some('#') => (1, &rest[1..]),
        Some('b') => (-1, &rest[1..]),
        _ => (0, rest.as_str()),
    };
    let octave: i32 = octave.parse().ok()?;
    u8::try_from((octave + 1) * 12 + step + alter).ok()
}

impl Staff {
    pub const KINDS: [&str; 4] = Notation::NAMES;

    /// Parses `standard [clef]` (`std` too; the clef of a plain `standard` is `clef`), `tab` or
    /// `slash` or `jianpu`. The clef is as [`Clef::parse`] reads it: `standard grand C4`.
    pub fn parse(s: &str, clef: Clef) -> Result<Staff, String> {
        let words: Vec<&str> = s.split_whitespace().collect();
        Ok(match words.as_slice() {
            ["standard" | "std"] => Staff::Standard(clef),
            ["standard" | "std", rest @ ..] => Staff::Standard(Clef::parse(&rest.join(" "))?),
            ["tab"] => Staff::Tab,
            ["slash"] => Staff::Slash,
            ["jianpu"] => Staff::Jianpu,
            _ => {
                return Err(format!(
                    "'{s}' is not a staff (standard [clef], tab, slash, jianpu)"
                ));
            }
        })
    }

    /// Parses several staves in order, e.g. `standard tab standard grand C4 slash`: a staff kind
    /// starts the next one, any other word belongs to the staff before it (its clef).
    pub fn parse_list(s: &str, clef: Clef) -> Result<Vec<Staff>, String> {
        let starts = |w: &str| Staff::KINDS.contains(&w) || w == "std";
        let mut specs: Vec<Vec<&str>> = Vec::new();
        for w in s.split_whitespace() {
            match specs.last_mut() {
                Some(last) if !starts(w) => last.push(w),
                _ => specs.push(vec![w]),
            }
        }
        specs
            .iter()
            .map(|words| Staff::parse(&words.join(" "), clef))
            .collect()
    }

    pub fn name(self) -> String {
        match self {
            Staff::Standard(c) => c.name(),
            Staff::Tab => "tab".into(),
            Staff::Slash => "slash".into(),
            Staff::Jianpu => "jianpu".into(),
        }
    }

    pub fn notation(self) -> Notation {
        match self {
            Staff::Standard(_) => Notation::Standard,
            Staff::Tab => Notation::Tab,
            Staff::Slash => Notation::Slash,
            Staff::Jianpu => Notation::Jianpu,
        }
    }

    pub fn is_tab(self) -> bool {
        self == Staff::Tab
    }
}

/// Chant signs kept with a note, for the chant view built from an ordinary track.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ChantMarks {
    /// Punctum inclinatum (diamond).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inclinatum: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub initio_debilis: bool,
    /// The note begins a new neume.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub neume_start: bool,
    /// The note was entered as a plain punctum (Enter): it is its own neume while the track
    /// has no lyrics; once syllables exist they decide the neumes instead.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub punctum: bool,
    /// GABC modifiers (`v` `s` `o` `q` `w` `~` `.` `_` `'` …), in written order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mods: Vec<String>,
}

impl Track {
    pub fn tuning_notes(&self) -> Option<String> {
        const NAMES: [&str; 12] = [
            "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
        ];
        if self.kind != TrackKind::Fretted || self.strings.is_empty() {
            return None;
        }
        let notes: Vec<&str> = self
            .strings
            .iter()
            .rev()
            .map(|&p| NAMES[p as usize % 12])
            .collect();
        Some(notes.join(" "))
    }

    pub fn tuning_heading(&self) -> Option<String> {
        self.tuning_notes().map(|notes| {
            if self.strings == [64, 59, 55, 50, 45, 40] {
                "Standard tuning".into()
            } else {
                format!("Tuning: {notes}")
            }
        })
    }

    fn partial_strings(&self) -> Option<String> {
        if self.partial.fret == 0 || self.partial.strings == 0 {
            return None;
        }
        let strings = (0..self.strings.len())
            .filter(|&i| self.partial.open(i) > 0)
            .map(|i| (i + 1).to_string())
            .collect::<Vec<_>>()
            .join(", ");
        (!strings.is_empty()).then_some(strings)
    }

    pub fn capo_label(&self) -> Option<String> {
        if self.kind != TrackKind::Fretted {
            return None;
        }
        let mut text = String::new();
        if self.capo > 0 {
            text = format!("Capo. fret {}", self.capo);
        }
        if let Some(strings) = self.partial_strings() {
            text.push_str(if text.is_empty() {
                "Partial capo"
            } else {
                ", partial capo"
            });
            text.push_str(&format!(
                ". fret {} on strings {strings}",
                self.capo.saturating_add(self.partial.fret)
            ));
        }
        (!text.is_empty()).then_some(text)
    }

    /// Low string first, including both capo settings for track summaries.
    pub fn tuning_text(&self) -> Option<String> {
        let mut s = format!("Tuning: {}", self.tuning_notes()?);
        if self.capo > 0 {
            s.push_str(&format!(", capo {}", self.capo));
        }
        if let Some(strings) = self.partial_strings() {
            s.push_str(&format!(
                ", partial capo {} ({strings})",
                self.capo.saturating_add(self.partial.fret)
            ));
        }
        Some(s)
    }

    /// Rests and editor placeholders do not reset the current voice's dynamic.
    pub fn previous_velocity(&self, bar: usize, voice: usize, beat: usize) -> Option<u8> {
        self.bars
            .iter()
            .enumerate()
            .take(bar + 1)
            .rev()
            .filter_map(|(i, b)| {
                let beats = &b.voices.get(voice)?.beats;
                let end = if i == bar {
                    beat.min(beats.len())
                } else {
                    beats.len()
                };
                beats[..end]
                    .iter()
                    .rev()
                    .find(|b| !b.notes.is_empty())
                    .map(Beat::dynamic_velocity)
            })
            .next()
    }

    /// TAB frets start at the capo. A missing neck length defaults to 24 physical frets.
    pub fn available_frets(&self) -> u8 {
        let neck = if self.fret_count == 0 {
            24
        } else {
            self.fret_count
        };
        neck.saturating_sub(self.capo)
    }

    /// Sounding MIDI pitch of a note.
    pub fn pitch_of(&self, note: &Note) -> u8 {
        if self.kind != TrackKind::Fretted {
            return note.fret.min(127);
        }
        let open = self.strings.get(note.string as usize).copied().unwrap_or(0) as u32;
        let fret = self.partial.sounding(note.string as usize, note.fret);
        (open + self.capo as u32 + fret as u32).min(127) as u8
    }

    /// Clef of the standard staff: the one from the source file, else for fretted instruments
    /// the octave-down treble clef, or bass clef when the highest string is low (bass
    /// guitars); for other parts treble or bass by how low their notes are.
    /// The staves shown when none were chosen: chant as chant; fretted tracks as standard
    /// notation over tab; others as standard notation in the clef that suits their range.
    pub fn default_staves(&self) -> Vec<Staff> {
        if self.kind == TrackKind::Drums {
            return vec![Staff::Standard(Clef::Neutral)];
        }
        let clef = if self.staff_clef().is_bass() {
            Clef::Bass
        } else {
            Clef::Treble
        };
        if self.kind == TrackKind::Fretted && !self.strings.is_empty() {
            vec![Staff::Standard(clef), Staff::Tab]
        } else {
            vec![Staff::Standard(clef)]
        }
    }

    /// Whether the track has a non-tab staff: a tab then leaves the rhythm to it
    /// (`ui.tab_rhythm = auto`).
    pub fn has_notation_staff(&self) -> bool {
        self.staves().iter().any(|s| !s.is_tab())
    }

    /// The track's staves, top first (never empty).
    pub fn staves(&self) -> Vec<Staff> {
        if self.staves.is_empty() {
            self.default_staves()
        } else {
            self.staves.clone()
        }
    }

    /// The staves, made explicit so they can be changed.
    pub fn staves_mut(&mut self) -> &mut Vec<Staff> {
        if self.staves.is_empty() {
            self.staves = self.default_staves();
        }
        &mut self.staves
    }

    /// The lyrics attached to staff `i`.
    pub fn staff_lyrics_of(&self, i: usize) -> Option<StaffLyrics> {
        self.staff_lyrics.get(i).copied().flatten()
    }

    /// Attaches lyrics to staff `i` (or detaches them).
    pub fn set_staff_lyrics(&mut self, i: usize, lyrics: Option<StaffLyrics>) {
        if self.staff_lyrics.len() <= i {
            self.staff_lyrics.resize(i + 1, None);
        }
        self.staff_lyrics[i] = lyrics;
        while self.staff_lyrics.last() == Some(&None) {
            self.staff_lyrics.pop();
        }
    }

    /// Whether any staff of the track has lyrics attached.
    pub fn has_attached_lyrics(&self) -> bool {
        self.staff_lyrics.iter().any(Option::is_some)
    }

    /// Removes staff `i` and its lyrics attachment.
    pub fn remove_staff(&mut self, i: usize) {
        self.staves_mut().remove(i);
        if i < self.staff_lyrics.len() {
            self.staff_lyrics.remove(i);
        }
        while self.staff_lyrics.last() == Some(&None) {
            self.staff_lyrics.pop();
        }
    }

    /// Moves staff `from` to position `to`, taking its lyrics attachment along.
    pub fn move_staff(&mut self, from: usize, to: usize) {
        let lyrics = self.staff_lyrics_of(from);
        let n = self.staves_mut().len();
        let mut attached: Vec<Option<StaffLyrics>> =
            (0..n).map(|k| self.staff_lyrics_of(k)).collect();
        let staff = self.staves_mut().remove(from);
        attached.remove(from);
        self.staves_mut().insert(to, staff);
        attached.insert(to, lyrics);
        self.staff_lyrics = attached;
        while self.staff_lyrics.last() == Some(&None) {
            self.staff_lyrics.pop();
        }
    }

    /// The clef a standard staff with `clef` shows (one half of a grand staff for `bass`).
    pub fn written_clef(&self, clef: Clef, bass: bool) -> StaffClef {
        let octave_down = self.staff_clef().octave_down();
        let bass = match clef {
            Clef::Treble | Clef::Neutral => false,
            Clef::Bass => true,
            Clef::Grand { .. } => bass,
        };
        StaffClef::new(bass, octave_down)
    }

    pub fn staff_clef(&self) -> StaffClef {
        if let Some(c) = self.clef {
            return c;
        }
        if self.kind == TrackKind::Fretted {
            // A 7-string guitar's low B is lower than a bass's top string is high.
            let top = self.strings.iter().copied().max().unwrap_or(64);
            return StaffClef::new(top < 52, true);
        }
        let pitches: Vec<u32> = self
            .bars
            .iter()
            .flat_map(|b| &b.voices)
            .flat_map(|v| &v.beats)
            .flat_map(|b| &b.notes)
            .map(|n| n.fret as u32)
            .collect();
        let avg = pitches.iter().sum::<u32>() / pitches.len().max(1) as u32;
        if !pitches.is_empty() && avg < 55 {
            StaffClef::Bass
        } else {
            StaffClef::Treble
        }
    }

    pub fn is_percussion(&self) -> bool {
        self.kind == TrackKind::Drums
    }
}

/// A track-wide GPIF event. Keeping its bar fraction also preserves off-beat releases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PedalMark {
    pub position: u32,
    pub down: bool,
    pub visible: bool,
}

impl PedalMark {
    pub fn position(tick: u32, length: u32) -> u32 {
        (f64::from(tick.min(length)) * f64::from(MixPoint::UNIT) / f64::from(length.max(1))).round()
            as u32
    }

    pub fn tick(self, length: u32) -> u32 {
        (f64::from(self.position) * f64::from(length) / f64::from(MixPoint::UNIT)).round() as u32
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Bar {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clef: Option<BarClef>,
    pub voices: Vec<Voice>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pedal: Vec<PedalMark>,
    /// The bar repeats the one or two bars before it and is shown as a repeat sign (its
    /// notes are kept, so playback and other formats still have them). Editing the bar's
    /// notes clears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub simile: Option<Simile>,
}

/// Clef codes follow GPIF order G2, F4, C3, C4. Octaves are relative to the instrument.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BarClef {
    pub shape: u8,
    pub octave: i8,
}
impl BarClef {
    pub fn bottom(self) -> i32 {
        match self.shape {
            1 => 18,
            2 => 24,
            3 => 22,
            _ => 30,
        }
    }
}

impl Track {
    pub fn bar_clef(&self, bar: usize) -> BarClef {
        self.bars
            .iter()
            .take(bar.saturating_add(1))
            .rev()
            .find_map(|b| b.clef)
            .unwrap_or(BarClef {
                shape: u8::from(self.staff_clef().is_bass()),
                octave: 0,
            })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScaleDiagram {
    pub title: String,
    pub strings: u8,
    pub frets: u8,
    pub first: u8,
    pub vertical: bool,
    pub markers: bool,
    pub points: Vec<ScalePoint>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScalePoint {
    pub string: u8,
    pub fret: u8,
    pub style: u8,
    pub label: String,
}
impl ScaleDiagram {
    pub fn valid(&self) -> bool {
        (1..=12).contains(&self.strings)
            && (1..=24).contains(&self.frets)
            && (1..=36).contains(&self.first)
            && self.title.len() <= 256
            && self.points.len() <= 300
            && self.points.iter().all(|p| {
                p.string < self.strings
                    && p.fret <= self.frets
                    && p.style <= 2
                    && p.label.len() <= 24
            })
    }
}
pub const RASGUEADOS: [&str; 18] = [
    "ii_1", "mi_1", "mii_1", "mii_2", "pmp_1", "pmp_2", "pei_1", "pei_2", "pai_1", "pai_2",
    "ami_1", "ami_2", "ppp_1", "amii_1", "amip_1", "eami_1", "eamii_1", "peami_1",
];

/// A bar repeat sign (simile mark).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Simile {
    /// Repeat the previous bar (`%`).
    OneBar,
    /// First of two bars repeating the two before them (the sign is drawn over it).
    TwoBarsFirst,
    /// Second of two bars repeating the two before them.
    TwoBarsSecond,
}

/// Voices a track's bar can hold (Guitar Pro files store two or four of them).
pub const MAX_VOICES: usize = 4;

/// Rests that add up to `ticks`: the longest plain or dotted values that fit, longest first
/// (a bar of 4/4 is one whole rest, 6/8 a dotted half, 5/4 a whole and a quarter).
pub fn rest_beats(ticks: u32) -> Vec<Beat> {
    let mut left = ticks;
    let mut out = Vec::new();
    while left > 0 {
        let fit = DurationValue::ALL
            .into_iter()
            .flat_map(|value| {
                (0..=2u8).map(move |dots| Duration {
                    value,
                    dots,
                    tuplet: None,
                })
            })
            .filter(|d| d.ticks() <= left)
            .max_by_key(Duration::ticks);
        let Some(d) = fit else { break };
        left -= d.ticks();
        out.push(Beat::rest(d));
    }
    out
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Voice {
    pub beats: Vec<Beat>,
}

impl Voice {
    /// Ticks the voice's beats add up to.
    pub fn ticks(&self) -> u32 {
        self.beats.iter().map(Beat::ticks).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.beats.iter().all(|b| b.empty)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Beat {
    /// Stable id for audio sync (`AudioSync::beat_points`), unique in the score once
    /// [`Score::assign_beat_ids`] has run; 0: none yet. It stays with the beat as it moves.
    #[serde(default, skip_serializing_if = "is_default")]
    pub id: u32,
    pub duration: Duration,
    /// An empty beat occupies no time (placeholder in an unused voice).
    pub empty: bool,
    pub notes: Vec<Note>,
    pub text: Option<String>,
    /// Display elapsed time at the first performed occurrence of this beat.
    #[serde(default, skip_serializing_if = "is_default")]
    pub show_timer: bool,
    pub chord: Option<Chord>,
    pub effects: BeatEffects,
    /// Lyric syllables, one per lyric line (empty strings for lines without a syllable here).
    pub lyrics: Vec<String>,
    /// A chant division after this beat (`,` `;` `:` `::`), for chant staves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chant_division: Option<String>,
    /// How the beat is beamed to its neighbours (automatic by default).
    #[serde(default, skip_serializing_if = "is_default")]
    pub beam: BeamMode,
    /// Stem direction (automatic by default).
    #[serde(default, skip_serializing_if = "is_default")]
    pub stem: StemDir,
    /// Reverse the automatic direction, even when a later pitch edit changes it.
    #[serde(default, skip_serializing_if = "is_default")]
    pub invert_stem: bool,
    /// The beat's dynamic as a MIDI velocity (`ppp` 15 … `fff` 127), which all its notes
    /// play at; none: the velocity of its first note (forte by default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamic: Option<u8>,
}

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// A beat's beaming override.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BeamMode {
    #[default]
    Auto,
    /// Beamed to the previous beat even across a beat or beam-group boundary.
    Force,
    /// Starts a new beam group.
    Break,
    /// Keeps the primary beam to the previous beat but starts new secondary beams.
    BreakSecondary,
}

/// A beat's stem direction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StemDir {
    #[default]
    Auto,
    Up,
    Down,
}

impl Beat {
    pub fn beamable(&self) -> bool {
        !self.empty && !self.notes.is_empty() && self.duration.value.denominator() >= 8
    }

    /// The velocity the beat plays at: its dynamic, else its first note's.
    pub fn dynamic_velocity(&self) -> u8 {
        self.dynamic
            .or_else(|| self.notes.first().map(|n| n.velocity))
            .unwrap_or(DEFAULT_VELOCITY)
    }

    /// Sets the beat's dynamic; its notes follow (files keep a velocity per note).
    pub fn set_dynamic(&mut self, velocity: u8) {
        self.dynamic = Some(velocity);
        for n in &mut self.notes {
            n.velocity = velocity;
        }
    }

    pub fn rest(duration: Duration) -> Self {
        Self {
            duration,
            ..Self::default()
        }
    }

    /// A body strike may have a rest in the pitched voice but still occupies the track.
    pub fn has_event(&self) -> bool {
        !self.notes.is_empty() || self.effects.golpe.is_some() || self.effects.dead_slapped
    }

    pub fn is_rest(&self) -> bool {
        !self.empty && self.notes.is_empty()
    }

    /// Ticks this beat advances the voice by.
    pub fn ticks(&self) -> u32 {
        if self.empty {
            0
        } else if let Some(ticks) = self.effects.tick_override {
            ticks
        } else if self.effects.grace.is_some() {
            0
        } else {
            self.duration.ticks()
        }
    }

    pub fn note_on_string(&self, string: u8) -> Option<&Note> {
        self.notes.iter().find(|n| n.string == string)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StrokeDirection {
    #[default]
    None,
    Up,
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StrokeTiming {
    pub ticks: u32,
    /// 0 finishes on the beat, 100 starts on the beat.
    pub start: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stroke {
    pub direction: StrokeDirection,
    /// Total time over which the strings are struck.
    pub duration: DurationValue,
    /// An arpeggio (a rolled chord, drawn wavy) rather than a brush stroke.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub arpeggio: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Slap {
    #[default]
    None,
    Tap,
    Slap,
    Pop,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ottava {
    #[default]
    None,
    Ottava,
    OttavaBassa,
    Quindicesima,
    QuindicesimaBassa,
}

impl Ottava {
    /// Offset to the written staff pitch. Frets and sounding MIDI pitches stay absolute.
    pub fn written_offset(self) -> i32 {
        match self {
            Self::None => 0,
            Self::Ottava => -12,
            Self::OttavaBassa => 12,
            Self::Quindicesima => -24,
            Self::QuindicesimaBassa => 24,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GracePlacement {
    Before,
    On,
}

/// GP5 can store a hidden or intermediate pedal position independently of tempo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wah {
    pub value: i8,
    pub display: bool,
}
impl Wah {
    pub const OPEN: Self = Self {
        value: 0,
        display: true,
    };
    pub const CLOSED: Self = Self {
        value: 100,
        display: true,
    };
    pub fn visible(self) -> Option<Self> {
        (self.display && self.value >= 0).then_some(if self.value >= 100 {
            Self::CLOSED
        } else {
            Self::OPEN
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Golpe {
    Finger,
    Thumb,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BeatEffects {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub golpe: Option<Golpe>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub dead_slapped: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wah: Option<Wah>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grace: Option<GracePlacement>,
    /// Only set on playback and engraving copies, never in the written score.
    #[serde(skip)]
    pub tick_override: Option<u32>,
    pub vibrato: bool,
    #[serde(default)]
    pub wide_vibrato: bool,
    pub fade_in: bool,
    pub slap: Slap,
    pub stroke: Option<Stroke>,
    /// GPIF can specify intermediate durations and start before the written beat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke_timing: Option<StrokeTiming>,
    pub pick_stroke: StrokeDirection,
    pub rasgueado: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rasgueado_pattern: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub barre: Option<(u8, bool)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<Box<ScaleDiagram>>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub slashed: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub legato: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub bracket: bool,
    pub tremolo_bar: Option<Bend>,
    pub ottava: Ottava,
    /// Crescendo or decrescendo through this beat; consecutive beats form one hairpin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hairpin: Option<Hairpin>,
    /// Fermata (a hold) over the beat.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fermata: bool,
    /// The beat fades out (its volume falls away).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fade_out: bool,
    /// Volume swell: the beat fades in then out.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub volume_swell: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fading {
    In,
    Out,
    Swell,
}

impl BeatEffects {
    // GPIF has one Fadding element. Retain the three flags for serialized scores.
    pub fn fading(&self) -> Option<Fading> {
        if self.fade_in {
            Some(Fading::In)
        } else if self.fade_out {
            Some(Fading::Out)
        } else {
            self.volume_swell.then_some(Fading::Swell)
        }
    }

    pub fn set_fading(&mut self, value: Option<Fading>) {
        self.fade_in = value == Some(Fading::In);
        self.fade_out = value == Some(Fading::Out);
        self.volume_swell = value == Some(Fading::Swell);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hairpin {
    Crescendo,
    Decrescendo,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Barre {
    pub fret: u8,
    pub first_string: u8,
    pub last_string: u8,
}

impl Barre {
    pub fn strings(&self) -> std::ops::RangeInclusive<u8> {
        self.first_string.min(self.last_string)..=self.first_string.max(self.last_string)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct ChordDisplay {
    pub name: bool,
    pub diagram: bool,
    pub fingering: bool,
}

impl Default for ChordDisplay {
    fn default() -> Self {
        Self {
            name: true,
            diagram: true,
            fingering: true,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Chord {
    pub name: String,
    pub first_fret: u8,
    /// Fret per string (index 0 = string 1); `None` = not played.
    pub frets: Vec<Option<u8>>,
    pub barres: Vec<Barre>,
    /// Treble-first string index to left finger, 0 = thumb, 1..=4 = index through pinky.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fingers: BTreeMap<u8, u8>,
    /// Explicitly omitted chord tones in the seven GP slots, starting with the root.
    #[serde(default, skip_serializing_if = "is_default")]
    pub omitted: u8,
    /// Score visibility is independent of the stored fingering and the page layout.
    #[serde(default, skip_serializing_if = "is_default")]
    pub display: ChordDisplay,
}

impl Chord {
    pub fn shows_diagram(&self) -> bool {
        self.display.diagram && !self.frets.is_empty()
    }

    /// A higher stop inside a barre still has its own finger.
    pub fn barre_strings(&self, b: &Barre) -> impl Iterator<Item = u8> + Clone + '_ {
        let fret = b.fret;
        b.strings()
            .filter(move |&s| self.frets.get(usize::from(s)) == Some(&Some(fret)))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Note {
    /// String index, 0 = highest string. For drums this is the drum lane.
    pub string: u8,
    /// Fret on fretted tracks; the MIDI key on drum and other non-fretted tracks.
    pub fret: u8,
    /// Optional explicit drum TAB row, counted from the top. Unset means automatic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drum_row: Option<u8>,
    /// MIDI velocity 1..=127.
    pub velocity: u8,
    pub tie: bool,
    pub dead: bool,
    pub ghost: bool,
    pub accent: Accent,
    pub effects: NoteEffects,
    /// Playback length as a fraction of the written duration (1.0 = full).
    pub duration_percent: f32,
    /// Chant signs kept with the note for `:modern-to-chant`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chant: Option<Box<ChantMarks>>,
    /// Written alteration (-2 double flat … 2 double sharp) the staff spells the note with,
    /// where the key would spell it otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alter: Option<i8>,
}

impl Note {
    pub fn new(string: u8, fret: u8) -> Self {
        Self {
            string,
            fret,
            velocity: DEFAULT_VELOCITY,
            duration_percent: 1.0,
            ..Self::default()
        }
    }
}

pub const DEFAULT_VELOCITY: u8 = 95;

/// Dynamic marking for a velocity, in Guitar Pro's upper-case names ("PPP" to "FFF").
pub fn dynamic_name(velocity: u8) -> &'static str {
    match velocity {
        0..=22 => "PPP",
        23..=38 => "PP",
        39..=54 => "P",
        55..=70 => "MP",
        71..=86 => "MF",
        87..=102 => "F",
        103..=118 => "FF",
        _ => "FFF",
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Accent {
    #[default]
    None,
    Normal,
    Heavy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SlideKind {
    Shift,
    Legato,
    OutDown,
    OutUp,
    IntoFromBelow,
    IntoFromAbove,
    PickScrapeDown,
    PickScrapeUp,
}

impl SlideKind {
    pub fn is_scrape(&self) -> bool {
        matches!(self, Self::PickScrapeUp | Self::PickScrapeDown)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Harmonic {
    Natural,
    /// Artificial harmonic sounding `semitones` above the fretted note.
    Artificial {
        semitones: u8,
    },
    Tapped {
        fret: u8,
    },
    Pinch,
    Semi,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BendPoint {
    /// Position along the note, 0..=60.
    pub position: u8,
    /// Pitch offset in quarter tones (4 = whole tone).
    pub value: i16,
    pub vibrato: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bend {
    pub points: Vec<BendPoint>,
}

/// GP5 distinguishes bridge gestures from single-string bends in the type byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i8)]
pub enum Whammy {
    Dip = 6,
    Dive,
    ReleaseUp,
    InvertedDip,
    Rise,
    ReleaseDown,
}

impl Bend {
    pub const MAX_POSITION: u8 = 60;

    pub fn whammy_shape(&self) -> Whammy {
        use Whammy::*;
        let p = &self.points;
        let Some(first) = p.first() else { return Dip };
        let a = first.value;
        let z = p.last().unwrap().value;
        if p.iter().any(|q| q.value < a.min(z)) {
            Dip
        } else if p.iter().any(|q| q.value > a.max(z)) {
            InvertedDip
        } else if a < 0 && z >= a {
            ReleaseUp
        } else if a > 0 && z <= a {
            ReleaseDown
        } else if z < 0 {
            Dive
        } else {
            Rise
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GraceTransition {
    #[default]
    None,
    Slide,
    Bend,
    Hammer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grace {
    pub fret: u8,
    pub velocity: u8,
    pub duration: DurationValue,
    pub dead: bool,
    pub on_beat: bool,
    pub transition: GraceTransition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trill {
    pub fret: u8,
    pub speed: DurationValue,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NoteEffects {
    #[serde(default, skip_serializing_if = "is_default")]
    pub show_string: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub ornament: u8,
    pub bend: Option<Bend>,
    pub slides: Vec<SlideKind>,
    pub hammer_pull: bool,
    pub let_ring: bool,
    pub palm_mute: bool,
    pub staccato: bool,
    pub vibrato: bool,
    #[serde(default)]
    pub wide_vibrato: bool,
    pub harmonic: Option<Harmonic>,
    pub grace: Option<Grace>,
    pub tremolo_picking: Option<DurationValue>,
    pub trill: Option<Trill>,
    pub left_finger: Option<u8>,
    pub right_finger: Option<u8>,
    /// Left-hand tapping (a note sounded by the fretting hand alone).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub left_hand_tap: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricLine {
    /// Zero-based bar where the line starts.
    pub start_bar: u32,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lyrics {
    pub track: Option<usize>,
    pub lines: Vec<LyricLine>,
}

/// How much music a voice holds in a bar, against what the time signature asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarCount {
    pub ticks: u32,
    pub expected: u32,
}

impl BarCount {
    /// Rounding of tuplet durations can leave a few ticks over or under.
    const TOLERANCE: u32 = 4;

    pub fn is_complete(&self) -> bool {
        self.ticks.abs_diff(self.expected) <= Self::TOLERANCE
    }

    /// The count in quarter-note beats as `held/expected`, e.g. `3.0/4.0` or `3.5/3.5`: one
    /// decimal, two when that is not exact (a triplet remainder reads `3.67/4.0`).
    pub fn label(&self) -> String {
        format!("{}/{}", beats_label(self.ticks), beats_label(self.expected))
    }
}

/// Ticks as quarter-note beats: one decimal, or two when one would round.
fn beats_label(ticks: u32) -> String {
    let beats = ticks as f64 / TICKS_PER_QUARTER as f64;
    if (beats * 10.0 - (beats * 10.0).round()).abs() < 0.01 {
        format!("{beats:.1}")
    } else {
        format!("{beats:.2}")
    }
}

impl Score {
    /// Whether this is a chant score: exactly one track, and it is a chant. Every other score is
    /// a modern score (staff tracks only). The app asks this, never the track, to decide how a
    /// score behaves.
    pub fn is_chant(&self) -> bool {
        self.tracks.len() == 1 && self.tracks[0].chant.is_some()
    }

    /// The modern score a chant score converts to: its cached bars as a pitched track (name,
    /// instrument and volume kept, `chant` none), master bars and metadata kept, the syllables
    /// turned into lyrics text on the beats. The audio stays in place (the bar sync points derived from
    /// the note points become the score's own, the note points go). None
    /// when the score has no chant track; other tracks of a mixed score are kept.
    pub fn chant_to_modern(&self) -> Option<Score> {
        if self.tracks.iter().all(|t| t.chant.is_none()) {
            return None;
        }
        let mut out = self.clone();
        // The audio stays in place: the bar points derived from the note points become the
        // modern score's own.
        out.refresh_chant_sync();
        if let Some(a) = out.audio.as_mut() {
            a.chant_points.clear();
        }
        for t in 0..out.tracks.len() {
            if out.tracks[t].chant.is_none() {
                continue;
            }
            let text = crate::gabcplus::text_from_beats(&out, t);
            let track = &mut out.tracks[t];
            track.chant = None;
            track.kind = TrackKind::Pitched;
            track.lyrics_text = text;
            // The chant's empty groups and divisions of their own took no time and are not
            // beats of a modern score.
            for v in track.bars.iter_mut().flat_map(|b| &mut b.voices) {
                if v.beats.iter().any(|b| !b.empty) {
                    v.beats.retain(|b| !b.empty);
                }
            }
        }
        Some(out)
    }

    /// Makes the score one kind: a chant track in a score with other tracks is converted in
    /// place ([`Score::chant_to_modern`]), so no score mixes chant and modern tracks, and a score
    /// with several chant tracks has none. True if tracks were converted.
    pub fn one_kind(&mut self) -> bool {
        if self.tracks.len() <= 1 || self.tracks.iter().all(|t| t.chant.is_none()) {
            return false;
        }
        if let Some(modern) = self.chant_to_modern() {
            *self = modern;
        }
        true
    }

    /// Puts every beat's dynamic on all its notes' velocities (for formats that keep a velocity
    /// per note).
    pub fn apply_dynamics(&mut self) {
        for beat in self
            .tracks
            .iter_mut()
            .flat_map(|t| &mut t.bars)
            .flat_map(|b| &mut b.voices)
            .flat_map(|v| &mut v.beats)
        {
            if let Some(v) = beat.dynamic {
                for n in &mut beat.notes {
                    n.velocity = v;
                }
            }
        }
    }

    /// Makes every beat's dynamic its own: the one it has, else its first note's velocity
    /// (forte is the default and stays unset), with all its notes at that velocity. Formats
    /// that only know a velocity per note are read through this.
    pub fn normalize_dynamics(&mut self) {
        for beat in self
            .tracks
            .iter_mut()
            .flat_map(|t| &mut t.bars)
            .flat_map(|b| &mut b.voices)
            .flat_map(|v| &mut v.beats)
        {
            if beat.notes.is_empty() {
                continue;
            }
            let v = beat.dynamic_velocity();
            beat.dynamic = (v != DEFAULT_VELOCITY).then_some(v);
            for n in &mut beat.notes {
                n.velocity = v;
            }
        }
    }

    pub fn variable_length(&self, bar: usize) -> bool {
        self.master_bars[bar].free_time || (bar == 0 && self.anacrusis)
    }

    /// The count of `voice` in `bar` of `track`; `None` for a bar of free time or a pickup
    /// first bar, which have no required length, and for a bar or voice that doesn't exist.
    pub fn bar_count(&self, track: usize, bar: usize, voice: usize) -> Option<BarCount> {
        let mb = self.master_bars.get(bar)?;
        if self.variable_length(bar) {
            return None;
        }
        let v = self.tracks.get(track)?.bars.get(bar)?.voices.get(voice)?;
        Some(BarCount {
            ticks: v.ticks(),
            expected: mb.ticks(),
        })
    }

    /// Whether the barline closing master bar `bar` is drawn dashed. Free-time bars have no
    /// meter, so the barline that closes one (and so also the one between two free-time bars)
    /// is dashed, as in Guitar Pro; the line that closes the preceding normal bar stays solid.
    /// Special lines (repeat end, double bar, the final barline) take priority and stay solid.
    pub fn closing_barline_dashed(&self, bar: usize) -> bool {
        bar + 1 < self.master_bars.len()
            && self
                .master_bars
                .get(bar)
                .is_some_and(|mb| mb.free_time && mb.repeat_end.is_none() && !mb.double_bar)
    }

    /// Whether `bar` of `track` has music that doesn't fill it: some voice with notes or rests
    /// is too short or too long. A bar with nothing in it, free time and a pickup are not
    /// flagged.
    pub fn bar_incomplete(&self, track: usize, bar: usize) -> bool {
        let Some(b) = self.tracks.get(track).and_then(|t| t.bars.get(bar)) else {
            return false;
        };
        (0..b.voices.len()).any(|v| {
            !b.voices[v].is_empty()
                && self
                    .bar_count(track, bar, v)
                    .is_some_and(|c| !c.is_complete())
        })
    }

    /// Played length of a bar: the time signature length, or the length of the longest voice
    /// (and the bar's pause after it) for free-time bars and a pickup first bar.
    pub fn played_ticks(&self, bar: usize) -> u32 {
        let mb = &self.master_bars[bar];
        if !self.variable_length(bar) {
            return mb.ticks();
        }
        self.content_ticks(bar)
    }

    /// Length after enabling free time or a pickup, with one metered bar for empty input.
    pub fn content_ticks(&self, bar: usize) -> u32 {
        let mb = &self.master_bars[bar];
        let content = self
            .tracks
            .iter()
            .filter_map(|t| t.bars.get(bar))
            .flat_map(|b| &b.voices)
            .map(Voice::ticks)
            .max()
            .unwrap_or(0);
        mb.flexible_ticks(content)
    }

    /// Start tick of every master bar (written order, ignoring repeats).
    pub fn bar_starts(&self) -> Vec<u32> {
        let mut t = 0;
        self.master_bars
            .iter()
            .map(|mb| {
                let s = t;
                t += mb.ticks();
                s
            })
            .collect()
    }

    /// The tracks forming the part that `track` belongs to (its staves).
    pub fn part_tracks(&self, track: usize) -> std::ops::Range<usize> {
        let n = self.tracks.len();
        if track >= n {
            return track..track;
        }
        let mut start = track;
        while start > 0 && self.tracks[start].extra_staff {
            start -= 1;
        }
        let mut end = track + 1;
        while end < n && self.tracks[end].extra_staff {
            end += 1;
        }
        start..end
    }

    /// Folds each multi-staff instrument read from a file (a track followed by `extra_staff`
    /// tracks) into one track: the further staves' voices join its bars, and a pitched
    /// instrument is shown on a grand staff.
    pub fn merge_staves(&mut self) {
        let mut t = 0;
        while t < self.tracks.len() {
            let part = self.part_tracks(t);
            if part.len() > 1 {
                let extra: Vec<Track> = self.tracks.drain(part.start + 1..part.end).collect();
                let first = &mut self.tracks[part.start];
                for staff in extra {
                    for (bar, more) in first.bars.iter_mut().zip(staff.bars) {
                        // Placeholder voices (only empty beats) are left out.
                        bar.voices.extend(
                            more.voices
                                .into_iter()
                                .filter(|v| v.beats.iter().any(|b| !b.empty)),
                        );
                    }
                }
                if first.kind == TrackKind::Pitched {
                    first.staves = vec![Staff::Standard(Clef::Grand { split: GRAND_SPLIT })];
                    first.clef = None;
                }
                // Tracks after the merged ones move up.
                let removed = part.len() - 1;
                if let Some(l) = self.lyrics.as_mut() {
                    l.track = l.track.map(|i| match i {
                        i if i >= part.end => i - removed,
                        i if i > part.start => part.start,
                        i => i,
                    });
                }
            }
            t = part.start + 1;
        }
    }

    /// The score as files store it: a track on a grand staff becomes two tracks of one part
    /// (treble, then bass as an `extra_staff`), its notes split at the grand staff's split.
    /// A voice with no notes on one side is left out there.
    pub fn split_grand(&self) -> Score {
        let mut out = self.clone();
        let mut t = 0;
        while t < out.tracks.len() {
            let split = out.tracks[t].staves().iter().find_map(|s| match s {
                Staff::Standard(Clef::Grand { split }) => Some(*split),
                _ => None,
            });
            let Some(split) = split.filter(|_| out.tracks[t].kind != TrackKind::Drums) else {
                t += 1;
                continue;
            };
            let both = out.tracks[t].clone();
            let pitch = |n: &Note| both.pitch_of(n);
            let half = |high: bool| -> Track {
                let mut tr = both.clone();
                let keep = |n: &Note| (pitch(n) >= split) == high;
                // Voices with a note on this side, anywhere in the track.
                let voices = tr.bars.iter().map(|b| b.voices.len()).max().unwrap_or(0);
                let used: Vec<bool> = (0..voices)
                    .map(|v| {
                        tr.bars.iter().any(|b| {
                            b.voices
                                .get(v)
                                .is_some_and(|v| v.beats.iter().flat_map(|b| &b.notes).any(keep))
                        })
                    })
                    .collect();
                for bar in &mut tr.bars {
                    let mut kept: Vec<Voice> = Vec::new();
                    for (v, voice) in std::mem::take(&mut bar.voices).into_iter().enumerate() {
                        if used.get(v) == Some(&true) {
                            let mut voice = voice;
                            for beat in &mut voice.beats {
                                beat.notes.retain(keep);
                                // A beat left without notes here is a rest: no dynamic.
                                if beat.notes.is_empty() {
                                    beat.dynamic = None;
                                }
                            }
                            kept.push(voice);
                        }
                    }
                    if kept.is_empty() {
                        kept.push(Voice {
                            beats: vec![Beat {
                                empty: true,
                                ..Beat::default()
                            }],
                        });
                    }
                    bar.voices = kept;
                }
                tr.clef = Some(StaffClef::new(!high, both.staff_clef().octave_down()));
                tr.staves = vec![Staff::Standard(if high {
                    Clef::Treble
                } else {
                    Clef::Bass
                })];
                tr
            };
            let (upper, mut lower) = (half(true), half(false));
            lower.name = format!("{} (2)", both.name.trim());
            lower.extra_staff = true;
            out.tracks[t] = upper;
            out.tracks.insert(t + 1, lower);
            if let Some(l) = out.lyrics.as_mut() {
                l.track = l.track.map(|i| if i > t { i + 1 } else { i });
            }
            t += 2;
        }
        out
    }

    /// The parts of the score as track ranges, in order.
    pub fn parts(&self) -> Vec<std::ops::Range<usize>> {
        let mut out = Vec::new();
        let mut t = 0;
        while t < self.tracks.len() {
            let r = self.part_tracks(t);
            t = r.end;
            out.push(r);
        }
        out
    }

    pub fn total_ticks(&self) -> u32 {
        self.master_bars.iter().map(MasterBar::ticks).sum()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn staff_kinds_are_standard_tab_and_slash() {
        let c = Clef::Treble;
        assert_eq!(Staff::parse("tab", c), Ok(Staff::Tab));
        assert_eq!(Staff::parse("slash", c), Ok(Staff::Slash));
        assert_eq!(Staff::parse("jianpu", c), Ok(Staff::Jianpu));
        assert_eq!(
            Staff::parse("standard", Clef::Bass),
            Ok(Staff::Standard(Clef::Bass))
        );
        assert_eq!(
            Staff::parse("standard neutral", c),
            Ok(Staff::Standard(Clef::Neutral))
        );
        assert_eq!(
            Staff::parse("std grand G3", c),
            Ok(Staff::Standard(Clef::Grand { split: 55 }))
        );
        for bad in ["tab+", "treble", "bass", "grand", "neutral", "standard tab"] {
            assert!(Staff::parse(bad, c).is_err(), "{bad}");
        }
        assert_eq!(
            Staff::parse_list("standard bass tab standard grand C4 slash", c),
            Ok(vec![
                Staff::Standard(Clef::Bass),
                Staff::Tab,
                Staff::Standard(Clef::Grand { split: 60 }),
                Staff::Slash
            ])
        );
        assert!(Staff::parse_list("treble tab", c).is_err());
    }

    #[test]
    fn a_track_with_a_standard_or_slash_staff_has_a_notation_staff() {
        let with = |staves: Vec<Staff>| Track {
            staves,
            ..Track::default()
        };
        assert!(!with(vec![Staff::Tab]).has_notation_staff());
        assert!(with(vec![Staff::Tab, Staff::Slash]).has_notation_staff());
        assert!(with(vec![Staff::Standard(Clef::Treble), Staff::Tab]).has_notation_staff());
    }

    use super::*;
    use crate::Tuplet;

    fn beat(value: DurationValue, dots: u8, tuplet: Option<Tuplet>) -> Beat {
        Beat {
            duration: Duration {
                value,
                dots,
                tuplet,
            },
            ..Beat::default()
        }
    }

    fn one_bar(ts: (u8, u8), voices: Vec<Vec<Beat>>) -> Score {
        Score {
            master_bars: vec![MasterBar {
                time_signature: TimeSignature {
                    numerator: ts.0,
                    denominator: ts.1,
                },
                ..MasterBar::default()
            }],
            tracks: vec![Track {
                bars: vec![Bar {
                    voices: voices.into_iter().map(|beats| Voice { beats }).collect(),
                    ..Default::default()
                }],
                ..Track::default()
            }],
            ..Score::default()
        }
    }

    #[test]
    fn bar_counts_and_incomplete_bars() {
        use DurationValue::*;
        let q = beat(Quarter, 0, None);
        let label = |s: &Score| s.bar_count(0, 0, 0).unwrap().label();
        // Complete, short, over.
        let s = one_bar((4, 4), vec![vec![q.clone(); 4]]);
        assert_eq!(label(&s), "4.0/4.0");
        assert!(!s.bar_incomplete(0, 0));
        let s = one_bar((4, 4), vec![vec![q.clone(); 3]]);
        assert_eq!(label(&s), "3.0/4.0");
        assert!(s.bar_incomplete(0, 0));
        let s = one_bar(
            (4, 4),
            vec![vec![
                q.clone(),
                q.clone(),
                q.clone(),
                q.clone(),
                beat(Eighth, 0, None),
            ]],
        );
        assert_eq!(label(&s), "4.5/4.0");
        assert!(s.bar_incomplete(0, 0));
        // Dotted and rests: dotted half + quarter rest.
        let rest = Beat {
            notes: vec![],
            ..beat(Quarter, 0, None)
        };
        let s = one_bar((4, 4), vec![vec![beat(Half, 1, None), rest]]);
        assert_eq!(label(&s), "4.0/4.0");
        // Triplets: three triplet eighths are one beat.
        let t = beat(Eighth, 0, Some(Tuplet::TRIPLET));
        let s = one_bar(
            (4, 4),
            vec![vec![
                q.clone(),
                q.clone(),
                q.clone(),
                t.clone(),
                t.clone(),
                t.clone(),
            ]],
        );
        assert_eq!(label(&s), "4.0/4.0");
        assert!(!s.bar_incomplete(0, 0));
        let s = one_bar(
            (4, 4),
            vec![vec![q.clone(), q.clone(), q.clone(), t.clone(), t.clone()]],
        );
        assert_eq!(label(&s), "3.67/4.0");
        // Other time signatures.
        let e = beat(Eighth, 0, None);
        let s = one_bar((6, 8), vec![vec![e.clone(); 6]]);
        assert_eq!(label(&s), "3.0/3.0");
        assert!(!s.bar_incomplete(0, 0));
        let s = one_bar((7, 8), vec![vec![e.clone(); 6]]);
        assert_eq!(label(&s), "3.0/3.5");
        let s = one_bar((3, 4), vec![vec![q.clone(); 3]]);
        assert_eq!(label(&s), "3.0/3.0");
        // Multi-voice: an incomplete second voice flags the bar; an empty one doesn't.
        let s = one_bar((4, 4), vec![vec![q.clone(); 4], vec![q.clone(); 2]]);
        assert_eq!(s.bar_count(0, 0, 1).unwrap().label(), "2.0/4.0");
        assert!(s.bar_incomplete(0, 0));
        let s = one_bar(
            (4, 4),
            vec![
                vec![q.clone(); 4],
                vec![Beat {
                    empty: true,
                    ..Beat::default()
                }],
            ],
        );
        assert!(!s.bar_incomplete(0, 0));
        // A bar with nothing in it isn't flagged; free time and a pickup have no count.
        let s = one_bar(
            (4, 4),
            vec![vec![Beat {
                empty: true,
                ..Beat::default()
            }]],
        );
        assert!(!s.bar_incomplete(0, 0));
        let mut s = one_bar((4, 4), vec![vec![q.clone()]]);
        s.master_bars[0].free_time = true;
        assert!(s.bar_count(0, 0, 0).is_none() && !s.bar_incomplete(0, 0));
        s.master_bars[0].free_time = false;
        s.anacrusis = true;
        assert!(s.bar_count(0, 0, 0).is_none() && !s.bar_incomplete(0, 0));
    }

    #[test]
    fn tuning_text_reads_low_to_high_with_capo() {
        let mut t = Track {
            strings: vec![64, 59, 55, 50, 45, 38],
            ..Track::default()
        };
        assert_eq!(t.tuning_text().unwrap(), "Tuning: D A D G B E");
        t.capo = 2;
        assert_eq!(t.tuning_text().unwrap(), "Tuning: D A D G B E, capo 2");
        t.kind = TrackKind::Drums;
        assert!(t.tuning_text().is_none());
    }

    #[test]
    fn pitch_with_capo() {
        let track = Track {
            strings: vec![64, 59, 55, 50, 45, 40],
            capo: 2,
            ..Track::default()
        };
        assert_eq!(track.pitch_of(&Note::new(5, 0)), 42);
        assert_eq!(track.pitch_of(&Note::new(0, 3)), 69);
    }

    #[test]
    fn bar_count_labels() {
        let c = |ticks, expected| BarCount { ticks, expected }.label();
        assert_eq!(c(3840, 3840), "4.0/4.0");
        assert_eq!(c(2880, 3840), "3.0/4.0");
        assert_eq!(c(1440 + 960 * 3, 3840), "4.5/4.0");
        assert_eq!(c(2880, 2880), "3.0/3.0");
        assert_eq!(c(1680, 1680), "1.75/1.75");
        assert_eq!(c(2560 + 320, 3840), "3.0/4.0");
        assert_eq!(c(3520, 3840), "3.67/4.0");
        assert!(
            BarCount {
                ticks: 3839,
                expected: 3840
            }
            .is_complete()
        );
        assert!(
            !BarCount {
                ticks: 2880,
                expected: 3840
            }
            .is_complete()
        );
    }

    #[test]
    fn bar_ticks() {
        let ts = TimeSignature {
            numerator: 6,
            denominator: 8,
        };
        assert_eq!(ts.bar_ticks(), 2880);
    }
}
