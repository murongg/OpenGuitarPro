//! Written tuplets change the score. Triplet feel changes only performed subdivisions.
use crate::{App, Change, voices::beat_range};
use cecilia_core::{Beat, DurationValue, Score, TripletFeel as Feel, Tuplet};

pub fn ratio(values: &[String; 2]) -> Option<Tuplet> {
    let enters = values[0].parse::<u8>().ok()?;
    let times = values[1].parse::<u8>().ok()?;
    (enters != 0 && times != 0 && enters != times).then_some(Tuplet { enters, times })
}

impl App {
    pub fn current_tuplet(&self) -> Option<Tuplet> {
        let (first, _) = self.selected_span()?;
        self.doc.beat(first).duration.tuplet
    }

    pub fn set_tuplet(&mut self, value: Option<Tuplet>) {
        let Some((first, last)) = self.selected_span() else {
            return;
        };
        // A draft after the last beat must stay virtual when the ratio is unchanged.
        if self.range_anchor.is_none() && self.doc.beat(first).duration.tuplet == value {
            return;
        }
        let b = first.beat;
        let mut changes = vec![];
        for i in b.bar..=last.beat.bar {
            let bar = &self.doc.score.tracks[b.track].bars[i];
            if bar.simile.is_some() {
                self.status = "Expand repeats or edit in parts".into();
                return;
            }
            let old = &bar.voices[b.voice];
            let mut voice = old.clone();
            if self.range_anchor.is_none() && b.beat == voice.beats.len() {
                voice.beats.push(self.doc.beat(first).clone());
            }
            let range = beat_range(first, last, i, voice.beats.len());
            for beat in &mut voice.beats[range] {
                if beat.empty && self.range_anchor.is_some() {
                    continue;
                }
                if beat.duration.tuplet == value {
                    continue;
                }
                beat.effects.bracket = false;
                beat.duration.tuplet = value;
                beat.empty = false;
                if beat.ticks() == 0 {
                    self.status = "Tuplet too short. Score unchanged".into();
                    return;
                }
            }
            if voice != *old {
                changes.push((i, b.voice, voice));
            }
        }
        self.apply_beats(self.selected.unwrap(), changes);
    }

    pub fn toggle_time(&mut self, pickup: bool) {
        self.pause();
        let score = &self.doc.score;
        let range = if pickup {
            0..1
        } else if let Some((first, last)) = self.selected_span() {
            first.beat.bar..last.beat.bar + 1
        } else {
            self.bar()..self.bar() + 1
        };
        let enable = if pickup {
            !score.anacrusis
        } else {
            !score.master_bars[range.clone()].iter().all(|m| m.free_time)
        };
        if score
            .tracks
            .iter()
            .any(|t| crate::simile::splits_pair(t, range.clone()))
        {
            self.status = "Expand repeats or select source and repeats".into();
            return;
        }
        for i in range.clone() {
            let m = &score.master_bars[i];
            let other = if pickup {
                m.free_time
            } else {
                i == 0 && score.anacrusis
            };
            let ticks = if enable || other {
                score.content_ticks(i)
            } else {
                m.ticks()
            };
            if m.tempo_changes.iter().any(|c| c.tick >= ticks) {
                self.status = self.language.format(
                    "Move or remove the tempo point in bar {}",
                    &[format_args!("{}", i + 1)],
                );
                return;
            }
        }
        if pickup {
            self.edit(Change::Pickup);
        } else {
            self.edit(Change::FreeTime(range.start, vec![enable; range.len()]));
        }
    }

    pub fn set_feel(&mut self, value: Feel) {
        let range = self.bar_scope(|b| b.triplet_feel);
        if self.doc.score.master_bars[range.clone()]
            .iter()
            .any(|b| b.triplet_feel != value)
        {
            self.edit(Change::Feel(range.start, vec![value; range.len()]));
        }
    }
}

pub fn subdivision(feel: Feel) -> DurationValue {
    match feel {
        Feel::Sixteenth | Feel::DottedSixteenth | Feel::ScottishSixteenth => {
            DurationValue::Sixteenth
        }
        _ => DurationValue::Eighth,
    }
}

