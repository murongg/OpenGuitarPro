use cecilia_core::{Bend, SlideKind};
use cecilia_engrave::{
    Layout, StaffPos,
    display::{Align, BeatRef, Color, FontKind, Item, VoiceSpan},
};
use kurbo::{BezPath, Point};

pub(super) fn layout(
    doc: &super::Document,
    tracks: &[usize],
    zoom: u8,
    view: super::LayoutTarget,
) -> Layout {
    let score = &doc.score;
    // Cecilia 0.51 draws the same rising curve for every shape. Keep its spacing and
    // fret coordinates, then draw the actual bend without mutating the saved notes.
    let mut preview = std::borrow::Cow::Borrowed(score);
    let mut marks = vec![];
    let mut has_grace = false;
    let mut trills = vec![];
    for &track in tracks {
        if doc.concert && score.tracks[track].kind == cecilia_core::TrackKind::Fretted {
            preview.to_mut().tracks[track].clef = Some(cecilia_core::StaffClef::new(
                score.tracks[track].staff_clef().is_bass(),
                false,
            ));
        }
        if !doc.show_lyrics && cecilia_core::lyrics::has_lyrics(&score.tracks[track]) {
            crate::lyrics::distribute(&mut preview.to_mut().tracks[track], &[]);
        }
        if score.tracks[track].kind != cecilia_core::TrackKind::Fretted {
            continue;
        }
        for (bar, b) in score.tracks[track]
            .bars
            .iter()
            .take(score.master_bars.len())
            .enumerate()
        {
            // Keep a hit target per voice without engraving the hidden performance.
            if b.simile.is_some() {
                for v in &mut preview.to_mut().tracks[track].bars[bar].voices {
                    v.beats = vec![cecilia_core::Beat {
                        empty: true,
                        ..Default::default()
                    }];
                }
                continue;
            }
            // Keep simultaneous voices aligned and leave room for the arrow before accidentals.
            if b.voices
                .iter()
                .any(|v| v.beats.first().is_some_and(|q| q.effects.stroke.is_some()))
            {
                for (voice, v) in b.voices.iter().enumerate() {
                    if !v.is_empty() {
                        // Manual beat shifts are relative to the space already reserved for the arrow.
                        let shift = score.design.offset(track, bar, voice, 0);
                        preview
                            .to_mut()
                            .design
                            .set_offset(track, bar, voice, 0, shift + 13);
                    }
                }
            }
            for (voice, v) in b.voices.iter().enumerate() {
                if let Some(times) =
                    crate::grace::boundaries(&v.beats, cecilia_core::TripletFeel::None)
                {
                    has_grace = true;
                    let part = &mut preview.to_mut().tracks[track].bars[bar].voices[voice];
                    let mut previous = false;
                    for (i, (b, span)) in part.beats.iter_mut().zip(times.windows(2)).enumerate() {
                        b.effects.tick_override = Some((span[1] - span[0]).max(1));
                        let grace = b.effects.grace.is_some();
                        if grace {
                            b.duration = cecilia_core::Duration::new(
                                if previous
                                    || v.beats
                                        .get(i + 1)
                                        .is_some_and(|b| b.effects.grace.is_some())
                                {
                                    cecilia_core::DurationValue::Sixteenth
                                } else {
                                    cecilia_core::DurationValue::Eighth
                                },
                            );
                            b.stem = cecilia_core::StemDir::Up;
                            b.beam = if previous {
                                cecilia_core::BeamMode::Force
                            } else {
                                cecilia_core::BeamMode::Break
                            };
                        } else if previous {
                            b.beam = cecilia_core::BeamMode::Break;
                        }
                        previous = grace;
                    }
                }
                for (beat, item) in v.beats.iter().enumerate() {
                    if let Some(mut s) = item.effects.stroke {
                        // GPIF describes hand motion, but the renderer expects the arrow direction.
                        use cecilia_core::StrokeDirection::*;
                        s.direction = match s.direction {
                            Up => Down,
                            Down => Up,
                            None => None,
                        };
                        preview.to_mut().tracks[track].bars[bar].voices[voice].beats[beat]
                            .effects
                            .stroke = Some(s);
                    }
                    if item.notes.iter().any(|n| n.effects.trill.is_some()) {
                        trills.push(BeatRef {
                            track,
                            bar,
                            voice,
                            beat,
                        });
                    }
                    for (index, note) in item.notes.iter().enumerate() {
                        // Cecilia remembers the last note on a string across rests. Hide a
                        // dangling link in the preview only, so entering its target restores it.
                        let linked =
                            |k: &SlideKind| matches!(k, SlideKind::Legato | SlideKind::Shift);
                        if note.effects.hammer_pull || note.effects.slides.iter().any(linked) {
                            let next = v.beats.get(beat + 1).or_else(|| {
                                score.tracks[track]
                                    .bars
                                    .get(bar + 1)?
                                    .voices
                                    .get(voice)?
                                    .beats
                                    .first()
                            });
                            if !next.is_some_and(|b| crate::edit::can_link(note, b)) {
                                let fx = &mut preview.to_mut().tracks[track].bars[bar].voices
                                    [voice]
                                    .beats[beat]
                                    .notes[index]
                                    .effects;
                                fx.hammer_pull = false;
                                fx.slides.retain(|k| !linked(k));
                            }
                        }
                        let key = score.master_bars[bar].key_signature.accidentals;
                        if note.alter.is_none() && key.unsigned_abs() >= 6 {
                            preview.to_mut().tracks[track].bars[bar].voices[voice].beats[beat]
                                .notes[index]
                                .alter =
                                Some(crate::pitch::auto(score.tracks[track].pitch_of(note), key));
                        }
                        if let Some(bend) = &note.effects.bend {
                            preview.to_mut().tracks[track].bars[bar].voices[voice].beats[beat]
                                .notes[index]
                                .effects
                                .bend = None;
                            marks.push((
                                BeatRef {
                                    track,
                                    bar,
                                    voice,
                                    beat,
                                },
                                note,
                                bend,
                            ));
                        }
                    }
                }
            }
        }
    }
    let mut layout = super::base_layout(
        &preview,
        tracks,
        zoom,
        view,
        score.design.bar_widths.is_empty(),
        cecilia_engrave::Options {
            multitrack: doc.multitrack,
            stack_numbers: doc.stack_numbers,
            header_diagrams: doc.diagrams.placement.header(),
            beat_diagrams: doc.diagrams.placement.inline(),
            diagram_sizing: doc.diagrams.sizing,
            ..Default::default()
        },
    );
    let sp = view.staff_space(score, zoom);
    if has_grace {
        crate::grace::engrave(&mut layout, score, sp);
    }
    for id in trills {
        let b = &score.tracks[id.track].bars[id.bar].voices[id.voice].beats[id.beat];
        crate::ornament::engrave(&mut layout, id, b, sp);
    }
    for (id, note, bend) in marks {
        let Some(pos) = layout.beats.get(&id) else {
            continue;
        };
        let page = &mut layout.pages[pos.page];
        for staff in &pos.staves {
            let StaffPos::Strings { ys, .. } = staff else {
                continue;
            };
            let Some(&y) = ys.get(note.string as usize) else {
                continue;
            };
            let x = pos.head
                + sp * if note.tie || note.fret >= 10 {
                    1.4
                } else {
                    0.9
                };
            let width = (pos.x + pos.width - x - 0.7 * sp).clamp(sp, 3.1 * sp);
            let start = page.items.len();
            draw(
                &mut page.items,
                bend,
                note.tie,
                Point::new(x, y),
                ys[0] - 2. * sp,
                width,
                sp,
            );
            page.voice_spans.push(VoiceSpan {
                track: id.track,
                voice: id.voice,
                start,
                end: page.items.len(),
            });
        }
    }
    layout
}

