//! GP6 and later keep paper dimensions and fingering styles outside GPIF.
use cecilia_core::{BarNumbers, FingeringStyle, PageSetup, StaffSpacing, SystemStyle, TextStyle};

use cecilia_core::captions::{Caption, Captions, SCORE, Slot};
use std::{collections::BTreeMap, sync::LazyLock};

#[derive(Clone, Copy)]
enum Property {
    Template,
    Visible,
    Align,
    Family,
    Size,
    Bold,
    Italic,
}

// GP8 retains older capitalized Draw* fields as well. Edit only its current keys.
static CAPTION_KEYS: LazyLock<BTreeMap<Vec<u8>, (Slot, Property)>> = LazyLock::new(|| {
    use Property::*;
    use Slot::*;
    let mut keys = BTreeMap::new();
    for (slot, section, name) in [
        (Title, "Header", "Title"),
        (Subtitle, "Header", "Subtitle"),
        (Artist, "Header", "Artist"),
        (Album, "Header", "Album"),
        (Words, "Header", "Words"),
        (Music, "Header", "Music"),
        (WordsAndMusic, "Header", "WordsAndMusic"),
        (Tabber, "Header", "Tabber"),
        (Copyright, "Footer", "Copyright"),
        (Copyright2, "Footer", "Copyright2"),
        (PageNumber, "Footer", "PageNumber"),
        (EvenHeader, "Even", "EvenHeader"),
        (EvenCopyright, "Even", "EvenCopyright"),
        (EvenCopyright2, "Even", "EvenCopyright2"),
        (EvenFooter, "Even", "EvenFooter"),
        (OddHeader, "Odd", "OddHeader"),
        (OddCopyright, "Odd", "OddCopyright"),
        (OddCopyright2, "Odd", "OddCopyright2"),
        (OddFooter, "Odd", "OddFooter"),
        (BarIndex, "", "BarIndex"),
        (Lyric, "", "Lyric"),
        (Tempo, "", "Tempo"),
        (Section, "", "Section"),
        (HorizontalTrackName, "", "HorizontalTrackName"),
        (VerticalTrackName, "", "VerticalTrackName"),
    ] {
        if !section.is_empty() {
            keys.insert(format!("{section}/{name}").into_bytes(), (slot, Template));
            keys.insert(
                format!("{section}/draw{name}").into_bytes(),
                (slot, Visible),
            );
            keys.insert(
                format!("{section}/{name}Alignment").into_bytes(),
                (slot, Align),
            );
        }
        for (key, property) in [
            (format!("Global/Font/{name}/name"), Family),
            (format!("Global/Font/{name}/size"), Size),
            (format!("Global/Font/{name}/bold"), Bold),
            (format!("Global/Font/{name}/italic"), Italic),
        ] {
            keys.insert(key.into_bytes(), (slot, property));
        }
    }
    keys
});

impl Property {
    fn read(self, c: &mut Caption, kind: u8, bytes: &[u8]) -> Option<()> {
        use Property::*;
        match (self, kind) {
            (Template, 3) => c.template = std::str::from_utf8(bytes).ok()?.into(),
            (Family, 3) => c.family = std::str::from_utf8(bytes).ok()?.into(),
            (Align, 1) => c.align = u32::from_be_bytes(bytes.try_into().ok()?).try_into().ok()?,
            (Size, 2) => c.size = (f32::from_be_bytes(bytes.try_into().ok()?) * 10.).round() as u16,
            (Visible | Bold | Italic, 0) if matches!(bytes, [0] | [1]) => {
                let value = bytes[0] != 0;
                match self {
                    Visible => c.visible = value,
                    Bold => c.bold = value,
                    _ => c.italic = value,
                }
            }
            _ => return None,
        }
        Some(())
    }
    fn write(self, c: &Caption, bytes: &mut Vec<u8>) {
        use Property::*;
        match self {
            Family | Template => {
                let text = if matches!(self, Family) {
                    &c.family
                } else {
                    &c.template
                };
                bytes.push(3);
                bytes.extend((text.len() as u16).to_be_bytes());
                bytes.extend(text.as_bytes());
            }
            Align => {
                bytes.push(1);
                bytes.extend(u32::from(c.align).to_be_bytes());
            }
            Size => {
                bytes.push(2);
                bytes.extend((f32::from(c.size) / 10.).to_be_bytes());
            }
            Visible => bytes.extend([0, c.visible as u8]),
            Bold => bytes.extend([0, c.bold as u8]),
            Italic => bytes.extend([0, c.italic as u8]),
        }
    }
}

