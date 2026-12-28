use super::*;
use std::mem::swap;

pub struct Columns {
    // Master first, followed by the tracks in score order. Empty for a notes-only paste.
    pub mix: Vec<Automation>,
    pub styles: crate::tempo::Styles,
    pub masters: Vec<MasterBar>,
    pub tracks: Vec<Vec<Bar>>,
}

// Structural undo owns only removed columns and metadata indexed by bar number.
pub struct BarEdit {
    at: usize,
    columns: Columns,
    pub anchor: Option<Selection>,
    next_anchor: Option<Selection>,
    count: usize,
    from: Selection,
    to: Selection,
    design: design::DesignOverrides,
    automation: Vec<Automation>,
    styles: crate::tempo::Styles,
    audio: Option<AudioSync>,
    lyrics: Option<Lyrics>,
    verses: crate::lyrics::Verses,
    pickup: bool,
    similes: Vec<(usize, usize, Option<Simile>)>,
    detached: Vec<(usize, usize, usize)>,
}

impl Document {
    pub fn insert_blank_bars(
        &self,
        from: Selection,
        at: usize,
        count: usize,
    ) -> Result<BarEdit, &'static str> {
        // Appending from an earlier cursor inherits the final meter but undo returns to the cursor.
        let mut template = from;
        if at == self.score.master_bars.len() && from.beat.bar + 1 < at {
            template.beat.bar = at - 1;
            template.beat.beat = 0;
        }
        self.insert_columns(from, at, self.blank_columns(template, count))
    }

    pub fn paste_bars(
        &self,
        from: Selection,
        at: usize,
        parts: Vec<Vec<Beat>>,
    ) -> Result<BarEdit, &'static str> {
        let mut columns = self.blank_columns(from, parts.len());
        for (bar, beats) in columns.tracks[from.beat.track].iter_mut().zip(parts) {
            if !beats.is_empty() {
                bar.voices[from.beat.voice].beats = beats;
            }
        }
        self.columns_edit(from, at, columns, 0)
    }

    pub(crate) fn blank_columns(&self, from: Selection, count: usize) -> Columns {
        let current = &self.score.master_bars[from.beat.bar];
        let master = MasterBar {
            time_signature: current.time_signature,
            key_signature: current.key_signature,
            triplet_feel: current.triplet_feel,
            ..MasterBar::default()
        };
        let bar = Self::empty_bar(self.beat(from).duration);
        Columns {
            mix: vec![],
            styles: Default::default(),
            masters: vec![master; count],
            tracks: vec![vec![bar; count]; self.score.tracks.len()],
        }
    }

    pub fn cut_bars(
        &self,
        from: Selection,
        at: usize,
        count: usize,
    ) -> Result<BarEdit, &'static str> {
        self.columns_edit(from, at, self.blank_columns(from, 0), count)
    }

    pub fn insert_columns(
        &self,
        from: Selection,
        at: usize,
        columns: Columns,
    ) -> Result<BarEdit, &'static str> {
        self.columns_edit(from, at, columns, 0)
    }

    fn columns_edit(
        &self,
        from: Selection,
        at: usize,
        mut columns: Columns,
        delete_count: usize,
    ) -> Result<BarEdit, &'static str> {
        let insert_count = columns.masters.len();
        let insert = insert_count > 0;
        let amount = if insert { insert_count } else { delete_count };
        let score = &self.score;
        let count = score.master_bars.len();
        if !insert && count <= amount {
            return Err("Keep at least one bar");
        }
        if score.tracks.iter().any(|t| t.bars.len() != count) {
            return Err("Cannot edit bars with unequal track lengths");
        }
        if amount == 0
            || at > count
            || (!insert && at + amount > count)
            || columns.tracks.len() != score.tracks.len()
            || columns.tracks.iter().any(|v| v.len() != insert_count)
        {
            return Err("Bar range or track count mismatch");
        }
        // Only the first retained downbeat can lose its tie source at a splice.
        // Remember changed notes so undo restores the exact original spelling.
        let mut detached = Vec::new();
        for (track, t) in score.tracks.iter().enumerate() {
            let mut previous = at.checked_sub(1).and_then(|i| t.bars.get(i));
            for bar in &mut columns.tracks[track] {
                for (voice, v) in bar.voices.iter_mut().enumerate() {
                    let prev = previous
                        .and_then(|p| p.voices.get(voice))
                        .and_then(|v| v.beats.last());
                    if let Some(first) = v.beats.first_mut() {
                        first
                            .notes
                            .iter_mut()
                            .filter(|n| super::orphan(n, prev))
                            .for_each(|n| n.tie = false);
                    }
                }
                previous = Some(bar);
            }
            if let Some(keep) = t.bars.get(at + delete_count) {
                for (voice, v) in keep.voices.iter().enumerate() {
                    let prev = previous
                        .and_then(|p| p.voices.get(voice))
                        .and_then(|v| v.beats.last());
                    if let Some(first) = v.beats.first() {
                        for (index, n) in first.notes.iter().enumerate() {
                            if super::orphan(n, prev) {
                                detached.push((track, voice, index));
                            }
                        }
                    }
                }
            }
        }
        let mut to = from;
        to.beat.bar = if insert {
            at + amount - 1
        } else {
            at.min(count - amount - 1)
        };
        to.beat.beat = 0;
        if insert {
            let v = &columns.tracks[from.beat.track][amount - 1].voices[from.beat.voice];
            if !v.is_empty() {
                to.beat.beat = v.beats.len();
            }
        }
        let mut styles = crate::tempo::Styles::new();
        for (&(bar, tick), style) in &self.tempo_styles {
            if bar < at {
                styles.insert((bar, tick), style.clone());
            } else if bar >= at + delete_count {
                styles.insert((bar - delete_count + insert_count, tick), style.clone());
            }
        }
        for ((bar, tick), style) in std::mem::take(&mut columns.styles) {
            styles.insert((bar + at, tick), style);
        }
        let mut design = score.design.clone();
        if insert {
            design.insert_bars(at, insert_count);
        } else {
            design.delete_bars(at, at + amount - 1);
        }
        let mut audio = score.audio.clone();
        if let Some(sync) = &mut audio {
            if !insert {
                sync.points.retain(|p| !(at..at + amount).contains(&p.bar));
            }
            for point in &mut sync.points {
                if point.bar >= at {
                    point.bar = if insert {
                        point.bar.saturating_add(insert_count)
                    } else {
                        point.bar - amount
                    };
                }
            }
        }
        let mut lyrics = score.lyrics.clone();
        let mut verses = self.verses.clone();
        for lines in lyrics
            .iter_mut()
            .map(|l| &mut l.lines)
            .chain(verses.values_mut())
        {
            for line in lines {
                if line.text.is_empty() {
                    continue;
                }
                // When its own bar disappears, keep the text at the closest remaining bar.
                if insert && line.start_bar >= at as u32 {
                    line.start_bar = line.start_bar.saturating_add(insert_count as u32);
                } else if !insert && line.start_bar >= at as u32 {
                    line.start_bar = if line.start_bar < (at + amount) as u32 {
                        to.beat.bar as u32
                    } else {
                        line.start_bar - amount as u32
                    };
                }
            }
        }
        // A repeat sign is only valid if its source and both halves stay adjacent.
        // The actual notes are stored in the bar, so clearing the sign reveals them.
        let mut similes = Vec::new();
        for (track, t) in score.tracks.iter().enumerate() {
            for index in at.saturating_sub(1)..(at + delete_count + 4).min(count) {
                if !insert && index >= at && index < at + amount {
                    continue;
                }
                let Some(mark) = t.bars[index].simile else {
                    continue;
                };
                let (first, len) = match mark {
                    Simile::OneBar => (index, 1),
                    Simile::TwoBarsFirst => (index, 2),
                    Simile::TwoBarsSecond => (index.saturating_sub(1), 2),
                };
                if at + delete_count + len > first && at < first + len {
                    similes.push((track, index, None));
                }
            }
        }
        let mut automation: Vec<_> = std::iter::once(&score.automation)
            .chain(score.tracks.iter().map(|t| &t.automation))
            .cloned()
            .collect();
        for mix in &mut automation {
            for curve in [&mut mix.volume, &mut mix.pan] {
                curve.retain_mut(|p| {
                    if p.bar < at {
                        return true;
                    }
                    if p.bar < at + delete_count {
                        return false;
                    }
                    p.bar = p.bar - delete_count + insert_count;
                    true
                });
                // GP8 treats an isolated first downbeat as a static fader.
                if curve.len() == 1 && curve[0].at() == 0. {
                    curve.clear();
                }
            }
        }
        let defaults =
            std::iter::once([100, 0]).chain(score.tracks.iter().map(crate::tempo::fader_values));
        for ((dest, src), [volume, pan]) in automation
            .iter_mut()
            .zip(columns.mix.drain(..))
            .zip(defaults)
        {
            for (curve, mut points, value) in [
                (&mut dest.volume, src.volume, volume),
                (&mut dest.pan, src.pan, pan),
            ] {
                if points.is_empty() {
                    continue;
                }
                for p in &mut points {
                    p.bar += at;
                }
                if curve.is_empty() {
                    // Otherwise the player's first/last value extends through the whole score.
                    let base = |bar| MixPoint {
                        bar,
                        position: 0,
                        value,
                        linear: false,
                    };
                    if points[0].at() != 0. {
                        curve.push(base(0));
                    }
                    curve.extend(points);
                    if at < count {
                        curve.push(base(at + insert_count));
                    }
                } else {
                    let start = curve.partition_point(|p| p.bar < at);
                    curve.splice(start..start, points);
                }
            }
        }
        Ok(BarEdit {
            automation,
            at,
            columns,
            count: amount,
            anchor: None,
            next_anchor: None,
            from,
            to,
            design,
            styles,
            audio,
            lyrics,
            verses,
            similes,
            detached,
            pickup: score.anacrusis && at != 0,
        })
    }

    pub fn exchange_bar(&mut self, change: &mut BarEdit) -> Selection {
        let score = &mut self.score;
        let at = change.at;
        let inserting = !change.columns.masters.is_empty();
        let end = if inserting { at } else { at + change.count };
        // Splice each track once, even for a repeated paste across many bars.
        let columns = &mut change.columns;
        columns.masters = score
            .master_bars
            .splice(at..end, columns.masters.drain(..))
            .collect();
        for (track, part) in score.tracks.iter_mut().zip(&mut columns.tracks) {
            *part = track.bars.splice(at..end, part.drain(..)).collect();
        }
        let retained = if inserting { at + change.count } else { at };
        for &(track, voice, index) in &change.detached {
            score.tracks[track].bars[retained].voices[voice].beats[0].notes[index].tie ^= true;
        }
        for (track, index, sign) in &mut change.similes {
            if *index >= at {
                if inserting {
                    *index += change.count;
                } else {
                    *index -= change.count;
                }
            }
            swap(&mut score.tracks[*track].bars[*index].simile, sign);
        }
        for (current, old) in std::iter::once(&mut score.automation)
            .chain(score.tracks.iter_mut().map(|t| &mut t.automation))
            .zip(&mut change.automation)
        {
            swap(current, old);
        }
        swap(&mut self.tempo_styles, &mut change.styles);
        swap(&mut score.design, &mut change.design);
        swap(&mut score.lyrics, &mut change.lyrics);
        swap(&mut self.verses, &mut change.verses);
        for (&track, lines) in &self.verses {
            if !self.manual_lyrics.contains(&track) {
                crate::lyrics::distribute(&mut score.tracks[track], lines);
            }
        }
        swap(&mut score.audio, &mut change.audio);
        swap(&mut score.anacrusis, &mut change.pickup);
        if score
            .audio
            .as_ref()
            .is_some_and(|a| !a.beat_points.is_empty())
        {
            score.refresh_beat_sync();
        }
        swap(&mut change.from, &mut change.to);
        swap(&mut change.anchor, &mut change.next_anchor);
        self.switch(change.from.beat.track);
        change.from
    }
}
