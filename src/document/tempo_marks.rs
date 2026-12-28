use super::Document;
use crate::tempo;
use cecilia_engrave::{
    display::{Align, BeatRef, FontKind, Item},
    fonts::fonts,
};

pub(super) fn draw(doc: &Document, layout: &mut cecilia_engrave::Layout, sp: f64) {
    let score = &doc.score;
    if doc.tempo_styles.is_empty() && score.master_bars.iter().all(|b| b.tempo_changes.is_empty()) {
        return;
    }
    let nodes = tempo::points(doc);
    let mut bars = score
        .master_bars
        .iter()
        .enumerate()
        .filter(|(b, m)| *b == 0 || !m.tempo_changes.is_empty());
    // Cecilia emits one quarter glyph and one rounded BPM per bar. Reuse its
    // baseline without shifting the item indices referenced by voice spans.
    for page in &mut layout.pages {
        let mut i = 0;
        let count = page.items.len();
        while i + 1 < count {
            let Item::Glyph {
                ch: '\u{e1d5}', at, ..
            } = page.items[i]
            else {
                i += 1;
                continue;
            };
            let Item::Text {
                text, font, size, ..
            } = &mut page.items[i + 1]
            else {
                i += 1;
                continue;
            };
            if !text.starts_with("= ") {
                i += 1;
                continue;
            }
            let Some((bar, _)) = bars.next() else { return };
            let (font, size) = (*font, *size);
            text.clear();
            page.items[i] = page.items[i + 1].clone();
            i += 2;
            let (_, _, right) = layout.bars[bar];
            let mut left = at.x;
            for (&(_, tick), p) in nodes.range((bar, 0)..=(bar, u32::MAX)) {
                if p.style.hidden {
                    continue;
                }
                let mut x = at.x;
                if tick > 0 {
                    x += (right - x) * f64::from(tick) / f64::from(score.played_ticks(bar).max(1));
                    let mut offset = 0;
                    for (beat, q) in score.tracks[doc.track].bars[bar].voices[0]
                        .beats
                        .iter()
                        .enumerate()
                    {
                        if offset == tick
                            && let Some(pos) = layout.beats.get(&BeatRef {
                                track: doc.track,
                                bar,
                                voice: 0,
                                beat,
                            })
                        {
                            x = pos.head - sp;
                            break;
                        }
                        offset += q.ticks();
                    }
                }
                let value = tempo::printed_value(p, score.page.text.tempo_decimals);
                let unit = p.style.unit;
                let glyph = match unit {
                    1 => '\u{e1d7}',
                    4 | 5 => '\u{e1d3}',
                    _ => '\u{e1d5}',
                };
                let width = if matches!(unit, 1 | 3 | 5) {
                    2.45 * sp
                } else {
                    1.5 * sp
                };
                let number = width + fonts().text_width(font, &value, size);
                x = x.min(right - number).max(left);
                let label = p.style.label.trim();
                let prefix = fonts().text_width(font, label, size) + sp;
                if !label.is_empty() && x + prefix + number <= right {
                    page.text(font, label, (x, at.y), size, Align::Left);
                    x += prefix;
                }
                page.glyph(glyph, (x, at.y), 3.2 * sp);
                if matches!(unit, 3 | 5) {
                    page.text(
                        FontKind::Bold,
                        ".",
                        (x + 1.35 * sp, at.y),
                        size,
                        Align::Left,
                    );
                }
                page.text(font, value, (x + width, at.y), size, Align::Left);
                left = x + number + sp;
            }
        }
    }
}