const BAR_NUMBERS: &[u8] = b"System/barIndexDrawType";
const DECIMALS: &[u8] = b"GLOBAL/TempoDecimalCount";
const ABOVE: &[u8] = b"System/drawLyricsUpside";
const HIDE: &[u8] = b"System/hideLyrics";
const THICKNESS: &[u8] = b"Staff/StaffLineThickness";
const GAP: &[u8] = b"System/SpacingBetweenSystems";
const SINGLE: &[u8] = b"System/trackNameModeSingle";
const MULTI: &[u8] = b"System/trackNameModeMulti";
const INDENT: &[u8] = b"Global/firstSystemMarginMillimeter";

// GP stores the two slash visibility switches as negative flags.
fn system_flags(s: &mut SystemStyle) -> [(&'static [u8], &mut bool, bool); 15] {
    [
        (b"System/showTrackNameSingle", &mut s.names.single, false),
        (b"System/showTrackNameMulti", &mut s.names.multi, false),
        (
            b"System/shortTrackNameOnFirstSystem",
            &mut s.names.first_short,
            false,
        ),
        (
            b"System/shortTrackNameOnOtherSystems",
            &mut s.names.other_short,
            false,
        ),
        (
            b"System/horizontalTrackNameOnFirstSystem",
            &mut s.names.first_horizontal,
            false,
        ),
        (
            b"System/horizontalTrackNameOnOtherSystems",
            &mut s.names.other_horizontal,
            false,
        ),
        (b"System/bracketBetweenNSAndTab", &mut s.groups.tab, false),
        (
            b"System/bracketExtendByFamily",
            &mut s.groups.families,
            false,
        ),
        (
            b"Global/useSystemSignSeparator",
            &mut s.groups.separator,
            false,
        ),
        (
            b"TablatureNotation/noStaffLineForSlashs",
            &mut s.slash_lines,
            true,
        ),
        (
            b"TablatureNotation/noBarLineForSlashs",
            &mut s.slash_barlines,
            true,
        ),
        (b"System/ExtendedBarLines", &mut s.extend_barlines, false),
        (
            b"Global/showClefAtEachSystemStart",
            &mut s.repeat_clef,
            false,
        ),
        (
            b"Global/ShowTimeSignatureAtEachSystemStart",
            &mut s.system_time,
            false,
        ),
        (
            b"Global/ShowTimeSignatureAtEachSection",
            &mut s.section_time,
            false,
        ),
    ]
}

const SPACE: &[u8] = b"Global/spaceSizeMM";
const LINK: &[u8] = b"Global/SpacingAffectFontsSize";
const RHYTHM: &[u8] = b"Global/rhythmPower";

const LEFT: &[u8] = b"Staff/leftFingeringMode";
const RIGHT: &[u8] = b"Staff/fingeringMode";
const PAPER: [&[u8]; 7] = [
    b"PageSetup/pagePortraitWidth",
    b"PageSetup/pagePortraitHeight",
    b"PageSetup/pageLeftMargin",
    b"PageSetup/pageRightMargin",
    b"PageSetup/pageTopMargin",
    b"PageSetup/pageBottomMargin",
    b"PageSetup/pageOrientation",
];
pub(super) const LIMIT: usize = 4 << 20;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) enum Sheet {
    #[default]
    Empty,
    Parsed(u32, Vec<u8>),
    Unsupported(Vec<u8>),
}