fn pair(feel: Feel, beats: &[Beat], start: u32) -> Option<[Tuplet; 2]> {
    let value = subdivision(feel);
    if !start.is_multiple_of(2 * value.ticks())
        || beats.len() < 2
        || beats[..2].iter().any(|b| {
            b.empty || b.effects.grace.is_some() || b.duration != cecilia_core::Duration::new(value)
        })
    {
        return None;
    }
    let (enters, first) = match feel {
        Feel::Eighth | Feel::Sixteenth => (3, 4),
        Feel::DottedEighth | Feel::DottedSixteenth => (2, 3),
        Feel::ScottishEighth | Feel::ScottishSixteenth => (2, 1),
        Feel::None => return None,
    };
    Some([
        Tuplet {
            enters,
            times: first,
        },
        Tuplet {
            enters,
            times: 2 * enters - first,
        },
    ])
}

// Only the midpoint moves. Bar lines, tempo events and unpaired subdivisions stay put.
pub fn onset(feel: Feel, beats: &[Beat], index: usize, tick: u32) -> u32 {
    if feel == Feel::None || index == 0 || index >= beats.len() {
        return tick;
    }
    let mut left = beats[index - 1].duration;
    let Some(start) = tick.checked_sub(left.ticks()) else {
        return tick;
    };
    let Some([first, _]) = pair(feel, &beats[index - 1..], start) else {
        return tick;
    };
    left.tuplet = Some(first);
    start + left.ticks()
}

// Track automation follows the first populated voice. Interpolate imported marks
// between attacks too, so a shifted beat cannot reverse pedal events.
fn perform_pedal(bar: &mut cecilia_core::Bar, feel: Feel, length: u32) {
    let Some(voice) = bar.voices.iter().find(|v| v.beats.iter().any(|b| !b.empty)) else {
        return;
    };
    let beats = &voice.beats;
    let grace = crate::grace::boundaries(beats, feel);
    let mut written = 0;
    let mut played = 0;
    let mut marks = bar.pedal.iter_mut().peekable();
    for (i, beat) in beats.iter().enumerate() {
        let end = written + beat.ticks();
        let next = grace
            .as_ref()
            .map_or_else(|| onset(feel, beats, i + 1, end), |times| times[i + 1]);
        while let Some(mark) = marks.next_if(|m| m.tick(length) < end) {
            let offset = u64::from(mark.tick(length) - written);
            let elapsed = offset * u64::from(next - played) / u64::from(end - written);
            mark.position = cecilia_core::PedalMark::position(played + elapsed as u32, length);
        }
        written = end;
        played = next;
    }
}

pub fn perform(score: &mut Score) {
    for (i, m) in score.master_bars.iter().enumerate() {
        let feel = m.triplet_feel;
        let length = score.played_ticks(i);
        for track in &mut score.tracks {
            let Some(bar) = track.bars.get_mut(i) else {
                continue;
            };
            if !bar.pedal.is_empty() {
                perform_pedal(bar, feel, length);
            }
            for voice in &mut bar.voices {
                if let Some(times) = crate::grace::boundaries(&voice.beats, feel) {
                    for (beat, span) in voice.beats.iter_mut().zip(times.windows(2)) {
                        beat.effects.tick_override = Some(span[1] - span[0]);
                    }
                    continue;
                }
                if feel == Feel::None {
                    continue;
                }
                let mut tick = 0;
                let mut beats = voice.beats.as_mut_slice();
                while !beats.is_empty() {
                    if let Some([a, b]) = pair(feel, beats, tick) {
                        tick += 2 * beats[0].ticks();
                        beats[0].duration.tuplet = Some(a);
                        beats[1].duration.tuplet = Some(b);
                        beats = &mut beats[2..];
                    } else {
                        tick += beats[0].ticks();
                        beats = &mut beats[1..];
                    }
                }
            }
        }
    }
}

pub fn preserved(score: &Score, saved: &Score) -> bool {
    let feels = |b: &cecilia_core::MasterBar| b.triplet_feel;
    if !score
        .master_bars
        .iter()
        .map(feels)
        .eq(saved.master_bars.iter().map(feels))
    {
        return false;
    }
    fn marks(
        s: &Score,
    ) -> impl Iterator<Item = ([usize; 4], Option<Tuplet>, cecilia_core::Ottava)> + '_ {
        s.tracks.iter().enumerate().flat_map(|(t, track)| {
            track.bars.iter().enumerate().flat_map(move |(i, bar)| {
                bar.voices.iter().enumerate().flat_map(move |(v, voice)| {
                    voice
                        .beats
                        .iter()
                        .filter(|b| !b.empty)
                        .enumerate()
                        .filter(|(_, b)| {
                            b.duration.tuplet.is_some()
                                || b.effects.ottava != cecilia_core::Ottava::None
                        })
                        .map(move |(j, b)| ([t, i, v, j], b.duration.tuplet, b.effects.ottava))
                })
            })
        })
    }
    marks(score).eq(marks(saved))
}

