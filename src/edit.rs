use crate::{App, Selection};
use cecilia_core::{
    Accent, Beat, DurationValue, Harmonic, Note, Slap, SlideKind, StrokeDirection, Track,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tool {
    Rest,
    Length(u32),
    Dots(u8),
    Dynamic(u8),
    Accent(Accent),
    Ghost,
    Dead,
    Slide(SlideKind),
    Natural,
    Staccato,
    Vibrato,
    WideVibrato,
    Resonance(crate::resonance::Kind),
    Hammer,
    Tap(Slap),
    Fade(cecilia_core::Fading),
    LeftTap,
    Pick(StrokeDirection),
}

pub fn clear_playing_marks(b: &mut Beat) {
    let fx = &mut b.effects;
    fx.grace = None;
    fx.set_fading(None);
    fx.vibrato = false;
    fx.wide_vibrato = false;
    fx.rasgueado = false;
    fx.rasgueado_pattern = None;
    fx.slashed = false;
    fx.barre = None;
    fx.legato = false;
    crate::stroke::set(b, None);
}

impl Tool {
    pub fn links_notes(self) -> bool {
        matches!(
            self,
            Self::Hammer | Self::Slide(SlideKind::Legato | SlideKind::Shift)
        )
    }

    pub fn linked(self, note: &Note) -> bool {
        match self {
            Self::Hammer => note.effects.hammer_pull,
            Self::Slide(kind) => note.effects.slides.contains(&kind),
            _ => false,
        }
    }

    fn accepts(self, n: &Note) -> bool {
        match self {
            Self::Resonance(_) => !n.dead,
            _ => !n.tie,
        }
    }

    pub fn articulation(self, n: &Note) -> bool {
        match self {
            Self::Accent(a) => n.accent == a,
            Self::Staccato => n.effects.staccato,
            Self::Resonance(kind) => kind.marked(n),
            _ => false,
        }
    }

    pub fn apply(self, b: &mut Beat, string: u8) {
        match self {
            Self::Rest => {
                b.notes.clear();
                b.effects.dead_slapped = false;
                b.effects.golpe = None;
                clear_playing_marks(b);
            }
            Self::Dead if b.note_on_string(string).is_none() => {
                let mut note = Note::new(string, 0);
                note.dead = true;
                note.velocity = b.dynamic_velocity();
                note.effects.tremolo_picking = crate::ornament::picking(b);
                b.notes.push(note);
            }
            Self::Length(d) => {
                if let Some(v) = DurationValue::from_denominator(d) {
                    b.duration.value = v
                }
            }
            Self::Dots(d) => b.duration.dots = if b.duration.dots == d { 0 } else { d },
            _ => return self.apply_note(b, string),
        }
        b.empty = false;
    }

    fn apply_note(self, b: &mut Beat, string: u8) {
        let Some(n) = b.notes.iter_mut().find(|n| n.string == string) else {
            return;
        };
        match self {
            Self::Length(_) | Self::Rest | Self::Dots(_) => unreachable!(),
            Self::Dynamic(_) => unreachable!("handled across beats"),
            Self::Ghost => n.ghost ^= true,
            Self::Dead => {
                if !n.tie {
                    n.dead ^= true;
                    if n.dead {
                        n.effects.trill = None;
                        n.effects.vibrato = false;
                        n.effects.wide_vibrato = false;
                        n.effects.harmonic = None;
                        n.effects.bend = None;
                    }
                }
            }
            Self::Natural => {
                if !n.tie {
                    n.dead = false;
                    n.effects.harmonic = (n.effects.harmonic != Some(Harmonic::Natural))
                        .then_some(Harmonic::Natural);
                }
            }
            Self::Slide(kind) => {
                // An incoming slide can coexist with one outgoing slide or link.
                let incoming = |k| matches!(k, SlideKind::IntoFromBelow | SlideKind::IntoFromAbove);
                let slides = &mut n.effects.slides;
                let remove = slides.contains(&kind);
                slides.retain(|s| incoming(*s) != incoming(kind));
                if !remove {
                    slides.push(kind);
                }
            }
            Self::Staccato | Self::Accent(_) => unreachable!("handled across notes"),
            Self::Vibrato | Self::WideVibrato => {
                if !n.dead {
                    let wide = self == Self::WideVibrato;
                    let fx = &mut n.effects;
                    fx.vibrato = !fx.vibrato || fx.wide_vibrato != wide;
                    fx.wide_vibrato = fx.vibrato && wide;
                }
            }
            Self::Resonance(_) => unreachable!("handled across notes"),
            Self::Hammer => n.effects.hammer_pull ^= true,
            Self::Tap(s) => b.effects.slap = if b.effects.slap == s { Slap::None } else { s },
            Self::Pick(dir) => {
                b.effects.pick_stroke = if b.effects.pick_stroke == dir {
                    StrokeDirection::None
                } else {
                    dir
                }
            }
            Self::LeftTap => n.effects.left_hand_tap ^= true,
            Self::Fade(_) => unreachable!("handled across beats"),
        }
    }
}

pub enum Change {
    Import(Vec<Change>),
    Clef(usize, usize, Option<cecilia_core::BarClef>),
    Stylesheet(Box<cecilia_core::PageSetup>, cecilia_core::FingeringStyle),
    Backing(Box<crate::backing::Edit>),
    Simile(crate::simile::Edit),
    Beaming(Vec<(cecilia_engrave::display::BeatRef, crate::beaming::Style)>),
    Pedal(usize, Vec<(usize, Vec<cecilia_core::PedalMark>)>),
    Timer(cecilia_engrave::display::BeatRef),
    BeatText(cecilia_engrave::display::BeatRef, Option<String>),
    Design(cecilia_core::design::DesignOverrides),
    Tempo(crate::tempo::Edit),
    Voices(crate::voices::VoiceEdit),
    Lyrics(crate::lyrics::LyricEdit),
    Note(Selection, Box<Beat>),
    Bar(Box<crate::document::BarEdit>),
    Staves(usize, Vec<Vec<cecilia_core::Staff>>),
    Parts(
        Vec<(usize, Track)>,
        Vec<(usize, cecilia_core::KeySignature)>,
    ),
    Tracks(Box<crate::tracks::Splice>),
    SwapTracks(usize, usize),
    TrackInfo(crate::tracks::Info),
    Notation(usize, Box<cecilia_core::MasterBar>),
    Pickup,
    FreeTime(usize, Vec<bool>),
    Feel(usize, Vec<cecilia_core::TripletFeel>),
    Key(usize, Vec<cecilia_core::KeySignature>),
    Meter(std::ops::Range<usize>, cecilia_core::TimeSignature),
    Mixer(usize, Levels),
    AutoLetRing(usize, bool),
    PlayingStyle(usize, cecilia_core::PlayingStyle),
    PianoMode(usize, bool),
    ResetMonitor {
        solo: bool,
        affected: Vec<usize>,
    },
    Info(crate::song::Edit),
}

#[derive(Clone, Copy, PartialEq)]
pub struct Levels {
    pub mute: bool,
    pub solo: bool,
    pub volume: u8,
    pub pan: u8,
    pub palm_intensity: u8,
    pub auto_brush: bool,
    pub auto_accentuation: u8,
    pub equalizer: cecilia_core::Equalizer,
}

impl From<&Track> for Levels {
    fn from(t: &Track) -> Self {
        Self {
            mute: t.mute,
            solo: t.solo,
            volume: t.midi.volume,
            pan: t.midi.pan,
            palm_intensity: t.palm_intensity,
            auto_brush: t.auto_brush,
            auto_accentuation: t.auto_accentuation,
            equalizer: t.equalizer,
        }
    }
}

pub fn can_link(source: &Note, next: &Beat) -> bool {
    !source.dead
        && next
            .note_on_string(source.string)
            .is_some_and(|n| !n.dead && !n.tie)
}

pub fn can_append(voice: &cecilia_core::Voice, bar: &cecilia_core::MasterBar) -> bool {
    let count = cecilia_core::BarCount {
        ticks: voice.ticks(),
        expected: bar.ticks(),
    };
    bar.free_time || (count.ticks < count.expected && !count.is_complete())
}

fn set_tie(beat: &mut Beat, string: u8, source: Option<&Note>) {
    let index = beat
        .notes
        .iter()
        .position(|q| q.string == string)
        .unwrap_or_else(|| {
            let mut note = Note::new(string, 0);
            note.effects.tremolo_picking = crate::ornament::picking(beat);
            beat.notes.push(note);
            beat.empty = false;
            beat.notes.len() - 1
        });
    let note = &mut beat.notes[index];
    note.tie = source.is_some();
    if let Some(prev) = source {
        note.effects.trill = None;
        note.fret = prev.fret;
        note.alter = prev.alter;
        note.effects.harmonic = prev.effects.harmonic;
        note.dead = false;
    }
}

impl App {
    pub fn articulation_state(&self, tool: Tool) -> Option<bool> {
        let single = self.selected.filter(|_| self.range_anchor.is_none());
        self.sounding_beats()
            .flat_map(|b| &b.notes)
            .filter(|n| tool.accepts(n) && single.is_none_or(|s| s.string == n.string))
            .map(|n| tool.articulation(n))
            .reduce(|a, b| a && b)
    }

    pub fn toggle_articulation(&mut self, tool: Tool) {
        let Some(remove) = self.articulation_state(tool) else {
            return;
        };
        let single = self.selected.filter(|_| self.range_anchor.is_none());
        self.edit_beats(|b| {
            for n in &mut b.notes {
                if !tool.accepts(n) || single.is_some_and(|s| s.string != n.string) {
                    continue;
                }
                match tool {
                    Tool::Staccato => n.effects.staccato = !remove,
                    Tool::Resonance(kind) => kind.set(n, !remove),
                    Tool::Accent(a) => n.accent = if remove { Accent::None } else { a },
                    _ => unreachable!(),
                }
            }
        });
    }

    pub fn slide_end_state(&self, kind: SlideKind) -> Option<bool> {
        let n = self
            .selected
            .filter(|&n| !self.playing && !self.drums() && self.doc.editable(n))?;
        if self.range_anchor.is_none() {
            let beat = self.doc.beat(n);
            if beat.effects.dead_slapped {
                return None;
            }
            if beat.notes.is_empty() && kind.is_scrape() {
                return Some(false);
            }
            return Some(
                beat.note_on_string(n.string)?
                    .effects
                    .slides
                    .contains(&kind),
            );
        }
        self.selected_beats()
            .filter(|b| !b.effects.dead_slapped)
            .filter_map(|b| b.note_on_string(n.string))
            .map(|q| q.effects.slides.contains(&kind))
            .reduce(|a, b| a && b)
    }

    pub fn toggle_slide_end(&mut self, kind: SlideKind) {
        let Some(remove) = self.slide_end_state(kind) else {
            return;
        };
        let n = self.selected.unwrap();
        let tool = Tool::Slide(kind);
        if self.range_anchor.is_none() {
            let mut beat = self.doc.beat(n).clone();
            // GPIF stores scrapes on a note, even at an otherwise empty position.
            if beat.notes.is_empty() {
                Tool::Dead.apply(&mut beat, n.string);
            }
            tool.apply(&mut beat, n.string);
            self.edit(Change::Note(n, Box::new(beat)));
        } else {
            self.edit_beats(|b| {
                if !b.effects.dead_slapped
                    && b.note_on_string(n.string)
                        .is_some_and(|q| tool.linked(q) == remove)
                {
                    tool.apply(b, n.string);
                }
            });
        }
    }

    // Keep rests in the iterator so a link can only join two adjacent selected beats.
    pub fn selected_links(&self, tool: Tool, string: u8) -> impl Iterator<Item = Option<bool>> {
        let beats = self.selected_beats();
        beats.clone().zip(beats.skip(1)).map(move |(a, b)| {
            let n = a.note_on_string(string)?;
            can_link(n, b).then(|| tool.linked(n))
        })
    }

    pub fn toggle_links(&mut self, tool: Tool, string: u8) {
        let states = self.selected_links(tool, string).collect::<Vec<_>>();
        let remove = states.iter().flatten().all(|&x| x);
        let mut states = states.into_iter();
        self.edit_beats(|beat| {
            if states.next() == Some(Some(remove)) {
                tool.apply(beat, string);
            }
        });
    }

    pub fn record(&mut self, change: Change) {
        self.revision += 1;
        if self.saved.is_some_and(|i| i > self.history.len()) {
            self.saved = None
        }
        self.redo.clear();
        self.history.push(change);
    }

    pub fn refresh(&mut self) {
        self.doc.rebuild();
        if self.playing {
            self.load_audio();
        }
    }

    pub fn beat_ties(&self) -> Option<(bool, Vec<(Selection, &Note)>)> {
        let n = self
            .selected
            .filter(|&n| !self.playing && !self.drums() && self.doc.editable(n))?;
        let b = n.beat;
        let at = self.doc.location(b)?.tick;
        let track = &self.doc.score.tracks[b.track];
        let mut targets = Vec::new();
        let mut all_tied = true;
        for (voice, part) in track.bars[b.bar].voices.iter().enumerate() {
            // Voices can subdivide the beat differently. Never tie inside a held note.
            let mut dest = n;
            if voice != b.voice {
                let mut tick = 0;
                let Some(beat) = part.beats.iter().position(|beat| {
                    let start = tick;
                    tick += beat.ticks();
                    start == at
                }) else {
                    continue;
                };
                dest.beat.voice = voice;
                dest.beat.beat = beat;
            }
            let Some(prev) = self.doc.tie_source(dest.beat) else {
                continue;
            };
            let target = self.doc.beat(dest);
            if target.effects.grace.is_some() {
                continue;
            }
            for source in prev.notes.iter().filter(|q| !q.dead) {
                let note = target.note_on_string(source.string);
                if !target.notes.is_empty()
                    && note.is_none_or(|q| {
                        q.dead
                            || q.fret != source.fret
                            || crate::harmonics::sounding_fret(q)
                                != crate::harmonics::sounding_fret(source)
                    })
                {
                    continue;
                }
                dest.string = source.string;
                all_tied &= note.is_some_and(|q| q.tie);
                targets.push((dest, source));
            }
        }
        (!targets.is_empty()).then_some((all_tied, targets))
    }

    pub fn toggle_beat_ties(&mut self) {
        let Some((remove, targets)) = self.beat_ties() else {
            self.status = "No matching pitch on the previous beat".into();
            return;
        };
        let mut changes = Vec::new();
        for group in targets.chunk_by(|a, b| a.0.beat == b.0.beat) {
            let b = group[0].0.beat;
            let mut voice = self.doc.score.tracks[b.track].bars[b.bar].voices[b.voice].clone();
            if b.beat == voice.beats.len() {
                voice.beats.push(self.doc.beat(group[0].0).clone());
            }
            let beat = &mut voice.beats[b.beat];
            for &(n, source) in group {
                set_tie(beat, n.string, (!remove).then_some(source));
            }
            changes.push((b.bar, b.voice, voice));
        }
        self.apply_beats(self.selected.unwrap(), changes);
    }

    pub fn toggle_tie(&mut self) {
        let Some(n) = self.selected.filter(|&n| self.doc.editable(n)) else {
            return;
        };
        let mut beat = self.doc.beat(n).clone();
        let source = if beat.note_on_string(n.string).is_some_and(|q| q.tie) {
            None
        } else if let Some(prev) = self.doc.previous_note(n) {
            Some(prev)
        } else {
            self.status = "No previous note to tie on this string".into();
            return;
        };
        set_tie(&mut beat, n.string, source);
        self.edit(Change::Note(n, Box::new(beat)));
    }

    pub fn step(&mut self, forward: bool) {
        let track = self.doc.track;
        let score = &self.doc.score;
        let bars = &score.tracks[track].bars;
        // During playback the edit cursor can be at the end of the range, even at EOF.
        let Some(mut n) = self.selected.filter(|_| !self.playing) else {
            if let Some(beat) = self.doc.at_playhead(self.position, self.doc.active_voice) {
                let n = Selection { beat, string: 0 };
                if self.doc.editable(n) {
                    self.focus_note(n);
                }
            }
            return;
        };
        let b = n.beat;
        let row = (self.drums() && self.input_mode() == cecilia_core::Notation::Tab)
            .then(|| self.doc.tab_row(n));
        let v = &bars[b.bar].voices[b.voice];
        if forward && b.beat + 1 < v.beats.len() {
            n.beat.beat += 1;
        } else if !forward && b.beat > 0 {
            n.beat.beat -= 1;
        } else if forward
            && b.beat < v.beats.len()
            && !v.is_empty()
            // A second right arrow on the unwritten slot still moves on to the next bar.
            && can_append(v, &score.master_bars[b.bar])
        {
            n.beat.beat += 1;
        } else if forward && b.bar + 1 == score.master_bars.len() {
            n.beat = self.doc.anchor(b);
            self.edit_bar(n, b.bar + 1, true);
            return;
        } else {
            let Some(bar) = b.bar.checked_add_signed(if forward { 1 } else { -1 }) else {
                return;
            };
            let Some(part) = bars.get(bar) else { return };
            n.beat.bar = bar;
            let Some(voice) = part.voices.get(n.beat.voice) else {
                return;
            };
            n.beat.beat = if forward {
                0
            } else {
                voice.beats.len().saturating_sub(1)
            };
        }
        if let Some(row) = row {
            n.string = self.doc.tab_string(n.beat, row);
        }
        if self.simile(n.beat.bar).is_some() {
            self.focus_simile(n.beat.bar);
        } else if self.doc.editable(n) {
            if row.is_none() && self.drums() && self.doc.fret(n).is_none() {
                n.string = self.drum_on_line(n, self.staff_line(n));
            }
            self.focus_note(n);
        }
    }

    pub fn bar_start(&self, bar: usize) -> Selection {
        Selection {
            beat: cecilia_engrave::display::BeatRef {
                track: self.doc.track,
                bar,
                voice: self.doc.active_voice,
                beat: 0,
            },
            string: 0,
        }
    }

    pub fn jump_to_bar(&mut self, bar: usize) {
        let mut n = self.bar_start(bar);
        n.string = self.selected.map_or(0, |s| s.string);
        if !self.playing && self.doc.editable(n) {
            self.focus_note(n);
        } else {
            let _ = self.update(crate::Msg::Bar(bar));
        }
    }

    pub fn current_bar_edit(&mut self, insert: bool) {
        let bar = self.bar();
        let from = self.selected.unwrap_or_else(|| self.bar_start(bar));
        self.edit_bar(from, bar, insert);
    }

    fn edit_bar(&mut self, from: Selection, at: usize, insert: bool) {
        let change = if insert {
            self.doc.insert_blank_bars(from, at, 1)
        } else {
            self.doc.cut_bars(from, at, 1)
        };
        match change {
            Ok(change) => self.edit(Change::Bar(Box::new(change))),
            Err(e) => self.status = e.into(),
        }
    }

    pub fn focus_note(&mut self, mut n: Selection) {
        if self.drums() && n.string == 0 {
            n.string = self.doc.first_string(n.beat);
        }
        self.simile_cursor = None;
        self.doc.active_voice = n.beat.voice;
        self.doc.prepare(n);
        self.pause();
        self.range_anchor = None;
        if self.selected != Some(n) {
            self.empty_line = None;
        }
        self.selected = Some(n);
        self.cache.get_mut().clear();
        if let Some(time) = self.doc.time(n.beat) {
            self.seek(time);
        } else {
            self.follow();
        }
    }

    // Key and feel changes share GP's selection-or-until-next-change scope.
    pub fn bar_scope<T: PartialEq>(
        &self,
        field: impl Fn(&cecilia_core::MasterBar) -> T,
    ) -> std::ops::Range<usize> {
        if let Some((a, b)) = self.selected_span().filter(|_| self.range_anchor.is_some()) {
            return a.beat.bar..b.beat.bar + 1;
        }
        let bars = &self.doc.score.master_bars;
        let i = self.bar();
        let value = field(&bars[i]);
        let len = bars[i..].iter().take_while(|m| field(m) == value).count();
        i..i + len
    }

    pub fn change_meter(&mut self, value: cecilia_core::TimeSignature, through: bool) {
        let start = self.bar();
        let bars = &self.doc.score.master_bars;
        let original = bars[start].time_signature;
        if value == original {
            return;
        }
        // Limit the edit to a run of the same meter so later time changes survive.
        let len = if through {
            bars[start..]
                .iter()
                .take_while(|b| b.time_signature == original)
                .count()
        } else {
            1
        };
        if self
            .doc
            .score
            .tracks
            .iter()
            .any(|track| crate::simile::splits_pair(track, start..start + len))
        {
            self.status = "Expand repeats before changing the meter".into();
            return;
        }
        if (start..start + len).any(|i| {
            !self.doc.score.variable_length(i)
                && bars[i]
                    .tempo_changes
                    .iter()
                    .any(|c| c.tick >= value.bar_ticks())
        }) {
            self.status = "Move or delete the tempo point before changing meter".into();
            return;
        }
        if (start..start + len).any(|i| {
            !self.doc.score.variable_length(i)
                && bars[i].fermatas.iter().any(|f| f.tick >= value.bar_ticks())
        }) {
            self.status = "Remove the fermata before changing meter".into();
            return;
        }
        self.edit(Change::Meter(start..start + len, value));
    }

    pub fn notation(&mut self, update: impl FnOnce(&mut cecilia_core::MasterBar)) {
        let bar = self.bar();
        let current = &self.doc.score.master_bars[bar];
        let mut next = current.clone();
        update(&mut next);
        if next != *current {
            self.edit(Change::Notation(bar, Box::new(next)));
        }
    }

    fn reflow_range(&mut self) {
        let anchor = self.range_anchor;
        self.reflow();
        self.range_anchor = anchor;
    }

    pub fn reflow(&mut self) {
        self.pause();
        // The old playback index still maps the playhead before the repeat or meter edit.
        let location = self.doc.sequence.location_at(self.position);
        self.doc.switch(self.doc.track);
        self.refresh();
        self.cache.get_mut().clear();
        self.page = 0;
        if let Some(bar) = self.simile_cursor {
            self.focus_simile(bar);
        } else if let Some(n) = self.selected {
            self.focus_note(n);
        } else if let Some(loc) = location {
            if let Some(time) = self.doc.sequence.time_of(loc) {
                self.seek(time);
            } else {
                let _ = self.update(crate::Msg::Bar(loc.bar));
            }
        }
    }

    pub fn exchange(&mut self, change: Change) -> Change {
        self.revision += 1;
        match change {
            Change::Clef(t, b, mut c) => {
                std::mem::swap(&mut self.doc.score.tracks[t].bars[b].clef, &mut c);
                self.relayout();
                Change::Clef(t, b, c)
            }
            Change::Backing(mut edit) => {
                edit.exchange(self);
                Change::Backing(edit)
            }
            Change::Voices(mut edit) => {
                self.pause();
                edit.exchange(self);
                Change::Voices(edit)
            }
            Change::Lyrics(mut edit) => {
                edit.exchange(&mut self.doc);
                self.reflow();
                Change::Lyrics(edit)
            }
            Change::Staves(start, mut staves) => {
                for (track, replacement) in
                    self.doc.score.tracks[start..].iter_mut().zip(&mut staves)
                {
                    std::mem::swap(&mut track.staves, replacement);
                }
                self.relayout();
                Change::Staves(start, staves)
            }
            Change::Parts(mut parts, mut keys) => {
                self.pause();
                for (i, track) in &mut parts {
                    let current = &mut self.doc.score.tracks[*i];
                    for n in [&mut self.selected, &mut self.range_anchor]
                        .into_iter()
                        .flatten()
                        .filter(|s| s.beat.track == *i)
                    {
                        crate::tuning::follow_note(n, current, track);
                    }
                    std::mem::swap(current, track);
                }
                for (i, key) in &mut keys {
                    std::mem::swap(&mut self.doc.score.master_bars[*i].key_signature, key);
                }
                self.refresh();
                self.relayout();
                Change::Parts(parts, keys)
            }
            Change::Import(changes) => {
                let mut reverse: Vec<_> = changes
                    .into_iter()
                    .map(|change| self.exchange(change))
                    .collect();
                reverse.reverse();
                Change::Import(reverse)
            }
            Change::Tracks(mut edit) => {
                edit.exchange(self);
                Change::Tracks(edit)
            }
            Change::SwapTracks(a, b) => {
                self.swap_tracks(a, b);
                Change::SwapTracks(a, b)
            }
            Change::TrackInfo(mut edit) => {
                edit.exchange(self);
                Change::TrackInfo(edit)
            }
            Change::Simile(mut change) => {
                change.exchange(self);
                Change::Simile(change)
            }
            Change::Bar(mut change) => {
                self.pause();
                let dest = self.doc.exchange_bar(&mut change);
                self.refresh();
                self.page = 0;
                if self.doc.editable(dest) {
                    self.focus_note(dest);
                    self.range_anchor = change.anchor;
                } else if self.simile(dest.beat.bar).is_some() {
                    self.focus_simile(dest.beat.bar);
                } else {
                    self.range_anchor = None;
                    self.selected = None;
                    self.cache.get_mut().clear();
                    self.seek(self.doc.time(dest.beat).unwrap_or(0.));
                }
                Change::Bar(change)
            }
            Change::Beaming(mut changes) => {
                for (id, style) in &mut changes {
                    style.exchange(
                        &mut self.doc.score.tracks[id.track].bars[id.bar].voices[id.voice].beats
                            [id.beat],
                    );
                }
                self.doc.sync_after_edit(
                    changes[0].0.track,
                    changes.iter().map(|(id, _)| id.bar),
                    false,
                );
                self.relayout();
                Change::Beaming(changes)
            }
            Change::Pedal(track, mut changes) => {
                for (bar, marks) in &mut changes {
                    std::mem::swap(&mut self.doc.score.tracks[track].bars[*bar].pedal, marks);
                }
                self.reflow_range();
                Change::Pedal(track, changes)
            }
            Change::Timer(id) => {
                let b = &mut self.doc.score.tracks[id.track].bars[id.bar].voices[id.voice].beats
                    [id.beat];
                b.show_timer ^= true;
                self.relayout();
                Change::Timer(id)
            }
            Change::BeatText(id, mut value) => {
                let b = &mut self.doc.score.tracks[id.track].bars[id.bar].voices[id.voice].beats
                    [id.beat];
                std::mem::swap(&mut b.text, &mut value);
                self.relayout();
                Change::BeatText(id, value)
            }
            Change::Note(n, b) => {
                self.doc.track = n.beat.track;
                // Undoing an explicit string choice must leave the empty cursor on its old pitch.
                let line = ((self.on_standard()
                    || self.input_mode() == cecilia_core::Notation::Jianpu)
                    && b.note_on_string(n.string).is_none()
                    && self.doc.fret(n).is_some())
                .then(|| self.staff_line(n));
                let row = (self.drums() && self.input_mode() == cecilia_core::Notation::Tab)
                    .then(|| self.doc.tab_row(n));
                let old = self.doc.replace(n, *b);
                if self.playing {
                    self.load_audio()
                }
                let mut focus = n;
                // Changing a drum articulation also changes its MIDI address on undo.
                if self.drums()
                    && self.doc.fret(n).is_none()
                    && let Some(q) = self
                        .doc
                        .beat(n)
                        .notes
                        .iter()
                        .find(|q| old.note_on_string(q.string).is_none())
                {
                    focus.string = q.string;
                } else if let Some(row) = row
                    && self.doc.fret(n).is_none()
                {
                    focus.string = self.doc.tab_string(n.beat, row);
                }
                self.focus_note(focus);
                if let Some(d) = line {
                    self.empty_line = Some(d);
                }
                Change::Note(n, Box::new(old))
            }
            Change::Notation(bar, mut master) => {
                std::mem::swap(&mut self.doc.score.master_bars[bar], &mut *master);
                self.reflow();
                Change::Notation(bar, master)
            }
            Change::Tempo(mut edit) => {
                edit.exchange(&mut self.doc);
                self.reflow();
                Change::Tempo(edit)
            }
            Change::Pickup => {
                self.doc.score.anacrusis ^= true;
                self.reflow_range();
                Change::Pickup
            }
            Change::FreeTime(start, mut values) => {
                for (bar, value) in self.doc.score.master_bars[start..]
                    .iter_mut()
                    .zip(&mut values)
                {
                    std::mem::swap(&mut bar.free_time, value);
                }
                self.reflow_range();
                Change::FreeTime(start, values)
            }
            Change::Feel(start, mut values) => {
                for (bar, value) in self.doc.score.master_bars[start..]
                    .iter_mut()
                    .zip(&mut values)
                {
                    std::mem::swap(&mut bar.triplet_feel, value);
                }
                self.reflow_range();
                Change::Feel(start, values)
            }
            Change::Key(start, mut keys) => {
                for (bar, key) in self.doc.score.master_bars[start..]
                    .iter_mut()
                    .zip(&mut keys)
                {
                    std::mem::swap(&mut bar.key_signature, key);
                }
                self.doc.switch(self.doc.track);
                self.cache.get_mut().clear();
                self.follow();
                Change::Key(start, keys)
            }
            Change::Meter(range, meter) => {
                let bars = &mut self.doc.score.master_bars[range.clone()];
                let old = bars[0].time_signature;
                for bar in bars {
                    bar.time_signature = meter;
                }
                self.reflow();
                Change::Meter(range, old)
            }
            Change::ResetMonitor { solo, affected } => {
                for &i in &affected {
                    let t = &mut self.doc.score.tracks[i];
                    if solo {
                        t.solo ^= true;
                    } else {
                        t.mute ^= true;
                    }
                }
                self.doc.rebuild();
                self.update_mix(None);
                Change::ResetMonitor { solo, affected }
            }
            Change::PlayingStyle(i, mut style) => {
                std::mem::swap(&mut self.doc.score.tracks[i].playing_style, &mut style);
                self.refresh();
                Change::PlayingStyle(i, style)
            }
            Change::PianoMode(i, enabled) => {
                let old = std::mem::replace(&mut self.doc.score.tracks[i].piano_mode, enabled);
                self.refresh();
                Change::PianoMode(i, old)
            }
            Change::AutoLetRing(i, enabled) => {
                let old = std::mem::replace(&mut self.doc.score.tracks[i].auto_let_ring, enabled);
                self.relayout();
                self.refresh();
                Change::AutoLetRing(i, old)
            }
            Change::Mixer(i, m) => {
                let t = &mut self.doc.score.tracks[i];
                let old = Levels::from(&*t);
                t.mute = m.mute;
                t.solo = m.solo;
                t.midi.volume = m.volume;
                t.midi.pan = m.pan;
                t.equalizer = m.equalizer;
                t.palm_intensity = m.palm_intensity;
                t.auto_brush = m.auto_brush;
                t.auto_accentuation = m.auto_accentuation;
                if m.auto_brush != old.auto_brush || m.auto_accentuation != old.auto_accentuation {
                    self.refresh();
                } else if m.mute != old.mute || m.solo != old.solo {
                    self.doc.rebuild();
                    self.update_mix(None);
                } else {
                    let seq = std::sync::Arc::make_mut(&mut self.doc.sequence);
                    if m.palm_intensity != old.palm_intensity {
                        std::sync::Arc::make_mut(&mut seq.perf).tracks[i].palm_intensity =
                            m.palm_intensity;
                    }
                    if m.equalizer != old.equalizer {
                        std::sync::Arc::make_mut(&mut seq.perf).tracks[i].equalizer = m.equalizer;
                        if self.playing
                            && let Some(p) = &self.player
                        {
                            p.set_equalizer(i, m.equalizer);
                        }
                    }
                    if (m.volume, m.pan) != (old.volume, old.pan) {
                        seq.set_levels(i, m.volume, m.pan);
                        self.update_mix(Some(i));
                    }
                }
                // Undo can run during playback even though the inspector locks this slider.
                if self.playing && m.palm_intensity != old.palm_intensity {
                    self.load_audio();
                }
                Change::Mixer(i, old)
            }
            Change::Stylesheet(mut page, mut style) => {
                std::mem::swap(&mut *page, &mut self.doc.score.page);
                std::mem::swap(&mut style, &mut self.doc.score.fingerings);
                self.relayout();
                Change::Stylesheet(page, style)
            }
            Change::Design(mut design) => {
                std::mem::swap(&mut design, &mut self.doc.score.design);
                self.relayout();
                Change::Design(design)
            }
            Change::Info(edit) => Change::Info(edit.exchange(self)),
        }
    }

    // Removing the attack makes its first continuation an attack. Keep both beats in one undo.
    fn detach_after_removal(&mut self, n: Selection, replacement: &Beat) -> bool {
        let b = n.beat;
        let bars = &self.doc.score.tracks[b.track].bars;
        let current = &bars[b.bar].voices[b.voice];
        let Some(old) = current.beats.get(b.beat) else {
            return false;
        };
        let (bar, index) = if b.beat + 1 < current.beats.len() {
            (b.bar, b.beat + 1)
        } else {
            (b.bar + 1, 0)
        };
        let Some(next) = bars
            .get(bar)
            .filter(|bar| bar.simile.is_none())
            .and_then(|bar| bar.voices[b.voice].beats.get(index))
        else {
            return false;
        };
        let detached = |note: &Note| {
            note.tie
                && old.note_on_string(note.string).is_some_and(|q| !q.dead)
                && replacement
                    .note_on_string(note.string)
                    .is_none_or(|q| q.dead)
        };
        if !next.notes.iter().any(detached) {
            return false;
        }
        let mut voice = current.clone();
        voice.beats[b.beat] = replacement.clone();
        let mut changes = vec![(b.bar, b.voice, voice)];
        if bar != b.bar {
            changes.push((bar, b.voice, bars[bar].voices[b.voice].clone()));
        }
        for note in &mut changes.last_mut().unwrap().2.beats[index].notes {
            if detached(note) {
                note.tie = false;
            }
        }
        self.apply_beats(n, changes);
        true
    }

    pub fn edit(&mut self, change: Change) {
        if let Change::Note(n, beat) = &change {
            if let Err(e) = self.doc.check_note_timing(*n, beat) {
                self.status = e.into();
                return;
            }
            if self.detach_after_removal(*n, beat) {
                return;
            }
        }
        let old = self.exchange(change);
        self.record(old);
    }

    pub fn undo(&mut self) {
        if let Some(change) = self.history.pop() {
            let old = self.exchange(change);
            self.redo.push(old);
            if !self.dirty() {
                self.clear_draft()
            }
        }
    }

    pub fn write_fret(&mut self, n: Selection, value: u8, merging: bool) -> bool {
        if self
            .doc
            .beat(n)
            .note_on_string(n.string)
            .is_some_and(|q| q.tie)
        {
            // A two-digit edit replaces the provisional digit across the entire tie chain.
            if merging {
                self.undo();
                self.redo.clear();
            }
            self.focus_note(n);
            if self.doc.fret(n) != Some(value)
                && let Err(e) = self.pitch_edit(crate::pitch::Action::Fret(value))
            {
                self.status = e.into();
                return false;
            }
            return true;
        }
        if self.doc.fret(n) == Some(value)
            && !self.doc.beat(n).effects.dead_slapped
            && self
                .doc
                .beat(n)
                .note_on_string(n.string)
                .is_some_and(|q| !q.dead)
        {
            return true;
        }
        let before = self.doc.beat(n).clone();
        if let Err(e) = self.doc.set_fret(n, value, self.language) {
            if merging {
                self.undo();
                self.redo.clear();
            }
            self.status = e;
            return false;
        }
        self.focus_note(n);
        if !merging {
            self.record(Change::Note(n, Box::new(before)))
        } else {
            self.revision += 1;
            if matches!(self.history.last(),Some(Change::Note(_,b)) if **b==*self.doc.beat(n)) {
                self.history.pop();
                if !self.dirty() {
                    self.clear_draft()
                }
            }
        }
        true
    }

    pub fn digit(&mut self, d: u8) {
        let Some(n) = self.selected else { return };
        let old = self
            .doc
            .beat(n)
            .note_on_string(n.string)
            .filter(|n| !n.dead)
            .map(|n| n.fret);
        let first = self
            .pending
            .take()
            .filter(|(_, t, _)| t.elapsed() < std::time::Duration::from_millis(self.fret_ms));
        let depth = self.history.len();
        let value = first.map_or(d, |(v, _, _)| v * 10 + d);
        let merging = first.is_some_and(|(_, _, at)| at < depth);
        if (old != Some(value) || self.doc.beat(n).effects.dead_slapped)
            && !self.write_fret(n, value, merging)
        {
            return;
        }
        if first.is_none() {
            self.pending = Some((d, iced::time::Instant::now(), depth));
        }
    }
}