fn record<'a>(data: &mut &'a [u8]) -> Option<(&'a [u8], u8, &'a [u8])> {
    let len = usize::from(*data.split_off_first()?);
    let key = data.split_off(..len)?;
    let kind = *data.split_off_first()?;
    let width = match kind {
        0 => 1,
        1 | 2 | 7 => 4,
        3 => usize::from(u16::from_be_bytes(data.split_off(..2)?.try_into().ok()?)),
        4 | 5 => 8,
        6 => 16,
        _ => return None,
    };
    Some((key, kind, data.split_off(..width)?))
}

// GP stores the portrait size even for landscape. Margins always refer to the displayed edges.
fn values(p: &PageSetup) -> [u32; 7] {
    let [w, h, l, r, t, b] = crate::paper::dimensions(p);
    [w.min(h), w.max(h), l, r, t, b, u32::from(w > h)]
}

impl Sheet {
    // Older drafts kept templates and text styles as opaque records.
    pub(super) fn restore_text_styles(&mut self, page: &mut PageSetup) -> Result<(), &'static str> {
        let Self::Parsed(count, raw) = self else {
            return Ok(());
        };
        let mut data = raw.as_slice();
        let error = "Style sheet could not be parsed. Style changes not saved";
        let (mut captions, mut text, mut fonts) = (false, false, false);
        for _ in 0..*count {
            let (key, _, _) = record(&mut data).ok_or(error)?;
            // Raw sizes alone are retained for exact round trips, even in new drafts.
            if let Some((slot, prop)) = CAPTION_KEYS.get(key)
                && !matches!(prop, Property::Size)
            {
                if SCORE.contains(slot) {
                    fonts = true;
                } else {
                    captions = true;
                }
            }
            text |= matches!(key, BAR_NUMBERS | DECIMALS | ABOVE | HIDE);
        }
        if captions || text || fonts {
            let mut bytes = count.to_be_bytes().to_vec();
            bytes.extend_from_slice(raw);
            let (sheet, _, original) = Self::parse(&bytes).ok_or(error)?;
            if captions {
                page.captions.copy_page_from(&original.captions);
            }
            if fonts {
                page.captions.copy_score_from(&original.captions);
            }
            if text {
                page.text = original.text;
            }
            *self = sheet;
        }
        Ok(())
    }

    pub(super) fn read(data: Vec<u8>) -> (Self, FingeringStyle, PageSetup) {
        if data.is_empty() {
            return Default::default();
        }
        Self::parse(&data).unwrap_or_else(|| {
            (
                Self::Unsupported(data),
                Default::default(),
                Default::default(),
            )
        })
    }
    fn parse(mut data: &[u8]) -> Option<(Self, FingeringStyle, PageSetup)> {
        if data.len() > LIMIT {
            return None;
        }
        let count = u32::from_be_bytes(data.split_off(..4)?.try_into().ok()?);
        let mut other = Vec::new();
        let mut retained = 0;
        let mut style = FingeringStyle::default();
        let mut fields = values(&PageSetup::default());
        let mut spacing = StaffSpacing::default();
        let mut systems = SystemStyle::default();
        let mut captions = Captions::default();
        let mut text = TextStyle::default();
        for _ in 0..count {
            let start = data;
            let (key, kind, bytes) = record(&mut data)?;
            if let Some(&(slot, property)) = CAPTION_KEYS.get(key) {
                property.read(&mut captions[slot], kind, bytes)?;
                if !matches!(property, Property::Size) {
                    continue;
                }
            }
            if matches!(key, ABOVE | HIDE) {
                let value = match (kind, bytes) {
                    (0, [0]) => false,
                    (0, [1]) => true,
                    _ => return None,
                };
                if key == ABOVE {
                    text.lyrics_above = value;
                } else {
                    text.hide_lyrics = value;
                }
                continue;
            }
            if matches!(key, LEFT | RIGHT | BAR_NUMBERS | DECIMALS) {
                if kind != 1 {
                    return None;
                }
                let mode = u32::from_be_bytes(bytes.try_into().ok()?);
                match key {
                    BAR_NUMBERS => {
                        text.bars = match mode {
                            0 => BarNumbers::All,
                            1 => BarNumbers::System,
                            2 => BarNumbers::Hidden,
                            _ => return None,
                        }
                    }
                    DECIMALS if mode <= 1 => text.tempo_decimals = mode == 1,
                    LEFT if mode < FingeringStyle::LEFT.len() as u32 => style.left = mode as u8,
                    RIGHT if mode < FingeringStyle::RIGHT.len() as u32 => style.right = mode as u8,
                    _ => return None,
                }
                continue;
            }
            if let Some((_, flag, invert)) = system_flags(&mut systems)
                .into_iter()
                .find(|(k, ..)| *k == key)
            {
                *flag = match (kind, bytes) {
                    (0, [0]) => invert,
                    (0, [1]) => !invert,
                    _ => return None,
                };
                continue;
            }
            if matches!(key, INDENT | SINGLE | MULTI) {
                if kind != 1 {
                    return None;
                }
                let field = match key {
                    SINGLE => &mut systems.names.single_mode,
                    MULTI => &mut systems.names.multi_mode,
                    _ => &mut systems.indent_mm,
                };
                *field = u32::from_be_bytes(bytes.try_into().ok()?).try_into().ok()?;
                continue;
            }
            if matches!(key, THICKNESS | GAP) {
                let v = f32::from_be_bytes(bytes.try_into().ok()?);
                match (key, kind) {
                    (THICKNESS, 2) if (0.01..=1.).contains(&v) => {
                        systems.thickness = (v * 100.).round() as u8
                    }
                    (GAP, 2) if (0.0..=50.).contains(&v) => systems.gap = (v * 10.).round() as u16,
                    _ => return None,
                }
            }
            if key == SPACE || key == RHYTHM {
                let v = f32::from_be_bytes(bytes.try_into().ok()?);
                match (key, kind) {
                    (SPACE, 2) if (0.8..=3.).contains(&v) => {
                        spacing.microns = (v * 1000.).round() as u16
                    }
                    (RHYTHM, 2) if (0.0..=1.0).contains(&v) => {
                        spacing.rhythm_tenths = (v * 10.).round() as u8
                    }
                    _ => return None,
                }
            }
            if key == LINK {
                spacing.scale_fonts = match (kind, bytes) {
                    (0, [0]) => false,
                    (0, [1]) => true,
                    _ => return None,
                };
                continue;
            }
            if let Some(i) = PAPER.iter().position(|k| *k == key) {
                let raw = bytes.try_into().ok()?;
                fields[i] = match (i, kind) {
                    (6, 1) => u32::from_be_bytes(raw),
                    (0..=5, 2) => {
                        let v = f32::from_be_bytes(raw);
                        if !v.is_finite() || v < 0. {
                            return None;
                        }
                        v.round() as u32
                    }
                    _ => return None,
                };
            }
            other.extend_from_slice(&start[..start.len() - data.len()]);
            retained += 1;
        }
        let [
            w,
            h,
            margin_left,
            margin_right,
            margin_top,
            margin_bottom,
            orientation,
        ] = fields;
        let (width, height) = match orientation {
            0 => (w, h),
            1 => (h, w),
            _ => return None,
        };
        if !spacing.valid() {
            return None;
        }
        if !systems.valid() || !captions.valid() {
            return None;
        }
        let page = PageSetup {
            text,
            captions,
            systems,
            spacing,
            width,
            height,
            margin_left,
            margin_right,
            margin_top,
            margin_bottom,
            ..Default::default()
        };
        (data.is_empty() && crate::paper::valid(&page)).then_some((
            Self::Parsed(retained, other),
            style,
            page,
        ))
    }

    pub(super) fn write(
        &self,
        style: FingeringStyle,
        page: &PageSetup,
    ) -> Result<Vec<u8>, &'static str> {
        let fields = values(page);
        let defaults = values(&PageSetup::default());
        let error = "Style sheet could not be parsed. Style changes not saved";
        let (count, mut other): (u32, &[u8]) = match self {
            Self::Empty => (0, &[]),
            Self::Parsed(count, other) => (*count, other),
            Self::Unsupported(raw)
                if raw.len() <= LIMIT
                    && style == Default::default()
                    && fields == defaults
                    && page.text == Default::default()
                    && page.captions == Default::default()
                    && page.systems == Default::default()
                    && page.spacing == Default::default() =>
            {
                return Ok(raw.clone());
            }
            Self::Unsupported(_) => return Err(error),
        };
        let mut bytes = vec![0; 4];
        let spacing = page.spacing;
        let mut systems = page.systems;
        if !systems.valid() || !spacing.valid() || !page.captions.valid() {
            return Err(error);
        }
        let mut thickness = f32::from(systems.thickness) / 100.;
        let mut gap = f32::from(systems.gap) / 10.;
        let mut space = f32::from(spacing.microns) / 1000.;
        let mut rhythm = f32::from(spacing.rhythm_tenths) / 10.;
        let mut written = 0u32;
        let mut seen = [false; 7];
        let mut font_sizes = BTreeMap::new();
        for _ in 0..count {
            let start = other;
            let (key, kind, value) = record(&mut other).ok_or(error)?;
            // Preserve sub-step values from the original file until this particular control changes.
            let metric = match key {
                SPACE => Some((&mut space, 1000.)),
                RHYTHM => Some((&mut rhythm, 10.)),
                THICKNESS => Some((&mut thickness, 100.)),
                GAP => Some((&mut gap, 10.)),
                _ => None,
            };
            if let Some((current, scale)) = metric {
                let v = f32::from_be_bytes(value.try_into().map_err(|_| error)?);
                if kind == 2 && (v * scale).round() == (*current * scale).round() {
                    *current = v;
                }
                continue;
            }
            if let Some(&(slot, Property::Size)) = CAPTION_KEYS.get(key) {
                let points = f32::from_be_bytes(value.try_into().map_err(|_| error)?);
                if kind == 2 && (points * 10.).round() == f32::from(page.captions[slot].size) {
                    font_sizes.insert(key, value);
                }
                continue;
            }
            if matches!(
                key,
                LINK | INDENT | SINGLE | MULTI | BAR_NUMBERS | DECIMALS | ABOVE | HIDE
            ) || system_flags(&mut systems).iter().any(|(k, ..)| *k == key)
            {
                continue;
            }
            if let Some(i) = PAPER.iter().position(|k| *k == key) {
                seen[i] = true;
                // Keep fractional millimetres in unedited records even though the editor uses whole mm.
                let raw = value.try_into().map_err(|_| error)?;
                let old = if kind == 2 {
                    f32::from_be_bytes(raw).round() as u32
                } else {
                    u32::from_be_bytes(raw)
                };
                if old != fields[i] {
                    seen[i] = false;
                    continue;
                }
            }
            bytes.extend_from_slice(&start[..start.len() - other.len()]);
            written += 1;
        }
        if !other.is_empty() {
            return Err(error);
        }
        let mut add = |key: &[u8], kind: u8, value: u32| {
            bytes.push(key.len() as u8);
            bytes.extend_from_slice(key);
            bytes.push(kind);
            if kind == 0 {
                bytes.push(value as u8);
            } else {
                bytes.extend_from_slice(&value.to_be_bytes());
            }
            written += 1;
        };
        for (i, key) in PAPER.iter().enumerate() {
            if !seen[i] && fields != defaults {
                if i == 6 {
                    add(key, 1, fields[i]);
                } else {
                    add(key, 2, (fields[i] as f32).to_bits());
                }
            }
        }
        add(
            BAR_NUMBERS,
            1,
            match page.text.bars {
                BarNumbers::All => 0,
                BarNumbers::System => 1,
                BarNumbers::Hidden => 2,
            },
        );
        add(DECIMALS, 1, u32::from(page.text.tempo_decimals));
        add(ABOVE, 0, u32::from(page.text.lyrics_above));
        add(HIDE, 0, u32::from(page.text.hide_lyrics));
        add(THICKNESS, 2, thickness.to_bits());
        add(GAP, 2, gap.to_bits());
        add(SINGLE, 1, u32::from(systems.names.single_mode));
        add(MULTI, 1, u32::from(systems.names.multi_mode));
        add(INDENT, 1, u32::from(systems.indent_mm));
        for (key, flag, invert) in system_flags(&mut systems) {
            add(key, 0, u32::from(*flag ^ invert));
        }
        add(SPACE, 2, space.to_bits());
        add(LINK, 0, u32::from(spacing.scale_fonts));
        add(RHYTHM, 2, rhythm.to_bits());
        add(LEFT, 1, u32::from(style.left));
        add(RIGHT, 1, u32::from(style.right));
        for (key, &(slot, property)) in CAPTION_KEYS.iter() {
            bytes.push(key.len() as u8);
            bytes.extend(key);
            if let Some(original) = font_sizes.get(key.as_slice()) {
                bytes.push(2);
                bytes.extend_from_slice(original);
            } else {
                property.write(&page.captions[slot], &mut bytes);
            }
            written += 1;
        }
        if bytes.len() > LIMIT {
            return Err(error);
        }
        bytes[..4].copy_from_slice(&written.to_be_bytes());
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_style_old_draft_keeps_newer_captions_and_rejects_unknown_modes() {
        let key = b"System/barIndexDrawType";
        let mut data = vec![key.len() as u8];
        data.extend(key);
        data.extend([1, 0, 0, 0, 1]);
        let mut sheet = Sheet::Parsed(1, data.clone());
        let mut page = PageSetup::default();
        page.captions[Slot::Title].template = "Example".into();
        sheet.restore_text_styles(&mut page).unwrap();
        assert_eq!(page.text.bars, BarNumbers::System);
        assert_eq!(page.captions[Slot::Title].template, "Example");
        *data.last_mut().unwrap() = 9;
        let raw = [1u32.to_be_bytes().as_slice(), &data].concat();
        let (sheet, style, mut page) = Sheet::read(raw.clone());
        assert_eq!(sheet.write(style, &page).unwrap(), raw);
        page.text.hide_lyrics = true;
        assert!(sheet.write(style, &page).is_err());
    }

    #[test]
    fn score_font_old_draft_migrates_only_the_original_engraving_fonts() {
        let mut data = Vec::new();
        for (key, kind, bytes) in [
            ("Global/Font/Title/size", 2, &25f32.to_be_bytes()[..]),
            ("Global/Font/Lyric/size", 2, &8.25f32.to_be_bytes()[..]),
            ("Global/Font/Lyric/bold", 0, &[1][..]),
        ] {
            data.push(key.len() as u8);
            data.extend(key.as_bytes());
            data.push(kind);
            data.extend(bytes);
        }
        let mut sheet = Sheet::Parsed(3, data);
        let mut page = PageSetup::default();
        page.captions[Slot::Title].size = 320;
        sheet.restore_text_styles(&mut page).unwrap();
        assert_eq!(page.captions[Slot::Title].size, 320);
        assert!(page.captions[Slot::Lyric].bold);
        assert_eq!(page.captions[Slot::Lyric].size, 83);
        let bytes = sheet.write(Default::default(), &page).unwrap();
        assert!(bytes.windows(4).any(|v| v == 8.25f32.to_be_bytes()));
        page.captions[Slot::Lyric].size = 100;
        sheet.restore_text_styles(&mut page).unwrap();
        assert_eq!(page.captions[Slot::Lyric].size, 100);
    }

    #[test]
    fn caption_old_draft_migrates_templates_only_once() {
        let key = b"Header/Title";
        let mut data = vec![key.len() as u8];
        data.extend(key);
        data.extend(b"\x03\x00\x09[%TITLE%]");
        let mut sheet = Sheet::Parsed(1, data);
        let mut page = PageSetup::default();
        sheet.restore_text_styles(&mut page).unwrap();
        assert_eq!(page.captions[Slot::Title].template, "[%TITLE%]");
        page.captions = Default::default();
        sheet.restore_text_styles(&mut page).unwrap();
        assert_eq!(page.captions, Default::default());
    }

    #[test]
    fn caption_font_precision_and_bad_types_are_preserved() {
        let key = b"Global/Font/Title/size";
        let mut data = 1u32.to_be_bytes().to_vec();
        data.push(key.len() as u8);
        data.extend(key);
        let pos = data.len();
        data.push(2);
        data.extend(18.625f32.to_be_bytes());
        let (sheet, fingers, mut p) = Sheet::read(data.clone());
        p.captions[Slot::Title].bold = false;
        let output = sheet.write(fingers, &p).unwrap();
        assert!(output.windows(data.len() - 4).any(|x| x == &data[4..]));
        p.captions[Slot::Title].size = 200;
        let output = sheet.write(fingers, &p).unwrap();
        assert!(!output.windows(data.len() - 4).any(|x| x == &data[4..]));
        data[pos] = 1;
        let (sheet, fingers, mut p) = Sheet::read(data.clone());
        assert_eq!(sheet.write(fingers, &p).unwrap(), data);
        p.captions[Slot::Artist].visible = false;
        assert!(sheet.write(fingers, &p).is_err());
    }

    #[test]
    fn staff_spacing_keeps_unedited_precision_and_typed_keys() {
        let mut src = 3u32.to_be_bytes().to_vec();
        for (key, v) in [
            ("Global/spaceSizeMM", 1.6254_f32),
            ("Global/rhythmPower", 0.625),
        ] {
            src.push(key.len() as u8);
            src.extend_from_slice(key.as_bytes());
            src.push(2);
            src.extend_from_slice(&v.to_be_bytes());
        }
        let link = b"Global/SpacingAffectFontsSize";
        src.push(link.len() as u8);
        src.extend_from_slice(link);
        src.extend_from_slice(&[0, 0]);
        let (sheet, fingers, mut page) = Sheet::read(src);
        let size = page.spacing;
        assert_eq!(
            (size.microns, size.rhythm_tenths, size.scale_fonts),
            (1625, 6, false)
        );
        page.margin_left = 15;
        let out = sheet.write(fingers, &page).unwrap();
        for v in [1.6254_f32, 0.625] {
            assert!(out.windows(4).any(|w| w == v.to_be_bytes()));
        }
        page.spacing = StaffSpacing::default();
        let out = sheet.write(fingers, &page).unwrap();
        for k in [SPACE, LINK, RHYTHM] {
            assert_eq!(out.windows(k.len()).filter(|w| *w == k).count(), 1);
        }
        assert_eq!(Sheet::read(out).2, page);
    }

    #[test]
    fn paper_format_keeps_fractional_values_and_rejects_corrupt_metrics() {
        let left = |v: f32| {
            let key = b"PageSetup/pageLeftMargin";
            let mut data = 1u32.to_be_bytes().to_vec();
            data.push(key.len() as u8);
            data.extend_from_slice(key);
            data.push(2);
            data.extend_from_slice(&v.to_be_bytes());
            data
        };
        let original = left(12.25);
        let (sheet, fingers, mut page) = Sheet::read(original.clone());
        assert_eq!(page.margin_left, 12);
        page.margin_top = 22;
        let copy = sheet.write(fingers, &page).unwrap();
        assert!(
            copy.windows(original.len() - 4)
                .any(|r| r == &original[4..])
        );
        assert_eq!(Sheet::read(copy).2, page);
        page.margin_left = 18;
        let copy = sheet.write(fingers, &page).unwrap();
        assert_eq!(Sheet::read(copy.clone()).2, page);
        assert_eq!(
            copy.windows(PAPER[2].len())
                .filter(|&k| k == PAPER[2])
                .count(),
            1
        );
        for bad in [f32::NAN, f32::INFINITY, -1., f32::MAX, 200.] {
            let raw = left(bad);
            let (sheet, fingers, mut page) = Sheet::read(raw.clone());
            assert_eq!(page, PageSetup::default());
            assert_eq!(sheet.write(fingers, &page).unwrap(), raw);
            page.margin_left = 5;
            assert!(sheet.write(fingers, &page).is_err());
        }
    }
}
