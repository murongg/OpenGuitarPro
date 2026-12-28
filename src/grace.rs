//! GP8 stores grace notes as separate, editable beats that don't count toward the meter.
use crate::{App, voices::beat_range};
use cecilia_core::{Beat, Duration, DurationValue, GracePlacement, Score, TripletFeel};

impl App {
    pub fn toggle_grace(&mut self, placement: GracePlacement) {
        let Some((first, last)) = self.selected_span() else {
            return;
        };
        let b = first.beat;
        let remove = self.doc.beat(first).effects.grace == Some(placement);
        let mut changes = vec![];
        for bar in b.bar..=last.beat.bar {
            let part = &self.doc.score.tracks[b.track].bars[bar];
            if part.simile.is_some() {
                self.status = "Expand repeats or edit in parts".into();
                return;
            }
            let old = &part.voices[b.voice];
            let mut voice = old.clone();
            let beats = &mut voice.beats;
            let range = beat_range(first, last, bar, beats.len());
            for q in &mut beats[range.clone()] {
                if remove {
                    if q.effects.grace.take().is_some() {
                        q.duration = Duration::new(DurationValue::ThirtySecond);
                    }
                } else if !q.notes.is_empty() {
                    q.effects.grace = Some(placement);
                    q.duration = Duration::new(DurationValue::ThirtySecond);
                }
            }
            // An adjacent run belongs to one principal beat and shares one placement.
            if !remove && !range.is_empty() {
                if beats[range.start].effects.grace.is_some() {
                    for q in beats[..range.start]
                        .iter_mut()
                        .rev()
                        .take_while(|q| q.effects.grace.is_some())
                    {
                        q.effects.grace = Some(placement);
                    }
                }
                if beats[range.end - 1].effects.grace.is_some() {
                    for q in beats[range.end..]
                        .iter_mut()
                        .take_while(|q| q.effects.grace.is_some())
                    {
                        q.effects.grace = Some(placement);
                    }
                }
            }
            if voice != *old {
                changes.push((bar, b.voice, voice));
            }
        }
        self.apply_beats(self.selected.unwrap(), changes);
    }
}

pub fn present(score: &Score) -> bool {
    score
        .tracks
        .iter()
        .flat_map(|t| &t.bars)
        .flat_map(|b| &b.voices)
        .flat_map(|v| &v.beats)
        .any(|b| b.effects.grace.is_some())
}

// Boundaries include the end of the last beat, so an isolated grace selection can loop.
pub fn boundaries(beats: &[Beat], feel: TripletFeel) -> Option<Vec<u32>> {
    if !beats.iter().any(|q| q.effects.grace.is_some()) {
        return None;
    }
    let mut at = Vec::with_capacity(beats.len() + 1);
    let mut tick = 0;
    for (i, b) in beats.iter().enumerate() {
        at.push(crate::rhythm::onset(feel, beats, i, tick));
        tick += b.ticks();
    }
    at.push(tick);
    let mut i = 0;
    while i < beats.len() {
        let Some(kind) = beats[i].effects.grace else {
            i += 1;
            continue;
        };
        let start = i;
        let mut total = 0u64;
        while i < beats.len() && beats[i].effects.grace.is_some() {
            total += u64::from(beats[i].duration.ticks().max(1));
            i += 1;
        }
        // Borrow at most half the neighboring note. At a bar edge use the available side.
        let before = start > 0 && (kind == GracePlacement::Before || i == beats.len());
        let available = if before {
            at[start] - at[start - 1]
        } else if i < beats.len() {
            at[i + 1] - at[i]
        } else {
            u32::MAX
        };
        let span = total.min(u64::from(available / 2)) as u32;
        let base = if before { at[start] - span } else { at[start] };
        let mut played = 0u128;
        at[start] = base;
        for j in start..i {
            played += u128::from(beats[j].duration.ticks().max(1));
            at[j + 1] = base + (u128::from(span) * played / u128::from(total)) as u32;
        }
    }
    Some(at)
}

pub fn preserved(score: &Score, saved: &Score) -> bool {
    if !present(score) {
        return !present(saved);
    }
    for (t, track) in score.tracks.iter().enumerate() {
        for (i, bar) in track.bars.iter().enumerate() {
            for (v, voice) in bar.voices.iter().enumerate() {
                let Some(other) = saved
                    .tracks
                    .get(t)
                    .and_then(|t| t.bars.get(i))
                    .and_then(|b| b.voices.get(v))
                else {
                    if !voice.is_empty() {
                        return false;
                    }
                    continue;
                };
                let grace = |q: &Beat| {
                    q.effects.grace.map(|kind| {
                        let mut chord = q
                            .notes
                            .iter()
                            .map(|n| (n.string, n.fret, n.dead, n.tie))
                            .collect::<Vec<_>>();
                        chord.sort_unstable();
                        (kind, q.duration, chord)
                    })
                };
                if !voice.beats.iter().filter(|q| !q.empty).map(grace).eq(other
                    .beats
                    .iter()
                    .filter(|q| !q.empty)
                    .map(grace))
                {
                    return false;
                }
            }
        }
    }
    true
}

