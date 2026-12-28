//! Vector chord diagrams for the score, PDF and the chord library.
use super::*;
use kurbo::Circle;

pub(super) const WIDTH: f64 = 8.2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sizing {
    pub header: u16,
    pub beat: u16,
    /// Horizontal space between header diagrams, in tenths of a staff space.
    pub spacing: u16,
}

impl Default for Sizing {
    fn default() -> Self {
        Self {
            header: 100,
            beat: 100,
            spacing: 10,
        }
    }
}

impl Sizing {
    pub fn header_scale(self) -> f64 {
        f64::from(self.header.clamp(50, 200)) / 100.
    }

    pub(super) fn beat_scale(self) -> f64 {
        f64::from(self.beat.clamp(50, 200)) / 100.
    }

    pub fn gap(self) -> f64 {
        f64::from(self.spacing.min(30)) / 10.
    }
}

pub fn all(track: &Track) -> impl Iterator<Item = &Chord> {
    track
        .bars
        .iter()
        .flat_map(|b| &b.voices)
        .flat_map(|v| &v.beats)
        .filter_map(|b| b.chord.as_ref())
}

pub fn unique(track: &Track) -> impl Iterator<Item = &Chord> {
    let mut seen = std::collections::HashSet::new();
    all(track).filter(move |c| seen.insert(*c))
}

pub fn draw(page: &mut Page, shape: &Chord, bounds: Rect) {
    draw_styled(page, shape, bounds, Default::default());
}
pub fn draw_styled(
    page: &mut Page,
    shape: &Chord,
    bounds: Rect,
    style: cecilia_core::FingeringStyle,
) {
    if !shape.shows_diagram() {
        return;
    }
    let name = shape.name.trim();
    let fingers = shape.display.fingering && !shape.fingers.is_empty();
    let dy = bounds.height() / if fingers { 9.15 } else { 8.5 };
    let center = bounds.center().x;
    let n = shape.frets.len();
    if shape.display.name && !name.is_empty() {
        let font = FontKind::SerifBold;
        let size = dy * 1.3;
        let missing = name.chars().filter(|&c| !fonts().has(font, c)).count();
        let width = fonts().text_width(font, name, size) + missing as f64 * size;
        let fit = size * ((bounds.width() - dy * 0.45) / width.max(1.)).clamp(0., 1.);
        page.text(
            font,
            name,
            (center, bounds.y0 + dy * 1.1),
            fit,
            Align::Center,
        );
    }
    let dx = (dy * 0.86).min(bounds.width() / (n as f64 + 2.3));
    let half = (n - 1) as f64 * dx / 2.;
    let left = center - half;
    let right = center + half;
    let top = bounds.y0 + dy * 2.75;
    let thin = dy * 0.078;
    for i in 0..=5 {
        let y = top + i as f64 * dy;
        let w = if i == 0 && shape.first_fret == 0 {
            dy * 0.24
        } else {
            thin
        };
        page.line((left, y), (right, y), w);
    }
    if shape.first_fret != 0 {
        page.text(
            FontKind::Bold,
            (u16::from(shape.first_fret) + 1).to_string(),
            (left - 0.3 * dx, top + 0.8 * dy),
            dx.min(dy * 0.93),
            Align::Right,
        );
    }
    // The file indexes the treble string first, diagrams put it on the right.
    let x_of = |i: usize| right - i as f64 * dx;
    let y_of = |f: u8| {
        f.checked_sub(shape.first_fret)
            .filter(|r| (1..=5).contains(r))
            .map(|r| top + (f64::from(r) - 0.5) * dy)
    };
    let r = dx * 0.34;
    for (i, fret) in shape.frets.iter().enumerate() {
        let x = x_of(i);
        page.line((x, top), (x, top + 5. * dy), thin);
        let y = top - 0.63 * dy;
        let circle = |y, r, stroke| Item::Path {
            path: Circle::new((x, y), r).to_path(0.02),
            stroke,
            color: Color::BLACK,
        };
        match fret {
            None => {
                page.line((x - r, y - r), (x + r, y + r), thin * 1.5);
                page.line((x - r, y + r), (x + r, y - r), thin * 1.5);
            }
            Some(0) => page.items.push(circle(y, r, Some(thin * 1.45))),
            Some(f) => {
                if let Some(cy) = y_of(*f) {
                    page.items.push(circle(cy, r * 1.18, None));
                } else {
                    page.text(
                        FontKind::Bold,
                        f.to_string(),
                        (x, y + dx * 0.27),
                        dx * 0.83,
                        Align::Center,
                    );
                }
            }
        }
    }
    for b in &shape.barres {
        let a = b.first_string as usize;
        let z = b.last_string as usize;
        if a < n
            && z < n
            && a != z
            && let Some(y) = y_of(b.fret)
        {
            page.line((x_of(a), y), (x_of(z), y), r * 2.1);
        }
    }
    if !fingers {
        return;
    }
    for (&s, &id) in &shape.fingers {
        let Some(&label) = style.left().get(usize::from(id)) else {
            continue;
        };
        let Some(Some(fret)) = shape.frets.get(usize::from(s)) else {
            continue;
        };
        let x = x_of(usize::from(s));
        if let Some(y) = y_of(*fret) {
            let size = dx * 0.64;
            page.items.push(Item::Text {
                font: FontKind::Bold,
                text: label.to_string(),
                at: (x, y + size * 0.35).into(),
                size,
                align: Align::Center,
                color: Color::WHITE,
            });
        }
        page.text(
            FontKind::Bold,
            label.to_string(),
            (x, top + 6.05 * dy),
            dx * 0.94,
            Align::Center,
        );
    }
}

pub(super) fn header(ctxs: &[Ctx], page: &mut Page, pages: &mut Vec<Page>, mut y: f64) -> f64 {
    let main = &ctxs[0];
    let sp = main.font_space();
    let left = main.o.margin_left();
    let width = page.width - left - main.o.margin_right();
    let sizing = main.o.diagram_sizing;
    let w = (10.5 * sp * sizing.header_scale()).min(width);
    let h = 12.5 * sp * sizing.header_scale();
    let gap = sizing.gap() * sp;
    let stride = w + gap;
    let cols = ((width + gap) / stride).floor().max(1.) as usize;
    for c in ctxs
        .iter()
        .filter(|c| c.first_staff && c.track.kind == TrackKind::Fretted)
    {
        let shapes: Vec<_> = unique(c.track).filter(|s| s.shows_diagram()).collect();
        for (index, row) in shapes.chunks(cols).enumerate() {
            let full = page.height > 0. && y + h + 3. * sp > page.height - main.o.margin_bottom();
            if full {
                pages.push(std::mem::replace(
                    page,
                    Page {
                        width: page.width,
                        height: page.height,
                        ..Page::default()
                    },
                ));
                y = main.o.margin_top();
            }
            if main.ensemble && (index == 0 || full) {
                let label = format!("{}. {}", c.track_index + 1, c.track.name);
                let size = 2.1 * sp;
                y += 2.5 * sp;
                page.text(
                    FontKind::Bold,
                    label
                        .chars()
                        .take((width / size) as usize)
                        .collect::<String>(),
                    (left, y),
                    size,
                    Align::Left,
                );
                y += 0.5 * sp;
            }
            let mut x = left + (width + gap - row.len() as f64 * stride) / 2.;
            for shape in row {
                draw_styled(
                    page,
                    shape,
                    Rect::new(x, y, x + w, y + h),
                    main.score.fingerings,
                );
                x += stride;
            }
            y += h;
        }
    }
    y
}
