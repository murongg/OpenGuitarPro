//! Place free text between the system marks and the notation. Colliding labels
//! share horizontal space by using successive rows, never by changing beat times.
use super::*;

#[derive(Default)]
pub(super) struct Rows {
    pub height: f64,
    capo: Option<(String, Rect)>,
    diagrams: Vec<(BeatRef, Rect)>,
    lines: Vec<(BeatRef, Option<String>, Rect)>,
}

impl Ctx<'_> {
    pub(super) fn diagram(&self, b: &Beat) -> bool {
        self.first_staff
            && self.o.beat_diagrams
            && self.track.kind == TrackKind::Fretted
            && !b.empty
            && b.chord.as_ref().is_some_and(Chord::shows_diagram)
    }

    pub(super) fn has_text(&self, sys: &[usize]) -> bool {
        if self.first_staff && sys.first() == Some(&0) && self.track.capo_label().is_some() {
            return true;
        }
        self.first_staff
            && sys
                .iter()
                .filter_map(|&b| self.track.bars.get(b))
                .flat_map(|b| &b.voices)
                .flat_map(|v| &v.beats)
                .any(|b| {
                    !b.empty
                        && (self.diagram(b)
                            || b.show_timer
                            || b.text.as_ref().is_some_and(|s| !s.trim().is_empty()))
                })
    }

    pub(super) fn fit_text(&self, sys: &[usize], layout: &Layout, left: f64, page: &Page) {
        let sp = self.sp;
        let unit = self.font_space();
        let size = 1.85 * unit;
        let right = layout.bars[*sys.last().unwrap()].2;
        let limit = (right - left).min(42. * sp).max(size);
        let mut rows = self.text_rows.borrow_mut();
        let mut ends: Vec<f64> = Vec::new();
        if sys.first() == Some(&0)
            && let Some(label) = self.track.capo_label()
        {
            let width = fonts().text_width(FontKind::Serif, &label, size);
            let x = layout.bars[0].1.min(right - width).max(left);
            let y = (MARKER_ZONE + 0.6) * sp;
            rows.capo = Some((label, Rect::new(x, y, x + width, y + size * 1.2)));
            ends.push(x + width);
        }
        let mut diagrams = Vec::new();
        for &bar in sys {
            let Some(m) = self.track.bars.get(bar) else {
                continue;
            };
            for (voice, v) in m.voices.iter().enumerate() {
                for (beat, b) in v.beats.iter().enumerate() {
                    let text = b
                        .text
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_default();
                    if b.empty || (text.is_empty() && !b.show_timer && !self.diagram(b)) {
                        continue;
                    }
                    let id = BeatRef {
                        track: self.track_index,
                        bar,
                        voice,
                        beat,
                    };
                    let Some(pos) = layout.beats.get(&id) else {
                        continue;
                    };
                    if self.diagram(b) {
                        diagrams.push((id, pos.head));
                        if text.is_empty() && !b.show_timer {
                            continue;
                        }
                    }
                    let mut lines = vec![(String::new(), 0.)];
                    let fallback = text
                        .chars()
                        .any(|c| !c.is_whitespace() && !fonts().has(FontKind::Italic, c));
                    for ch in text.chars().filter(|&c| c != '\r') {
                        // Native fallback fonts can be wider than the engraving face, especially for CJK.
                        let advance = if fallback {
                            size
                        } else {
                            fonts().advance(FontKind::Italic, ch, size)
                        };
                        if ch == '\n' || lines.last().unwrap().1 + advance > limit {
                            lines.push((String::new(), 0.));
                        }
                        if ch != '\n' {
                            let (line, w) = lines.last_mut().unwrap();
                            line.push(ch);
                            *w += advance;
                        }
                    }
                    if text.is_empty() {
                        lines.clear();
                    }
                    if b.show_timer {
                        // Reserve room before the timeline is built, including three-digit minutes.
                        lines.insert(
                            0,
                            (
                                String::new(),
                                fonts().text_width(FontKind::Bold, "888:88", size),
                            ),
                        );
                    }
                    let w = lines.iter().map(|l| l.1).fold(0., f64::max);
                    let x = (pos.head - 0.6 * sp).min(right - w).max(left);
                    let mut row = 0;
                    while ends
                        .iter()
                        .skip(row)
                        .take(lines.len())
                        .any(|&edge| edge + sp > x)
                    {
                        row += 1;
                    }
                    ends.resize(ends.len().max(row + lines.len()), 0.);
                    for (index, (line, width)) in lines.into_iter().enumerate() {
                        let line = (!b.show_timer || index != 0).then_some(line);
                        let y = (MARKER_ZONE + 0.6) * sp + row as f64 * 2.5 * unit;
                        ends[row] = x + w;
                        rows.lines
                            .push((id, line, Rect::new(x, y, x + width, y + size * 1.2)));
                        row += 1;
                    }
                }
            }
        }
        // Reuse the clear strip above the staff. Octave lines and overhead lyrics
        // already have their own spacing pass and must retain that space.
        let boxes = rows
            .lines
            .iter()
            .map(|(_, _, r)| r)
            .chain(rows.capo.iter().map(|(_, r)| r));
        let spans = boxes.clone().map(|r| (r.x0, r.x1)).collect::<Vec<_>>();
        let clear = if self.has_octaves(sys) || self.lyrics_above > 0 {
            MARKER_ZONE * sp
        } else {
            highest_over(&page.items, &spans, sp, MARKER_ZONE * sp)
                .0
                .min(5.7 * sp)
        };
        let bottom = boxes.map(|r| r.y1).fold(0., f64::max);
        rows.height = (bottom + 0.6 * sp - clear).max(0.);
        if !diagrams.is_empty() {
            // Fit the diagrams after the text, keeping beat timing and manual widths intact.
            let start = (bottom + 0.6 * sp).max((MARKER_ZONE + 0.6) * sp);
            let scale = self.o.diagram_sizing.beat_scale();
            let width = (diagrams::WIDTH * unit * scale).min((right - left).max(sp));
            let height = 9.6 * unit * scale;
            diagrams.sort_by(|a, b| a.1.total_cmp(&b.1));
            ends.clear();
            for (id, head) in diagrams {
                let x = (head - width * 0.5).min(right - width).max(left);
                let row = ends
                    .iter()
                    .position(|end| *end + 0.15 * sp <= x)
                    .unwrap_or(ends.len());
                if row == ends.len() {
                    ends.push(0.);
                }
                ends[row] = x + width;
                let y = start + row as f64 * height;
                rows.diagrams
                    .push((id, Rect::new(x, y, x + width, y + height)));
            }
            // Name-only beats keep a clickable label above the staff, even beside diagrams.
            let clearance = page
                .chord_names
                .iter()
                .map(|(_, rect)| rect.y0 - 0.5 * sp)
                .fold(MARKER_ZONE * sp, f64::min);
            rows.height = start + ends.len() as f64 * height - clearance;
        }
    }
}