// GP3–5 attach a single grace to a note on the same string. Keep legacy bend
// transitions inline because the file supplies no editable bend curve.
pub fn expand_legacy(score: &mut Score) {
    use cecilia_core::{GraceTransition, Note, SlideKind};
    for v in score
        .tracks
        .iter_mut()
        .flat_map(|t| &mut t.bars)
        .flat_map(|b| &mut b.voices)
    {
        if !v
            .beats
            .iter()
            .flat_map(|q| &q.notes)
            .any(|n| n.effects.grace.is_some())
        {
            continue;
        }
        for mut beat in std::mem::take(&mut v.beats) {
            let mut groups: Vec<Beat> = vec![];
            for n in &mut beat.notes {
                let Some(g) = n
                    .effects
                    .grace
                    .filter(|g| g.transition != GraceTransition::Bend)
                else {
                    continue;
                };
                n.effects.grace = None;
                let kind = if g.on_beat {
                    GracePlacement::On
                } else {
                    GracePlacement::Before
                };
                let mut note = Note::new(n.string, g.fret);
                note.velocity = g.velocity;
                note.dead = g.dead;
                note.effects.hammer_pull = g.transition == GraceTransition::Hammer;
                if g.transition == GraceTransition::Slide {
                    note.effects.slides.push(SlideKind::Legato);
                }
                if let Some(q) = groups
                    .iter_mut()
                    .find(|q| q.effects.grace == Some(kind) && q.duration.value == g.duration)
                {
                    q.notes.push(note);
                } else {
                    let mut q = Beat::rest(Duration::new(g.duration));
                    q.effects.grace = Some(kind);
                    q.notes.push(note);
                    groups.push(q);
                }
            }
            v.beats.extend(groups);
            v.beats.push(beat);
        }
    }
}

pub fn fold_legacy(score: &mut Score) -> Result<(), String> {
    use cecilia_core::{Grace, GraceTransition, Note, SlideKind};
    const LOSS: &str = "Use .gp or .gpx for these grace notes";
    for v in score
        .tracks
        .iter_mut()
        .flat_map(|t| &mut t.bars)
        .flat_map(|b| &mut b.voices)
    {
        if !v.beats.iter().any(|q| q.effects.grace.is_some()) {
            continue;
        }
        let mut beats = std::mem::take(&mut v.beats).into_iter();
        while let Some(mut q) = beats.next() {
            if let Some(kind) = q.effects.grace {
                let mut main = beats
                    .next()
                    .filter(|b| b.effects.grace.is_none())
                    .ok_or(LOSS)?;
                let mut plain = Beat::rest(q.duration);
                plain.effects.grace = Some(kind);
                plain.dynamic = q.dynamic;
                plain.id = q.id;
                let notes = std::mem::take(&mut q.notes);
                if q != plain || notes.is_empty() {
                    return Err(LOSS.into());
                }
                for n in notes {
                    let m = main
                        .notes
                        .iter_mut()
                        .find(|m| m.string == n.string && m.effects.grace.is_none())
                        .ok_or(LOSS)?;
                    let mut simple = Note::new(n.string, n.fret);
                    simple.dead = n.dead;
                    simple.velocity = n.velocity;
                    simple.alter = n.alter;
                    simple.effects.hammer_pull = n.effects.hammer_pull;
                    simple.effects.slides = n.effects.slides.clone();
                    if simple != n {
                        return Err(LOSS.into());
                    }
                    let transition = match (n.effects.hammer_pull, n.effects.slides.as_slice()) {
                        (false, []) => GraceTransition::None,
                        (true, []) => GraceTransition::Hammer,
                        (false, [SlideKind::Legato]) => GraceTransition::Slide,
                        _ => return Err(LOSS.into()),
                    };
                    m.effects.grace = Some(Grace {
                        fret: n.fret,
                        velocity: n.velocity,
                        duration: q.duration.value,
                        dead: n.dead,
                        on_beat: kind == GracePlacement::On,
                        transition,
                    });
                }
                q = main;
            }
            v.beats.push(q);
        }
    }
    Ok(())
}

pub fn engrave(layout: &mut cecilia_engrave::Layout, score: &Score, sp: f64) {
    use cecilia_engrave::display::{Item, MarkKind, VoiceSpan};
    for page in &mut layout.pages {
        let mut slash = std::collections::BTreeMap::new();
        for mark in &page.marks {
            let id = mark.beat;
            // The engraver may split a drum track into synthetic voices.
            if score.tracks[id.track].kind != cecilia_core::TrackKind::Fretted {
                continue;
            }
            let beats = &score.tracks[id.track].bars[id.bar].voices[id.voice].beats;
            let Some(kind) = beats[id.beat].effects.grace else {
                continue;
            };
            match (&mut page.items[mark.item], mark.kind) {
                (Item::Glyph { at, size, .. }, MarkKind::Body) => {
                    *size *= 0.72;
                    at.x += 0.32 * sp;
                    if kind == GracePlacement::Before
                        && (id.beat == 0 || beats[id.beat - 1].effects.grace.is_none())
                    {
                        let (_, top) = slash
                            .entry((id.track, id.bar, id.voice, id.beat))
                            .or_insert((id, at.y));
                        *top = top.min(at.y);
                    }
                }
                (Item::Text { at, size, .. }, MarkKind::Number) => {
                    *size *= 0.72;
                    at.y -= 0.18 * sp;
                }
                _ => {}
            }
        }
        for (id, y) in slash.into_values() {
            let x = layout.beats[&id].head + 0.55 * sp;
            let start = page.items.len();
            page.line(
                (x - 0.85 * sp, y - 1.35 * sp),
                (x + 0.85 * sp, y - 2.45 * sp),
                0.14 * sp,
            );
            page.voice_spans.push(VoiceSpan {
                track: id.track,
                voice: id.voice,
                start,
                end: page.items.len(),
            });
        }
    }
}
