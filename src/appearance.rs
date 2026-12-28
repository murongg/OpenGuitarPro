use crate::Studio;
use iced::{Color, Theme, color, theme::Base};
use std::sync::LazyLock;

pub type Scheme = &'static Palette;

#[derive(Debug)]
pub struct Palette {
    pub id: &'static str,
    pub name: &'static str,
    pub black: Color,
    pub dark: Color,
    pub base: Color,
    pub desk: Color,
    pub btn: Color,
    pub tab: Color,
    pub hover: Color,
    pub active: Color,
    pub accent: Color,
    pub selected: Color,
    pub edge: Color,
    pub muted: Color,
    pub dim: Color,
    pub white: Color,
    pub voice: Color,
}

const DEFAULT_INDEX: usize = 1;
pub const DEFAULT_THEME: Scheme = &THEMES[DEFAULT_INDEX];

pub static THEMES: [Palette; 6] = [
    Palette {
        id: "graphite",
        name: "Graphite",
        black: color!(0x101012),
        dark: color!(0x1b1b1d),
        base: color!(0x29292b),
        desk: color!(0x323235),
        btn: color!(0x414144),
        tab: color!(0x5a5a5d),
        hover: color!(0x535356),
        active: color!(0xd4d5d8),
        accent: color!(0xe3e4e7),
        selected: color!(0x202124),
        edge: color!(0xe4e5e8),
        muted: color!(0x8f9093),
        dim: color!(0xbcbcc1),
        white: color!(0xf4f4f5),
        voice: color!(0xc6c8cd),
    },
    Palette {
        id: "studio",
        name: "Metal Blue",
        black: color!(0x0e1013),
        dark: color!(0x222529),
        base: color!(0x303338),
        desk: color!(0x3b3f44),
        btn: color!(0x494e54),
        tab: color!(0x575e67),
        hover: color!(0x60676d),
        active: color!(0x0964c1),
        accent: color!(0x60afff),
        selected: color!(0xffffff),
        edge: color!(0x3883d6),
        muted: color!(0x9199a1),
        dim: color!(0xc3c9d0),
        white: color!(0xf5f7fa),
        voice: color!(0x1483fa),
    },
    Palette {
        id: "midnight",
        name: "Midnight",
        black: color!(0x070709),
        dark: color!(0x0d0d10),
        base: color!(0x131316),
        desk: color!(0x19191e),
        btn: color!(0x232328),
        tab: color!(0x303038),
        hover: color!(0x35353d),
        active: color!(0x2d2949),
        accent: color!(0xafa3ff),
        selected: color!(0xccc5ff),
        edge: color!(0x68619d),
        muted: color!(0x70707f),
        dim: color!(0xa1a1ae),
        white: color!(0xeaeaef),
        voice: color!(0x9489eb),
    },
    Palette {
        id: "console",
        name: "Ember",
        black: color!(0x08090a),
        dark: color!(0x121314),
        base: color!(0x232424),
        desk: color!(0x1b1c1d),
        btn: color!(0x303232),
        tab: color!(0x464848),
        hover: color!(0x424546),
        active: color!(0x101112),
        accent: color!(0xff865e),
        selected: color!(0xf9f9f8),
        edge: color!(0xed714a),
        muted: color!(0x7e8182),
        dim: color!(0xb8bcbc),
        white: color!(0xe8ebeb),
        voice: color!(0xed7953),
    },
    Palette {
        id: "ocean",
        name: "Ocean",
        black: color!(0x07121e),
        dark: color!(0x0b1a2a),
        base: color!(0x12263b),
        desk: color!(0x19304a),
        btn: color!(0x223e5c),
        tab: color!(0x345673),
        hover: color!(0x375579),
        active: color!(0x0d546a),
        accent: color!(0x58d5ff),
        selected: color!(0xdbf9ff),
        edge: color!(0x4297b2),
        muted: color!(0x7790a4),
        dim: color!(0xb2c8d9),
        white: color!(0xe4f3ff),
        voice: color!(0x57d6e7),
    },
    Palette {
        id: "pine",
        name: "Pine",
        black: color!(0x0b1211),
        dark: color!(0x101b1a),
        base: color!(0x192623),
        desk: color!(0x20302c),
        btn: color!(0x2c403b),
        tab: color!(0x38564e),
        hover: color!(0x425951),
        active: color!(0x1e4c3c),
        accent: color!(0x7de0ac),
        selected: color!(0xbff6cf),
        edge: color!(0x539e7c),
        muted: color!(0x7c958b),
        dim: color!(0xb5cdc1),
        white: color!(0xebf6ee),
        voice: color!(0x7de0ac),
    },
];

impl Palette {
    pub fn paper_highlight(&self) -> Color {
        iced::theme::palette::mix(Color::WHITE, self.voice, 0.35)
    }
    pub fn voices(&self) -> [Color; 4] {
        [
            self.voice,
            color!(0x4299ef),
            color!(0x54bd83),
            color!(0xde72a8),
        ]
    }

    fn iced(&self) -> Theme {
        Theme::custom(
            self.id,
            iced::theme::Palette {
                background: self.base,
                text: self.white,
                primary: self.accent,
                ..iced::theme::Palette::DARK
            },
        )
    }
}

pub fn lookup(id: &str) -> Scheme {
    THEMES.iter().find(|t| t.id == id).unwrap_or(DEFAULT_THEME)
}

// Canvas programs receive Iced's theme at draw time, after the widget tree is built.
pub fn colors(theme: &Theme) -> Scheme {
    lookup(theme.name())
}

impl Studio {
    pub fn theme(&self) -> Theme {
        static ICED: LazyLock<[Theme; THEMES.len()]> =
            LazyLock::new(|| THEMES.each_ref().map(Palette::iced));
        ICED.iter()
            .find(|theme| theme.name() == self.preferences.theme.id)
            .unwrap_or(&ICED[DEFAULT_INDEX])
            .clone()
    }
}

pub fn serialize<S: serde::Serializer>(theme: &Scheme, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(theme.id)
}

pub fn deserialize<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Scheme, D::Error> {
    let id: String = serde::Deserialize::deserialize(deserializer)?;
    Ok(lookup(&id))
}
