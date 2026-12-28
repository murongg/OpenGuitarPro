//! Page templates and typography for score labels.
use crate::Metadata;
use serde::{Deserialize, Serialize};
use std::ops::{Index, IndexMut};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Title,
    Subtitle,
    Artist,
    Album,
    Words,
    Music,
    WordsAndMusic,
    Tabber,
    Copyright,
    Copyright2,
    PageNumber,
    EvenHeader,
    EvenCopyright,
    EvenCopyright2,
    EvenFooter,
    OddHeader,
    OddCopyright,
    OddCopyright2,
    OddFooter,
    BarIndex,
    Lyric,
    Tempo,
    Section,
    HorizontalTrackName,
    VerticalTrackName,
}
use Slot::*;

pub const SCORE: &[Slot] = &[
    BarIndex,
    Lyric,
    Tempo,
    Section,
    HorizontalTrackName,
    VerticalTrackName,
];
pub const FIRST: &[Slot] = &[
    Title,
    Subtitle,
    Artist,
    Album,
    Words,
    Music,
    WordsAndMusic,
    Tabber,
    Copyright,
    Copyright2,
    PageNumber,
];
pub const EVEN: &[Slot] = &[EvenHeader, EvenCopyright, EvenCopyright2, EvenFooter];
pub const ODD: &[Slot] = &[OddHeader, OddCopyright, OddCopyright2, OddFooter];

pub fn slots(page: usize) -> &'static [Slot] {
    if page == 1 {
        FIRST
    } else if page.is_multiple_of(2) {
        EVEN
    } else {
        ODD
    }
}

pub fn headers(page: usize) -> &'static [Slot] {
    let list = slots(page);
    &list[..list.len() - 3]
}

pub fn footers(page: usize) -> &'static [Slot] {
    let list = slots(page);
    &list[list.len() - 3..]
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Caption {
    pub visible: bool,
    pub template: String,
    /// 0 left, 1 centered, 2 right, matching Guitar Pro.
    pub align: u8,
    pub family: String,
    /// Tenths of a point.
    pub size: u16,
    pub bold: bool,
    pub italic: bool,
}

impl Caption {
    pub fn sans(&self) -> bool {
        matches!(
            self.family.as_str(),
            "Arial" | "Helvetica" | "Helvetica Neue" | "Source Sans 3"
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<Caption>")]
pub struct Captions(Box<[Caption; 25]>);

impl TryFrom<Vec<Caption>> for Captions {
    type Error = &'static str;

    fn try_from(mut rows: Vec<Caption>) -> Result<Self, Self::Error> {
        // Earlier recovery files contain only the first 19 page templates.
        if rows.len() == BarIndex as usize {
            rows.extend_from_slice(&Self::default().0[BarIndex as usize..]);
        }
        Ok(Self(
            rows.into_boxed_slice()
                .try_into()
                .map_err(|_| "invalid caption count")?,
        ))
    }
}

impl Index<Slot> for Captions {
    type Output = Caption;
    fn index(&self, slot: Slot) -> &Caption {
        &self.0[slot as usize]
    }
}
impl IndexMut<Slot> for Captions {
    fn index_mut(&mut self, slot: Slot) -> &mut Caption {
        &mut self.0[slot as usize]
    }
}

impl Default for Captions {
    fn default() -> Self {
        let line = |template: &str, align, size, visible, bold| Caption {
            template: template.into(),
            align,
            size: size * 10u16,
            visible,
            bold,
            italic: false,
            family: "Times New Roman".into(),
        };
        let credit = line("%COPYRIGHT%", 1, 7, true, false);
        let extra = line("", 1, 7, false, false);
        let number = line("%PAGE%/%PAGES%", 2, 8, true, false);
        let head = line("%TITLE% by %ARTIST%", 0, 7, false, false);
        Self(Box::new([
            line("%TITLE%", 1, 25, true, true),
            line("%SUBTITLE%", 1, 12, true, false),
            line("%ARTIST%", 1, 12, true, true),
            line("%ALBUM%", 1, 12, true, false),
            line("Words by %WORDS%", 0, 10, true, false),
            line("Music by %MUSIC%", 2, 10, true, false),
            line("Words & Music by %MUSIC%", 2, 10, true, false),
            line("Transcribed by %TABBER%", 2, 10, true, false),
            credit.clone(),
            extra.clone(),
            number.clone(),
            head.clone(),
            credit.clone(),
            extra.clone(),
            Caption {
                align: 0,
                ..number.clone()
            },
            Caption { align: 2, ..head },
            credit,
            extra,
            number,
            line("", 1, 6, true, false),
            line("", 1, 6, true, false),
            line("", 1, 10, true, false),
            line("", 1, 10, true, true),
            line("", 1, 10, true, false),
            line("", 1, 8, true, false),
        ]))
    }
}

pub const TOKENS: [&str; 10] = [
    "%TITLE%",
    "%SUBTITLE%",
    "%ARTIST%",
    "%ALBUM%",
    "%WORDS%",
    "%MUSIC%",
    "%TABBER%",
    "%COPYRIGHT%",
    "%PAGE%",
    "%PAGES%",
];

impl Captions {
    pub fn copy_page_from(&mut self, other: &Self) {
        self.0[..BarIndex as usize].clone_from_slice(&other.0[..BarIndex as usize]);
    }

    pub fn copy_score_from(&mut self, other: &Self) {
        self.0[BarIndex as usize..].clone_from_slice(&other.0[BarIndex as usize..]);
    }

    pub fn valid(&self) -> bool {
        self.0.iter().all(|c| {
            c.align <= 2
                && (1..=5000).contains(&c.size)
                && c.template.len() <= u16::MAX as usize
                && c.family.len() <= u16::MAX as usize
        })
    }

    pub fn render(&self, id: Slot, m: &Metadata, page: usize, pages: usize) -> String {
        let c = &self[id];
        let shared = !m.music.is_empty() && m.words == m.music;
        if !c.visible
            || (id == WordsAndMusic && !shared)
            || (matches!(id, Words | Music) && shared && self[WordsAndMusic].visible)
        {
            return String::new();
        }
        // Only scan the template. A token inside an artist name is literal user text.
        let mut rest = c.template.as_str();
        let mut out = String::new();
        let mut has_token = false;
        let mut populated = false;
        while let Some((prefix, tail)) = rest.split_once('%') {
            out.push_str(prefix);
            rest = tail;
            let Some((key, after)) = tail.split_once('%') else {
                out.push('%');
                break;
            };
            let value = match key {
                "TITLE" => m.title.as_str(),
                "SUBTITLE" => &m.subtitle,
                "ARTIST" => &m.artist,
                "ALBUM" => &m.album,
                "WORDS" => &m.words,
                "MUSIC" => &m.music,
                "TABBER" => &m.tab_author,
                "COPYRIGHT" => &m.copyright,
                "PAGE" => &page.to_string(),
                "PAGES" => &pages.to_string(),
                _ => {
                    out.push('%');
                    continue;
                }
            };
            has_token = true;
            populated |= !value.trim().is_empty();
            // An imported template may repeat a very long metadata field thousands of times.
            // Cap only the expanded display text, keeping the source and template intact.
            let max = u16::MAX as usize - '…'.len_utf8();
            if out.len() + value.len() > max {
                out.truncate(out.floor_char_boundary(max));
                let end = value.floor_char_boundary(max - out.len());
                out.push_str(&value[..end]);
                out.push('…');
                return out;
            }
            out.push_str(value);
            rest = after;
        }
        if has_token && !populated {
            return String::new();
        }
        out.push_str(rest);
        out.trim().to_owned()
    }
}