fn draw(
    items: &mut Vec<Item>,
    bend: &Bend,
    tied: bool,
    base: Point,
    top: f64,
    width: f64,
    sp: f64,
) {
    let peak = bend.points.iter().map(|p| p.value).max().unwrap_or(0);
    if peak <= 0 {
        return;
    }
    let end = bend.points.last().unwrap().position.max(1);
    let mut path = BezPath::new();
    let mut a = base;
    let mut label = None;
    for (i, p) in bend.points.iter().enumerate() {
        let mut b = Point::new(
            base.x + width * (f64::from(p.position) / f64::from(end)).min(1.),
            base.y + (top - base.y) * f64::from(p.value.max(0)) / f64::from(peak),
        );
        if p.value == peak && label.is_none() {
            label = Some(b.x);
        }
        if i == 0 && tied {
            a.y = b.y;
        }
        if a.y == b.y {
            let mut x = a.x;
            while x < b.x {
                path.move_to((x, b.y));
                path.line_to(((x + 0.4 * sp).min(b.x), b.y));
                x += 0.7 * sp;
            }
        } else {
            let dir = (b.y - a.y).signum();
            if dir > 0. {
                b.y -= 0.3 * sp;
            }
            path.move_to(a);
            path.quad_to(Point::new(b.x, a.y), b);
            let tail = b.y - dir * 0.55 * sp;
            path.move_to((b.x - 0.25 * sp, tail));
            path.line_to(b);
            path.line_to((b.x + 0.25 * sp, tail));
        }
        a = b;
    }
    items.push(Item::Path {
        path,
        color: Color::BLACK,
        stroke: Some(0.14 * sp),
    });
    if !tied || bend.points[0].value < peak {
        let text = match peak {
            4 => "full".into(),
            2 => "½".into(),
            v => format!("{}", f64::from(v) / 4.),
        };
        items.push(Item::Text {
            font: FontKind::Text,
            text,
            at: Point::new(label.unwrap_or(base.x), top - 0.4 * sp),
            size: 1.45 * sp,
            align: Align::Center,
            color: Color::BLACK,
        });
    }
}
