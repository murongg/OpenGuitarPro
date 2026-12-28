use super::*;
use cecilia_core::FingeringStyle;

fn labels(n: &Note, style: FingeringStyle) -> impl Iterator<Item = (FontKind, char)> {
    let fx = &n.effects;
    [
        (FontKind::Bold, fx.left_finger, style.left()),
        (FontKind::Italic, fx.right_finger, style.right()),
    ]
    .into_iter()
    .filter_map(|(font, i, alphabet)| Some((font, *alphabet.get(i? as usize)?)))
}

pub(super) fn space(beat: &Beat) -> f64 {
    match beat
        .notes
        .iter()
        .map(|n| labels(n, Default::default()).count())
        .max()
    {
        Some(1) => 1.5,
        Some(2) => 2.7,
        _ => 0.,
    }
}

// Voices can share a notehead. Keep each voice's fingerings in its own column.
pub(super) fn inset(bar: &Bar, voice: usize, index: usize) -> f64 {
    if voice == 0 {
        return 0.;
    }
    let tick: u32 = bar.voices[voice].beats[..index]
        .iter()
        .map(Beat::ticks)
        .sum();
    bar.voices[..voice]
        .iter()
        .filter_map(|v| {
            let mut t = 0;
            v.beats
                .iter()
                .find(|b| {
                    let at = t;
                    t += b.ticks();
                    at == tick && !b.empty
                })
                .map(space)
        })
        .sum()
}

// Bottom note first. Spread close seconds equally above and below their original positions.
pub(super) fn draw<'a>(
    page: &mut Page,
    notes: impl IntoIterator<Item = (&'a Note, f64)>,
    left: f64,
    sp: f64,
    style: FingeringStyle,
) -> f64 {
    let mut rows = Vec::new();
    let mut prev = f64::MAX;
    for (n, y) in notes {
        if labels(n, style).next().is_some() {
            prev = y.min(prev - 1.5 * sp);
            rows.push((n, prev, y));
        }
    }
    let shift = rows.last().map_or(0., |&(_, y, actual)| (actual - y) * 0.5);
    let mut edge = left;
    for (n, y, _) in rows {
        let y = y + shift;
        let mut x = left - 0.45 * sp;
        for (font, letter) in labels(n, style) {
            x -= 1.15 * sp;
            page.rect(
                Rect::new(x, y - 0.71 * sp, x + 1.15 * sp, y + 0.71 * sp),
                Color::WHITE,
            );
            page.text(
                font,
                letter.to_string(),
                (x + 0.57 * sp, y + 0.50 * sp),
                1.55 * sp,
                Align::Center,
            );
        }
        edge = edge.min(x);
    }
    edge
}
