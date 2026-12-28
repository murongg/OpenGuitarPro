//! Octave signs are tied to the written staff, never to the parallel TAB staff.
use super::*;

pub(super) struct Line {
    voice: usize,
    kind: Ottava,
    start: f64,
    end: f64,
    y: f64,
    hook: bool,
}

impl Ctx<'_> {
    pub(super) fn has_octaves(&self, bars: &[usize]) -> bool {
        self.standard
            && !self.slash
            && !self.numbered
            && self.clef != Clef::Percussion
            && bars
                .iter()
                .filter_map(|&i| self.track.bars.get(i))
                .flat_map(|b| &b.voices)
                .flat_map(|v| &v.beats)
                .any(|b| !b.empty && b.effects.ottava != Ottava::None)
    }

    // Use the measured ink, including beams and chord names, before laying out lyrics.
    pub(super) fn fit_octaves(&self, bars: &[usize], layout: &Layout, page: &mut Page) {
        let sp = self.sp;
        let top = self.metrics().0;
        let mut lines = self.octaves.borrow_mut();
        let voices = bars
            .iter()
            .filter_map(|&i| self.track.bars.get(i))
            .map(|b| b.voices.len())
            .max()
            .unwrap_or(0);
        for voice in 0..voices {
            let mut joining = false;
            for &bar in bars {
                let Some(part) = self
                    .track
                    .bars
                    .get(bar)
                    .filter(|b| b.simile.is_none())
                    .and_then(|b| b.voices.get(voice))
                else {
                    joining = false;
                    continue;
                };
                for (i, b) in part.beats.iter().enumerate() {
                    if b.empty {
                        continue;
                    }
                    let kind = b.effects.ottava;
                    let id = BeatRef {
                        track: self.track_index,
                        voice,
                        bar,
                        beat: i,
                    };
                    let Some(pos) = layout.beats.get(&id).filter(|_| kind != Ottava::None) else {
                        joining = false;
                        continue;
                    };
                    let end = pos.x + pos.width - 0.25 * sp;
                    let hook = !self
                        .neighbour((bar, voice, i), true)
                        .is_some_and(|(_, next)| next.effects.ottava == kind);
                    if joining
                        && let Some(last) = lines.last_mut()
                        && last.kind == kind
                    {
                        last.end = end;
                        last.hook = hook;
                    } else {
                        lines.push(Line {
                            voice,
                            kind,
                            start: pos.x,
                            end,
                            y: 0.,
                            hook,
                        });
                    }
                    joining = true;
                }
            }
        }
        let mut high = top;
        let mut low = top + 4. * sp;
        for i in 0..lines.len() {
            let (earlier, rest) = lines.split_at_mut(i);
            let line = &mut rest[0];
            let above = line.kind.written_offset() < 0;
            let span = [(line.start, line.end)];
            let mut y = if above { -3.9 * sp } else { 6.0 * sp };
            for v in &page.voice_spans {
                let ink = &page.items[v.start..v.end];
                let up = highest_over(ink, &span, sp, f64::MIN).0;
                let down = lowest_under(ink, &span, sp);
                high = high.min(up);
                low = low.max(down);
                y = if above {
                    y.min(up - top - 1.9 * sp)
                } else {
                    y.max(down - top + 1.9 * sp)
                };
            }
            for prior in earlier
                .iter()
                .filter(|p| p.end > line.start && p.start < line.end)
            {
                y = if above {
                    y.min(prior.y - 2.6 * sp)
                } else {
                    y.max(prior.y + 2.6 * sp)
                };
            }
            line.y = y;
            high = high.min(top + y - 1.3 * sp);
            low = low.max(top + y + 1.3 * sp);
        }
        drop(lines);
        self.draw_octaves(page, top);
        let floor = if self.system_marks {
            (MARKER_ZONE + 0.8) * sp
        } else {
            0.5 * sp
        };
        let grow = (floor - high).max(0.);
        self.above.set(grow);
        self.below_bottom.set(low + grow);
    }

    pub(super) fn draw_octaves(&self, page: &mut Page, top: f64) {
        let sp = self.sp;
        for line in self.octaves.borrow().iter() {
            let first = page.items.len();
            let y = top + line.y;
            let glyph = crate::symbols::octave(line.kind)[0];
            let natural = fonts().bbox(FontKind::Music, glyph, 4. * sp);
            let scale = ((line.end - line.start) / natural.width()).clamp(0.55, 1.);
            let size = 4. * sp * scale;
            let bbox = fonts().bbox(FontKind::Music, glyph, size);
            page.glyph(glyph, (line.start - bbox.x0, y - bbox.center().y), size);
            let mut x = line.start + bbox.width() + 0.45 * sp;
            if line.end > x + 0.5 * sp {
                let mut path = BezPath::new();
                while x < line.end {
                    path.move_to((x, y));
                    path.line_to(((x + 0.95 * sp).min(line.end), y));
                    x += 1.65 * sp;
                }
                if line.hook {
                    let direction = if line.kind.written_offset() < 0 {
                        1.
                    } else {
                        -1.
                    };
                    path.move_to((line.end, y));
                    path.line_to((line.end, y + direction * sp));
                }
                page.items.push(Item::Path {
                    path,
                    color: Color::BLACK,
                    stroke: Some(0.14 * sp),
                });
            }
            page.voice_spans.push(crate::display::VoiceSpan {
                track: self.track_index,
                voice: line.voice,
                start: first,
                end: page.items.len(),
            });
            self.reach(y + 1.3 * sp);
        }
    }
}
