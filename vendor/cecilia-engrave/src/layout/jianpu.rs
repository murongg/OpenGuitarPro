//! Movable-do numbers share the score's beat columns and note hit targets.
use super::*;

const ROW: f64 = 3.5;

impl Ctx<'_> {
    pub(super) fn number_height(&self, voice: &Voice) -> f64 {
        voice
            .beats
            .iter()
            .filter(|b| !b.empty)
            .map(|b| {
                if self.o.stack_numbers {
                    b.notes.len().max(1)
                } else {
                    1
                }
            })
            .max()
            .map_or(0., |n| 4. + (n - 1) as f64 * ROW)
    }

    pub(super) fn fit_numbers(&self, bars: &[usize]) {
        let rows = bars
            .iter()
            .filter_map(|&i| self.track.bars.get(i))
            .map(|b| b.voices.iter().map(|v| self.number_height(v)).sum::<f64>())
            .fold(4., f64::max);
        self.staff_height.set(rows * self.sp);
    }

    pub(super) fn number_key(&self, page: &mut Page, bar: usize, x: f64, top: f64) {
        let name = self.score.master_bars[bar]
            .key_signature
            .name()
            .trim_end_matches('m');
        page.text(
            FontKind::Bold,
            format!("1={name}"),
            (x, top + self.staff_height.get() / 2. + 0.5 * self.sp),
            1.5 * self.sp,
            Align::Left,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_numbers(
        &self,
        page: &mut Page,
        id: BeatRef,
        (bx, width): (f64, f64),
        bottom: f64,
        end: u32,
        (page_index, system): (usize, usize),
        placed: &mut HashMap<(usize, usize, usize, u8), Placed>,
    ) {
        let mb = &self.score.master_bars[id.bar];
        let key = mb.key_signature.accidentals;
        let beats = &self.track.bars[id.bar].voices[id.voice].beats;
        let beat = &beats[id.beat];
        let sp = self.sp;
        let x = bx + self.nh_width / 2.;
        let y = bottom - 2. * sp;
        let level = beam_count(beat.duration.value);
        let size = 2.35 * sp;
        let digit = |page: &mut Page, ch: char, x: f64, y: f64| {
            let font = FontKind::Text;
            let at = Point::new(x, y) - fonts().bbox(font, ch, size).center().to_vec2();
            page.items.push(Item::Glyph {
                font,
                ch,
                at,
                size,
                color: Color::BLACK,
            });
        };
        let mut notes: Vec<_> = beat.notes.iter().collect();
        notes.sort_by_key(|n| self.track.pitch_of(n));
        if !self.o.stack_numbers {
            notes.truncate(1);
        }
        if notes.is_empty() {
            digit(page, '0', x, y);
        }
        for (row, n) in notes.iter().enumerate() {
            let cy = y - row as f64 * ROW * sp;
            let written = i32::from(self.track.pitch_of(n))
                + self.clef.transpose()
                + beat.effects.ottava.written_offset();
            let (step, alter, octave) = spell_with(written, key, n.alter);
            let degree = octave * 7 + step - mb.key_signature.numbered_origin();
            let ch = if n.dead {
                '×'
            } else {
                (b'1' + degree.rem_euclid(7) as u8) as char
            };
            digit(page, ch, x, cy);
            page.mark_last(MarkKind::Body, id, n.string, self.staff_index);
            self.draw_slide_ends(page, &n.effects.slides, x - 0.65 * sp, x + 0.65 * sp, cy);
            placed.insert(
                (id.bar, id.voice, id.beat, n.string),
                Placed {
                    page: page_index,
                    system,
                    x: bx,
                    y: cy,
                    tab_y: None,
                    above: true,
                    std_top: bottom - 4. * sp,
                    tab_top: 0.,
                    tab_w: 0.,
                },
            );
            if n.dead {
                continue;
            }
            let accidental = alter - key_alters(key)[step as usize];
            if accidental != 0 {
                let glyph = match accidental {
                    1 => SHARP,
                    -1 => FLAT,
                    2.. => DOUBLE_SHARP,
                    _ => DOUBLE_FLAT,
                };
                page.glyph(glyph, (x - 1.5 * sp, cy - 0.55 * sp), 2.65 * sp);
            }
            let oct = degree.div_euclid(7);
            for k in 0..oct.unsigned_abs() {
                let gap = 1.25 + f64::from(k) * 0.5;
                let dy = if oct > 0 {
                    -gap
                } else if row == 0 {
                    gap + level as f64 * 0.44
                } else {
                    gap
                };
                page.glyph(DOT, (x - 0.16 * sp, cy + dy * sp), 2.9 * sp);
            }
        }
        for i in 0..beat.duration.dots {
            page.glyph(DOT, (x + (0.94 + f64::from(i) * 0.6) * sp, y), 3.4 * sp);
        }
        // Join matching underline levels within a beat, respecting manual breaks.
        let join = beats
            .get(id.beat + 1)
            .filter(|b| mb.joins_beam(beat, b, end))
            .map_or(0, |b| {
                beam_count(b.duration.value).min(if b.beam == BeamMode::BreakSecondary {
                    1
                } else {
                    level
                })
            });
        for k in 0..level {
            let line = y + (1.14 + k as f64 * 0.44) * sp;
            let right = if k < join {
                x + width
            } else {
                x + (0.86 + f64::from(beat.duration.dots) * 0.6) * sp
            };
            page.line((x - 0.86 * sp, line), (right, line), 0.14 * sp);
        }
        let quarters = 4 / beat.duration.value.denominator();
        for i in 1..quarters {
            let cx = x + width * f64::from(i) / f64::from(quarters);
            if notes.is_empty() {
                digit(page, '0', cx, y);
            } else {
                page.line((cx - 0.63 * sp, y), (cx + 0.63 * sp, y), 0.18 * sp);
            }
        }
    }
}