impl Rows {
    pub fn draw(
        &self,
        page: &mut Page,
        top: f64,
        sp: f64,
        track: &Track,
        style: cecilia_core::FingeringStyle,
    ) {
        if let Some((label, rect)) = &self.capo {
            page.text(
                FontKind::Serif,
                label,
                (rect.x0, top + rect.y0 + 1.65 * sp),
                1.85 * sp,
                Align::Left,
            );
        }
        for (id, rect) in &self.diagrams {
            let rect = *rect + kurbo::Vec2::new(0., top);
            if let Some(shape) = &track.bars[id.bar].voices[id.voice].beats[id.beat].chord {
                diagrams::draw_styled(page, shape, rect, style);
                page.diagrams.push((*id, rect));
            }
        }
        for (id, text, rect) in &self.lines {
            let rect = *rect + kurbo::Vec2::new(0., top);
            let (font, label) = match text {
                Some(line) if line.is_empty() => continue,
                Some(line) => {
                    page.beat_text.push((*id, rect));
                    (FontKind::Italic, line.as_str())
                }
                None => {
                    page.timers.push((*id, page.items.len(), rect));
                    (FontKind::Bold, "–:––")
                }
            };
            page.text(
                font,
                label,
                (rect.x0, rect.y0 + 1.65 * sp),
                1.85 * sp,
                Align::Left,
            );
        }
    }
}