pub fn mark(feel: Feel, width: f32) -> kurbo::BezPath {
    use cecilia_engrave::{display::FontKind, fonts::fonts};
    use kurbo::{BezPath, Circle, Rect, Shape};
    let mut p = BezPath::new();
    let glyph = |p: &mut BezPath, ch, x, y, em| {
        if let Some(part) = fonts().glyph_path(FontKind::Music, ch, x, y, em) {
            p.extend(part);
        }
    };
    // The small LCD and zoomed-out sheet need a full physical pixel per stem.
    let min = if width < 40. {
        2.2
    } else if width < 70. {
        1.85
    } else {
        1.1
    };
    let line = |p: &mut BezPath, x: f32, y: f32, w: f32, h: f32| {
        p.extend(
            Rect::from_origin_size(
                (f64::from(x), f64::from(y)),
                (f64::from(w.max(min)), f64::from(h.max(min))),
            )
            .to_path(0.01),
        );
    };
    let short = crate::rhythm::subdivision(feel) == DurationValue::Sixteenth;
    let swing = matches!(feel, Feel::Eighth | Feel::Sixteenth);
    let scottish = matches!(feel, Feel::ScottishEighth | Feel::ScottishSixteenth);
    let dotted = matches!(feel, Feel::DottedEighth | Feel::DottedSixteenth);
    for y in [19., 23.] {
        line(&mut p, 27., y, 9., 1.2);
    }
    for x in [3., 41.] {
        let right = x > 10.;
        for dx in [0., 15.] {
            glyph(&mut p, '\u{e0a4}', f64::from(x + dx), 29., 19.);
            line(&mut p, x + dx + 5., 10., 1.1, 19.);
        }
        if !right || !swing || short {
            line(&mut p, x + 5., 10., 16., 2.8);
        }
        if short && (!right || feel == Feel::None) {
            line(&mut p, x + 5., 14., 16., 2.8);
        }
        if right {
            if swing {
                if short {
                    line(&mut p, x + 14., 14., 7., 2.5);
                } else {
                    glyph(&mut p, '\u{e240}', f64::from(x + 20.), 10., 18.);
                }
                glyph(&mut p, '\u{e883}', 49., 8., 14.);
                for start in [41., 57.] {
                    line(&mut p, start, 4., 7., 1.);
                }
                line(&mut p, 41., 4., 1., 4.);
                line(&mut p, 63., 4., 1., 4.);
            } else if dotted || scottish {
                let beam = x + if scottish { 5. } else { 14. };
                line(&mut p, beam, 14., 7., 2.5);
                if short {
                    line(&mut p, beam, 18., 7., 2.5);
                }
                p.extend(
                    Circle::new((f64::from(x + if scottish { 24. } else { 9. }), 28.), 1.45)
                        .to_path(0.01),
                );
            }
        }
    }

    kurbo::Affine::scale(f64::from(width) / 70.) * p
}

pub fn engrave(layout: &mut cecilia_engrave::Layout, bars: &[cecilia_core::MasterBar], space: f32) {
    use cecilia_engrave::display::{Color, Item};
    for system in &layout.systems {
        for i in system.range() {
            let value = bars[i].triplet_feel;
            let previous = if i == 0 {
                Feel::None
            } else {
                bars[i - 1].triplet_feel
            };
            if value == previous {
                continue;
            }
            let (_, left, right) = layout.bars[i];
            let width = (space * 10.).min((right - left) as f32 * 0.55);
            let x = (left as f32 + space * 14.).min(right as f32 - width - 2.);

            let y = (system.top - system.text_height) - f64::from(space * 10.);
            layout.pages[system.page].items.push(Item::Path {
                path: kurbo::Affine::translate((f64::from(x), y)) * mark(value, width),
                color: Color::BLACK,
                stroke: None,
            });
        }
    }
}
