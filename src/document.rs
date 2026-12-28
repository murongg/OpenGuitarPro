mod bars;
mod files;
pub(crate) use files::{read as read_import, validate as validate_import};
mod recovery;
pub(crate) use recovery::Draft;
mod bend_marks;
mod gpif;
#[cfg(test)]
pub(crate) use gpif::read_automation;
mod page_layout;
mod print;
mod spelling;
mod stylesheet;
mod tempo_marks;
pub use bars::{BarEdit, Columns};
use cecilia_audio::{Location, Sequence};
use cecilia_core::*;
use cecilia_engrave::{Layout, Mode, Options, display::BeatRef, engrave_tracks};
use cecilia_formats as formats;
use std::{io::Write, path::Path, sync::Arc};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Selection {
    pub beat: BeatRef,
    pub string: u8,
}

pub const PAGE_WIDTH: f64 = 900.;
pub const PAGE_GAP: f32 = 12.;
pub const SCREEN_PAGE_WIDTH: f32 = 1058.;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ScoreView {
    Page,
    PageRow,
    Grid,
    PageScroll,
    Vertical,
    Horizontal,
}

impl ScoreView {
    pub fn columns(self, pages: usize, width: f32, cell: f32) -> usize {
        match self {
            Self::PageRow => pages,
            Self::Grid => (((width + PAGE_GAP) / (cell + PAGE_GAP)) as usize).clamp(1, pages),
            _ => 1,
        }
    }

    pub fn uses_design(self) -> bool {
        self.paged() || self == Self::PageScroll
    }

    pub fn paged(self) -> bool {
        matches!(self, Self::Page | Self::PageRow | Self::Grid)
    }
}

impl std::fmt::Display for ScoreView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Page => "Pages",
            Self::PageRow => "Page row",
            Self::Grid => "Grid",
            Self::PageScroll => "Scroll",
            Self::Vertical => "Continuous",
            Self::Horizontal => "Single line",
        })
    }
}

pub struct Document {
    source: Option<files::Source>,
    pub view: ScoreView,
    pub score: Score,
    pub tempo_styles: crate::tempo::Styles,
    stylesheet: stylesheet::Sheet,
    pub verses: crate::lyrics::Verses,
    pub concert: bool,
    pub diagrams: crate::chord::Style,
    pub stack_numbers: bool,
    pub show_lyrics: bool,
    pub manual_lyrics: std::collections::BTreeSet<usize>,
    pub chords: Vec<Chord>,
    pub track: usize,
    pub zoom: u16,
    pub motion: Option<crate::sheet::Zoom>,
    pub active_voice: usize,
    pub multi_voice: bool,
    pub multitrack: bool,
    pub hidden_tracks: std::collections::BTreeSet<usize>,
    pub layout: Layout,
    pub sequence: Arc<Sequence>,
    pub fixed_bpm: Option<u16>,
    timer_sequence: std::sync::OnceLock<Arc<Sequence>>,
    draft: Beat,
}

pub fn orphan(n: &Note, previous: Option<&Beat>) -> bool {
    n.tie
        && previous
            .and_then(|q| q.note_on_string(n.string))
            .is_none_or(|q| q.dead || q.fret != n.fret)
}

fn fretted_notes(score: &Score) -> impl Iterator<Item = &Note> {
    score
        .tracks
        .iter()
        .filter(|track| track.kind == TrackKind::Fretted)
        .flat_map(|t| &t.bars)
        .flat_map(|b| &b.voices)
        .flat_map(|v| &v.beats)
        .flat_map(|b| &b.notes)
}

fn beat_annotations(
    score: &Score,
) -> impl Iterator<Item = (BeatRef, Option<&str>, bool, crate::beaming::Style)> {
    score.tracks.iter().enumerate().flat_map(|(ti, t)| {
        t.bars.iter().enumerate().flat_map(move |(bi, b)| {
            b.voices.iter().enumerate().flat_map(move |(vi, v)| {
                v.beats.iter().enumerate().filter_map(move |(i, q)| {
                    let text = q.text.as_deref().filter(|s| !s.is_empty());
                    let style = crate::beaming::Style::read(q);
                    (text.is_some() || q.show_timer || style != Default::default()).then_some((
                        BeatRef {
                            track: ti,
                            bar: bi,
                            voice: vi,
                            beat: i,
                        },
                        text,
                        q.show_timer,
                        style,
                    ))
                })
            })
        })
    })
}

fn effect_marks(
    score: &Score,
) -> impl Iterator<
    Item = (
        BeatRef,
        Option<&Bend>,
        Option<cecilia_core::Wah>,
        Option<cecilia_core::Golpe>,
        bool,
    ),
> {
    score.tracks.iter().enumerate().flat_map(|(track, t)| {
        t.bars.iter().enumerate().flat_map(move |(bar, b)| {
            b.voices.iter().enumerate().flat_map(move |(voice, v)| {
                v.beats
                    .iter()
                    .filter(|b| !b.empty)
                    .enumerate()
                    .filter_map(move |(beat, b)| {
                        let fx = &b.effects;
                        (fx.tremolo_bar.is_some()
                            || fx.wah.is_some()
                            || fx.golpe.is_some()
                            || fx.dead_slapped)
                            .then_some((
                                BeatRef {
                                    track,
                                    bar,
                                    voice,
                                    beat,
                                },
                                fx.tremolo_bar.as_ref(),
                                fx.wah,
                                fx.golpe,
                                fx.dead_slapped,
                            ))
                    })
            })
        })
    })
}

fn bends(score: &Score) -> impl Iterator<Item = (u8, &Bend)> {
    fretted_notes(score).filter_map(|n| Some((n.string, n.effects.bend.as_ref()?)))
}

#[derive(Clone, Copy, PartialEq)]
enum BeatLookup {
    Written,
    Playhead,
    Instrument,
}

fn playback_sequence(doc: &Document, live: bool, fixed_bpm: Option<u16>) -> Arc<Sequence> {
    let score = &doc.score;
    // Cecilia plays the written fret. Only transpose the playback copy, never the TAB.
    let mut playback;
    use crate::harmonics::sounding_fret;
    let needs_pitch = fretted_notes(score).any(|n| sounding_fret(n) != n.fret);
    let ramps = doc.tempo_styles.values().any(|s| s.linear);
    let adjust_timing = crate::grace::present(score)
        || score
            .master_bars
            .iter()
            .any(|b| b.triplet_feel != TripletFeel::None);
    let holds = score.master_bars.iter().any(|m| !m.fermatas.is_empty());
    let source = if needs_pitch || ramps || adjust_timing || fixed_bpm.is_some() || holds {
        playback = score.clone();
        if adjust_timing {
            crate::rhythm::perform(&mut playback);
        }
        if let Some(bpm) = fixed_bpm {
            playback.tempo = u32::from(bpm);
            for bar in &mut playback.master_bars {
                bar.tempo_changes.clear();
            }
        } else if ramps {
            crate::tempo::interpolate(doc, &mut playback);
        }
        if holds {
            crate::fermata::perform(score, &mut playback);
        }
        for n in playback
            .tracks
            .iter_mut()
            .filter(|t| t.kind == TrackKind::Fretted)
            .flat_map(|t| &mut t.bars)
            .flat_map(|b| &mut b.voices)
            .flat_map(|v| &mut v.beats)
            .flat_map(|b| &mut b.notes)
        {
            n.fret = sounding_fret(n);
        }
        &playback
    } else {
        score
    };
    let mut options = cecilia_audio::SequenceOptions {
        score_clock: score.audio.as_ref().is_some_and(|a| a.embedded.is_some()),
        ..Default::default()
    };
    if live {
        // Muted tracks keep their clock and string phase so unmuting needs no seek.
        options.muted = vec![false; score.tracks.len()];
    }
    Arc::new(Sequence::build(source, &options))
}

impl LayoutTarget {
    fn staff_space(self, score: &Score, zoom: u8) -> f64 {
        match self {
            Self::Screen(_) => 6.5 * f64::from(zoom) / 100. * score.page.spacing.factor(),
            Self::Paper | Self::Excerpt => {
                cecilia_engrave::layout::mm_to_pt(1) * 1.5 * score.page.spacing.factor()
            }
        }
    }
}

#[derive(Clone, Copy)]
enum LayoutTarget {
    Screen(ScoreView),
    Paper,
    Excerpt,
}

fn base_layout(
    score: &Score,
    tracks: &[usize],
    zoom: u8,
    view: LayoutTarget,
    automatic_widths: bool,
    base: Options,
) -> Layout {
    let sp = view.staff_space(score, zoom);
    let paper = crate::paper::safe(&score.page);
    let base = Options {
        sp,
        preserve_drum_voices: true,
        every_bar_number: true,
        ..base
    };
    let LayoutTarget::Screen(view) = view else {
        let mut options = base.for_page(&paper);
        // Leave room for running text when the physical page has no blank margin.
        if matches!(view, LayoutTarget::Paper)
            && let Some(margins) = &mut options.margins
        {
            use cecilia_core::captions::{footers, headers};
            let visible = |ids: &[cecilia_core::captions::Slot], page| {
                ids.iter()
                    .filter(|&&id| !paper.captions.render(id, &score.meta, page, 3).is_empty())
                    .count() as f64
            };
            for page in 1..=3 {
                if page > 1 {
                    margins[2] = margins[2].max(10. * visible(headers(page), page));
                }
                margins[3] = margins[3].max(10. * visible(footers(page), page));
            }
        }
        if matches!(view, LayoutTarget::Excerpt) {
            options.mode = Mode::PageScroll {
                width: cecilia_engrave::layout::mm_to_pt(paper.width),
            };
            options.page_numbers = false;
        }
        return engrave_tracks(score, tracks, &options);
    };
    let unit = PAGE_WIDTH / 210.;
    let width = unit * f64::from(paper.width);
    let mut margins = [32., 32., 32., 12.];
    if view.uses_design() {
        // The screen reserves extra space outside the staff for its interactive header and footer.
        // Interpolate down to zero so small nonzero margins never collapse to the same position.
        for (x, (actual, base)) in margins.iter_mut().zip([
            (paper.margin_left, 10.),
            (paper.margin_right, 10.),
            (paper.margin_top, 15.),
            (paper.margin_bottom, 10.),
        ]) {
            let mm = f64::from(actual);
            if mm < base {
                *x *= mm / base;
            } else {
                *x += (mm - base) * unit;
            }
        }
    }
    let options = Options {
        mode: match view {
            ScoreView::Page | ScoreView::PageRow | ScoreView::Grid => Mode::Page {
                width,
                // The viewport scrolls over the sheet. Its height must not set page breaks.
                height: unit * f64::from(paper.height),
            },
            ScoreView::PageScroll => Mode::PageScroll { width },
            ScoreView::Vertical => Mode::Vertical { width: PAGE_WIDTH },
            ScoreView::Horizontal => Mode::Horizontal,
        },
        margins: Some(margins),
        header: false,
        page_numbers: false,
        incomplete_bars: Some(cecilia_engrave::display::Color::rgb(226, 49, 54)),
        blocked_frets: Some(cecilia_engrave::display::Color::rgb(226, 49, 54)),
        ..base
    };
    let layout = engrave_tracks(score, tracks, &options);
    // Give a short first line room for input without saving manual widths in the file.
    if let [sys] = layout.systems.as_slice()
        && !sys.stretched
        && automatic_widths
        && view.uses_design()
        && sys.bars <= 4
    {
        let width = sys.x1 - sys.x0;
        let target = (sys.bars as f64 * 225.)
            .min(800.)
            .min(layout.pages[0].width - margins[1] - sys.x0);
        if width < target {
            let mut preview = score.clone();
            for i in sys.range() {
                preview.design.set_width(i, (1000. * target / width) as u32);
            }
            return engrave_tracks(&preview, tracks, &options);
        }
    }
    layout
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Instrument {
    Steel,
    Nylon,
    Electric,
    Bass,
    Drums,
}

impl Instrument {
    pub fn identify(t: &Track) -> Option<Self> {
        if t.is_percussion() {
            return Some(Self::Drums);
        }
        match t.midi.program {
            24 => Some(Self::Nylon),
            25 => Some(Self::Steel),
            26..=31 => Some(Self::Electric),
            32..=39 => Some(Self::Bass),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Steel => "Steel Guitar",
            Self::Nylon => "Nylon Guitar",
            Self::Electric => "Electric Guitar",
            Self::Bass => "Bass",
            Self::Drums => "Drums",
        }
    }

    pub fn track(self) -> Track {
        let mut track = Track {
            name: self.name().into(),
            strings: if self == Self::Bass {
                vec![43, 38, 33, 28]
            } else {
                vec![64, 59, 55, 50, 45, 40]
            },
            fret_count: 24,
            ..Track::default()
        };
        track.midi.program = match self {
            Self::Steel => 25,
            Self::Nylon => 24,
            Self::Electric => 27,
            Self::Bass => 33,
            Self::Drums => {
                track.kind = TrackKind::Drums;
                track.strings = vec![0; 6];
                track.fret_count = 0;
                track.midi.channel = 9;
                track.midi.effect_channel = 9;
                0
            }
        };
        track
    }
}

impl Document {
    pub fn prepare_track(&self, track: &mut Track) -> Result<(), String> {
        self.assign_channel(track)?;
        track.bars = vec![Self::empty_bar(Duration::default()); self.score.master_bars.len()];
        Ok(())
    }

    pub fn assign_channel(&self, track: &mut Track) -> Result<(), String> {
        if track.is_percussion() {
            track.midi.channel = 9;
            track.midi.effect_channel = 9;
            return Ok(());
        }
        // GP exports use sixteen MIDI channels, with channel ten reserved for drums.
        let mut free = (0..16).filter(|&c| {
            c != 9
                && self
                    .score
                    .tracks
                    .iter()
                    .all(|t| t.midi.channel != c && t.midi.effect_channel != c)
        });
        track.midi.channel = free.next().ok_or("No free MIDI channels")?;
        track.midi.effect_channel = free.next().unwrap_or(track.midi.channel);
        Ok(())
    }

    fn empty_bar(duration: Duration) -> Bar {
        let beat = Beat {
            empty: true,
            duration,
            ..Beat::default()
        };
        Bar {
            voices: vec![Voice { beats: vec![beat] }; MAX_VOICES],
            ..Bar::default()
        }
    }

    pub fn blank(mut track: Track) -> Self {
        track.bars.push(Self::empty_bar(Duration::default()));
        Self::new(Score {
            tempo: 120,
            master_bars: vec![MasterBar::default()],
            tracks: vec![track],
            ..Score::default()
        })
        .expect("valid blank score")
    }

    pub fn exercise() -> Self {
        let mut track = Instrument::Steel.track();
        track.name = "Acoustic Guitar".into();
        for string in [0, 1, 2, 3, 4, 5, 4, 3] {
            let beats = (1..=4)
                .chain((1..=4).rev())
                .map(|fret| Beat {
                    duration: Duration::new(DurationValue::Eighth),
                    notes: vec![Note::new(string, fret)],
                    ..Beat::default()
                })
                .collect();
            track.bars.push(Bar {
                voices: vec![Voice { beats }],
                ..Bar::default()
            });
        }
        let mut bars = vec![MasterBar::default(); track.bars.len()];
        for (i, letter, title) in [(0, "A", "Warm-up"), (4, "B", "Return")] {
            bars[i].marker = Some(Marker {
                letter: letter.into(),
                title: title.into(),
                color: Color::default(),
            });
        }
        let mut tracks = vec![track];
        for (name, channel, strings) in [
            ("Electric Guitar", 2, vec![64, 59, 55, 50, 45, 40]),
            ("Bass", 4, vec![43, 38, 33, 28]),
            ("Finger Exercise", 6, vec![64, 59, 55, 50, 45, 40]),
        ] {
            let mut part = tracks[0].clone();
            part.mute = true;
            part.name = name.into();
            part.midi.channel = channel;
            part.midi.effect_channel = channel + 1;
            part.midi.program = if channel == 4 { 33 } else { 27 };
            part.strings = strings;
            for (i, bar) in part.bars.iter_mut().enumerate() {
                for beat in &mut bar.voices[0].beats {
                    if (channel == 2 && i < 2) || (channel == 6 && i < 4) {
                        beat.notes.clear();
                    } else {
                        let n = &mut beat.notes[0];
                        n.string %= part.strings.len() as u8;
                        if channel == 6 {
                            n.fret += 4;
                        }
                    }
                }
            }
            tracks.push(part);
        }
        for (i, track) in tracks.iter_mut().enumerate() {
            track.color = crate::tracks::palette_color(i);
        }
        Self::new(Score {
            meta: Metadata {
                title: "Chromatic warm-up".into(),
                ..Metadata::default()
            },
            tempo: 96,
            master_bars: bars,
            tracks,
            ..Score::default()
        })
        .expect("valid built-in exercise")
    }

    pub fn open(path: &Path) -> Result<Self, String> {
        let data = files::read(path)?;
        std::panic::catch_unwind(|| {
            let (score, verses, styles, stylesheet) =
                gpif::read(&data, path).map_err(|e| e.to_string())?;
            let mut doc = Self::restore(score, verses, styles, stylesheet)?;
            doc.source = files::Source::opened(path, &data, &doc.score);
            Ok(doc)
        })
        .map_err(|_| "Damaged score file".to_string())?
    }

    fn restore(
        score: Score,
        verses: crate::lyrics::Verses,
        styles: crate::tempo::Styles,
        stylesheet: stylesheet::Sheet,
    ) -> Result<Self, String> {
        files::validate(&score)?;
        let mut doc = Self::with_styles(score, styles)?;
        for (&i, lines) in &verses {
            let track = doc
                .score
                .tracks
                .get(i)
                .ok_or("Lyrics refer to a missing track")?;
            if crate::lyrics::manual(track, lines) {
                doc.manual_lyrics.insert(i);
            }
        }
        doc.stylesheet = stylesheet;
        doc.verses = verses;
        Ok(doc)
    }

    pub(crate) fn new(score: Score) -> Result<Self, String> {
        Self::with_styles(score, Default::default())
    }
    fn with_styles(mut score: Score, tempo_styles: crate::tempo::Styles) -> Result<Self, String> {
        if score.master_bars.is_empty() {
            return Err("The score has no bars".into());
        }
        let track = score
            .tracks
            .iter()
            .position(crate::tracks::editable)
            .ok_or("No fretted or drum track")?;
        // An empty beat gives the engraver a cursor position but contributes no time.
        // Normalize once so changing voices never writes music or changes undo state.
        for part in score
            .tracks
            .iter_mut()
            .filter(|t| crate::tracks::editable(t))
        {
            if part.is_percussion() {
                crate::drums::prepare(part);
            }
            for bar in &mut part.bars {
                if bar.voices.len() < MAX_VOICES {
                    bar.voices.resize_with(MAX_VOICES, Voice::default);
                }
                for v in &mut bar.voices {
                    if v.beats.is_empty() {
                        v.beats.push(Beat {
                            empty: true,
                            ..Beat::default()
                        });
                    }
                }
            }
        }
        let mut doc = Self {
            source: None,
            tempo_styles,
            stylesheet: Default::default(),
            verses: Default::default(),
            concert: false,
            stack_numbers: false,
            diagrams: Default::default(),
            show_lyrics: true,
            manual_lyrics: Default::default(),
            active_voice: 0,
            multi_voice: false,
            multitrack: false,
            hidden_tracks: Default::default(),
            view: ScoreView::Page,
            layout: Layout::default(),
            chords: crate::chord::collection(&score.tracks[track]),
            zoom: 100,
            motion: None,
            draft: Beat {
                empty: true,
                ..Beat::default()
            },
            sequence: Arc::default(),
            fixed_bpm: None,
            timer_sequence: Default::default(),
            score,
            track,
        };
        doc.rebuild_score();
        Ok(doc)
    }

    pub fn staff_space(&self) -> f64 {
        LayoutTarget::Screen(self.view).staff_space(&self.score, self.layout_zoom())
    }

    pub fn layout_zoom(&self) -> u8 {
        // A paper view magnifies the engraved page without changing breaks or design coordinates.
        if self.view.uses_design() {
            100
        } else {
            self.zoom.clamp(60, 150) as u8
        }
    }

    pub fn page_zoom(&self) -> f32 {
        if self.view.uses_design() {
            self.motion
                .map_or(self.zoom as f32 / 100., |motion| motion.shown)
        } else {
            1.
        }
    }

    pub fn paper_width(&self) -> f32 {
        self.layout.pages[0].width as f32 * (SCREEN_PAGE_WIDTH / PAGE_WIDTH as f32)
    }

    pub fn sheet_scale(&self, width: f32) -> f32 {
        if self.view.uses_design() {
            // Guitar Pro displays a page about 529 logical pixels wide at 50%.
            SCREEN_PAGE_WIDTH * self.page_zoom() / PAGE_WIDTH as f32
        } else {
            width / PAGE_WIDTH as f32 * (self.zoom as f32 / self.layout_zoom() as f32)
        }
    }

    pub fn scrolls_x(&self) -> bool {
        self.view.uses_design()
            || self.view == ScoreView::Horizontal
            || self.zoom > self.layout_zoom() as u16
    }

    pub fn switch(&mut self, track: usize) {
        if self.multitrack {
            self.hidden_tracks.remove(&track);
        }
        self.activate(track);
        self.layout = self.engrave(LayoutTarget::Screen(self.view), self.layout_zoom());
    }

    fn engrave(&self, view: LayoutTarget, zoom: u8) -> Layout {
        let mut layout = self.notation(view, zoom);
        self.update_timers(&mut layout);
        layout
    }

    fn notation(&self, view: LayoutTarget, zoom: u8) -> Layout {
        let tracks = if self.multitrack {
            (0..self.score.tracks.len())
                .filter(|i| !self.hidden_tracks.contains(i))
                .collect::<Vec<_>>()
        } else {
            vec![self.track]
        };
        let mut layout = bend_marks::layout(self, &tracks, zoom, view);
        let sp = view.staff_space(&self.score, zoom);
        tempo_marks::draw(self, &mut layout, sp);
        crate::rhythm::engrave(&mut layout, &self.score.master_bars, sp as f32);
        layout
    }

    fn activate(&mut self, track: usize) {
        self.chords = crate::chord::collection(&self.score.tracks[track]);
        self.track = track;
    }

    pub fn select_staff(&mut self, n: Selection) -> bool {
        if !self.editable_on_staff(n) {
            return false;
        }
        if self.track != n.beat.track {
            self.activate(n.beat.track);
        }
        true
    }

    // Header entries are unique per track. Resolve the clicked shape only on demand,
    // and compare ticks across voices rather than comparing their beat indices.
    pub fn chord_target(&self, index: usize, selected: Option<Selection>) -> Option<Selection> {
        let shape = self.chords.get(index).filter(|c| c.shows_diagram())?;
        if let Some(n) = selected
            && n.beat.track == self.track
            && self.editable_on_staff(n)
            && self.beat(n).chord.as_ref() == Some(shape)
        {
            return Some(n);
        }
        for (bar, b) in self.score.tracks[self.track].bars.iter().enumerate() {
            if b.simile.is_some() {
                continue;
            }
            let first = b
                .voices
                .iter()
                .enumerate()
                .filter_map(|(voice, v)| {
                    let beat = v
                        .beats
                        .iter()
                        .position(|b| !b.empty && b.chord.as_ref() == Some(shape))?;
                    let id = BeatRef {
                        track: self.track,
                        bar,
                        voice,
                        beat,
                    };
                    let n = Selection {
                        beat: id,
                        string: self.first_string(id),
                    };
                    self.editable_on_staff(n)
                        .then_some((self.location(id)?.tick, n))
                })
                .min_by_key(|(tick, n)| (*tick, n.beat.voice != self.active_voice));
            if let Some((_, n)) = first {
                return Some(n);
            }
        }
        None
    }

    pub fn first_string(&self, beat: BeatRef) -> u8 {
        self.voice(beat)
            .and_then(|v| v.beats.get(beat.beat))
            .and_then(|b| b.notes.iter().map(|n| n.string).min())
            .unwrap_or_else(|| {
                if self.score.tracks[beat.track].is_percussion() {
                    38
                } else {
                    0
                }
            })
    }

    // Read the actual engraved bounds, including displaced seconds and scaled grace notes.
    pub fn heads<'a>(
        &'a self,
        page: usize,
        accept: impl Fn(Selection, usize, kurbo::Point) -> bool + Copy + 'a,
    ) -> impl Iterator<Item = (Selection, kurbo::Rect)> + 'a {
        use cecilia_engrave::{
            display::{Item, MarkKind},
            fonts::fonts,
        };
        self.layout.pages.get(page).into_iter().flat_map(move |p| {
            p.marks.iter().filter_map(move |m| {
                if m.kind != MarkKind::Body {
                    return None;
                }
                let Item::Glyph {
                    at, font, ch, size, ..
                } = p.items[m.item]
                else {
                    return None;
                };
                let n = Selection {
                    beat: m.beat,
                    string: m.string,
                };
                if !accept(n, m.staff, at) {
                    return None;
                }
                Some((n, fonts().bbox(font, ch, size) + at.to_vec2()))
            })
        })
    }

    pub fn pick(&self, page: usize, point: kurbo::Point) -> Option<Selection> {
        let active = |b: BeatRef| {
            b.voice
                == if b.track == self.track {
                    self.active_voice
                } else {
                    0
                }
        };
        let eligible = |n: Selection| {
            self.editable_on_staff(n)
                && (active(n.beat) || self.multi_voice && self.fret(n).is_some())
        };
        if let Some((id, _, _)) = self
            .layout
            .pages
            .get(page)?
            .timers
            .iter()
            .find(|(_, _, r)| r.contains(point))
        {
            let n = Selection {
                beat: *id,
                string: self.first_string(*id),
            };
            return self.editable_on_staff(n).then_some(n);
        }
        // High and low ledger lines can lie entirely outside the staff's beat rectangle.
        let radius = self.staff_space() * 1.15;
        let head = self
            .heads(page, |n, _, at| {
                (at.x - point.x).abs() < radius * 3.
                    && (at.y - point.y).abs() < radius * 2.
                    && eligible(n)
            })
            .filter(|(_, rect)| rect.inflate(radius * 0.45, radius * 0.45).contains(point))
            .min_by(|(n, a), (m, b)| {
                a.center()
                    .distance(point)
                    .total_cmp(&b.center().distance(point))
                    .then_with(|| active(m.beat).cmp(&active(n.beat)))
                    .then(n.string.cmp(&m.string))
            });
        if let Some((n, _)) = head {
            return Some(n);
        }
        self.layout
            .pages
            .get(page)?
            .hits
            .iter()
            .filter(|h| h.rect.contains(point))
            .filter_map(|h| {
                let string = match h.string {
                    Some(s) => self.tab_string(h.beat, s),
                    None if self.layout.beats.get(&h.beat)?.strings(h.staff).is_none() => {
                        self.first_string(h.beat)
                    }
                    None => return None,
                };
                let n = Selection {
                    beat: h.beat,
                    string,
                };
                eligible(n).then_some(n)
            })
            .max_by_key(|n| (self.fret(*n).is_some(), active(n.beat)))
    }

    fn voice(&self, b: BeatRef) -> Option<&Voice> {
        self.score
            .tracks
            .get(b.track)?
            .bars
            .get(b.bar)?
            .voices
            .get(b.voice)
    }

    pub fn previous_beat(&self, mut b: BeatRef) -> Option<&Beat> {
        if b.beat > 0 {
            return self.voice(b)?.beats.get(b.beat - 1);
        }
        b.bar = b.bar.checked_sub(1)?;
        let bar = self.score.tracks[b.track].bars.get(b.bar)?;
        if bar.simile.is_some() {
            return None;
        }
        self.voice(b)?.beats.last()
    }

    pub fn tie_source(&self, b: BeatRef) -> Option<&Beat> {
        if b.beat == 0 {
            let bar = b.bar.checked_sub(1)?;
            // A short voice leaves a silent gap before the next downbeat.
            if self.voice(BeatRef { bar, ..b })?.ticks() != self.score.played_ticks(bar) {
                return None;
            }
        }
        self.previous_beat(b).filter(|beat| beat.ticks() != 0)
    }

    pub fn tie_head(&self, mut n: Selection) -> Result<Selection, &'static str> {
        while let Some(note) = self.beat(n).note_on_string(n.string).filter(|q| q.tie) {
            if self
                .previous_note(n)
                .is_none_or(|prev| prev.fret != note.fret)
            {
                return Err("No matching note on this string. Remove the tie first.");
            }
            if n.beat.beat == 0 {
                n.beat.bar -= 1;
                n.beat.beat = self.voice(n.beat).unwrap().beats.len();
            }
            n.beat.beat -= 1;
        }
        Ok(n)
    }

    pub fn previous_note(&self, n: Selection) -> Option<&Note> {
        self.tie_source(n.beat)?
            .note_on_string(n.string)
            .filter(|q| !q.dead)
    }

    pub fn fret(&self, n: Selection) -> Option<u8> {
        self.voice(n.beat)?
            .beats
            .get(n.beat.beat)?
            .note_on_string(n.string)
            .map(|x| x.fret)
    }

    pub fn editable(&self, n: Selection) -> bool {
        n.beat.track == self.track && self.editable_on_staff(n)
    }

    fn editable_on_staff(&self, n: Selection) -> bool {
        let b = n.beat;
        let Some(t) = self.score.tracks.get(b.track) else {
            return false;
        };
        (if t.is_percussion() {
            self.drum_cursor_valid(n)
        } else {
            t.kind == TrackKind::Fretted && (n.string as usize) < t.strings.len()
        }) && t.bars.get(b.bar).is_some_and(|bar| bar.simile.is_none())
            && self.voice(b).is_some_and(|v| b.beat <= v.beats.len())
            && self.layout.beats.contains_key(&self.anchor(b))
    }

    // The next position in an unfinished bar is a caret, not a rest in the saved score.
    pub fn anchor(&self, mut b: BeatRef) -> BeatRef {
        if self
            .voice(b)
            .is_some_and(|v| b.beat == v.beats.len() && b.beat > 0)
        {
            b.beat -= 1;
        }
        b
    }

    pub fn beat(&self, n: Selection) -> &Beat {
        self.voice(n.beat)
            .unwrap()
            .beats
            .get(n.beat.beat)
            .unwrap_or(&self.draft)
    }

    pub fn prepare(&mut self, n: Selection) {
        let anchor = self.anchor(n.beat);
        if anchor != n.beat {
            self.draft.duration = self.beat(Selection { beat: anchor, ..n }).duration;
        }
    }

    pub fn replace(&mut self, n: Selection, beat: Beat) -> Beat {
        let b = n.beat;
        let beats = &mut self.score.tracks[b.track].bars[b.bar].voices[b.voice].beats;
        let singing = lyrics::sings(&beat);
        let old = if b.beat == beats.len() {
            beats.push(beat);
            self.draft.clone()
        } else if beat.empty && b.beat > 0 && b.beat + 1 == beats.len() {
            // Only the first empty beat is a real placeholder in a blank voice.
            beats.pop().unwrap()
        } else {
            std::mem::replace(&mut beats[b.beat], beat)
        };
        let mut last = b.bar;
        // replace also handles undo/redo. Keep a tie chain at the source pitch so
        // playback merges the notes instead of picking each continuation again.
        if let Some(source) = old.note_on_string(n.string)
            && let Some(changed) = self.beat(n).note_on_string(n.string)
            && (changed.fret != source.fret || changed.effects.harmonic != source.effects.harmonic)
        {
            let (fret, alter, harmonic) = (changed.fret, changed.alter, changed.effects.harmonic);
            let bars = &mut self.score.tracks[b.track].bars[b.bar..];
            for (offset, next) in bars
                .iter_mut()
                .take_while(|bar| bar.simile.is_none())
                .enumerate()
                .flat_map(|(offset, bar)| {
                    bar.voices[b.voice]
                        .beats
                        .iter_mut()
                        .map(move |beat| (offset, beat))
                })
                .skip(b.beat + 1)
            {
                let Some(note) = next
                    .notes
                    .iter_mut()
                    .find(|q| q.string == n.string && q.tie && q.fret == source.fret)
                else {
                    break;
                };
                note.fret = fret;
                note.alter = alter;
                if note.effects.harmonic == source.effects.harmonic {
                    note.effects.harmonic = harmonic;
                }
                last = b.bar + offset;
            }
        }
        self.sync_after_edit(
            b.track,
            b.bar..=last,
            b.voice == 0 && singing != lyrics::sings(&old),
        );
        if self.multitrack {
            self.hidden_tracks.remove(&b.track);
        }
        self.activate(b.track);
        self.rebuild_score();
        old
    }

    fn rebuild_score(&mut self) {
        let notation = || self.notation(LayoutTarget::Screen(self.view), self.layout_zoom());
        let playback = || playback_sequence(self, false, self.fixed_bpm);
        // Both jobs read the same score. Timer labels must use the new performance.
        let (mut layout, seq) = if self.score.master_bars.len() >= 128 {
            std::thread::scope(|s| {
                let worker = s.spawn(playback);
                (
                    notation(),
                    worker
                        .join()
                        .unwrap_or_else(|e| std::panic::resume_unwind(e)),
                )
            })
        } else {
            (notation(), playback())
        };
        self.sequence = seq;
        self.timer_sequence.take();
        self.update_timers(&mut layout);
        self.layout = layout;
    }

    pub fn rebuild(&mut self) {
        self.sequence = playback_sequence(self, false, self.fixed_bpm);
        self.timer_sequence.take();
        let mut layout = std::mem::take(&mut self.layout);
        self.update_timers(&mut layout);
        self.layout = layout;
    }

    fn timer_ms(&self, beat: BeatRef) -> Option<u64> {
        // Printed and exported GPIF timers always use the written tempo, even during practice.
        let seq = if self.fixed_bpm.is_some() {
            self.timer_sequence
                .get_or_init(|| playback_sequence(self, false, None))
        } else {
            &self.sequence
        };
        seq.time_of(self.performed(beat, self.location(beat)?))
            .map(|t| (t * 1000.).round() as u64)
    }

    fn update_timers(&self, layout: &mut Layout) {
        // Layout and playback can be rebuilt independently. A skipped ending has no onset.
        for page in &mut layout.pages {
            for &(id, item, _) in &page.timers {
                let seconds = self.timer_ms(id).map(|ms| ms / 1000);
                if let cecilia_engrave::display::Item::Text { text, .. } = &mut page.items[item] {
                    *text = seconds
                        .map_or_else(|| "–:––".into(), |s| format!("{}:{:02}", s / 60, s % 60));
                }
            }
        }
    }

    pub fn entry_velocity(&self, n: Selection) -> u8 {
        let b = n.beat;
        let beat = self.beat(n);
        if beat.dynamic.is_none() && beat.notes.is_empty() {
            return self.score.tracks[b.track]
                .previous_velocity(b.bar, b.voice, b.beat)
                .unwrap_or(DEFAULT_VELOCITY);
        }
        beat.dynamic_velocity()
    }

    pub fn set_fret(
        &mut self,
        n: Selection,
        fret: u8,
        lang: crate::locale::Language,
    ) -> Result<(), String> {
        let t = &self.score.tracks[self.track];
        if !self.editable(n) {
            return Err("Select a note again".into());
        }
        let max = t.available_frets();
        if fret > max {
            return Err(lang.format("Fret range 0–{max}", &[format_args!("{max}")]));
        }
        let mut beat = self.beat(n).clone();
        if let Some(note) = beat.notes.iter_mut().find(|x| x.string == n.string) {
            if note.tie {
                return Err("Enter the fret at the start of the tie".into());
            }
            crate::pitch::refret(note, fret, max, t.partial)?;
            note.dead = false;
        } else {
            let mut note = Note::new(n.string, fret);
            note.velocity = self.entry_velocity(n);
            note.effects.tremolo_picking = crate::ornament::picking(&beat);
            beat.notes.push(note);
            beat.empty = false;
        }
        beat.effects.dead_slapped = false;
        self.check_note_timing(n, &beat)?;
        self.replace(n, beat);
        Ok(())
    }

    pub fn count(&self, bar: usize) -> Option<BarCount> {
        self.score.bar_count(self.track, bar, self.active_voice)
    }

    pub fn voice_issues(&self, bar: usize, lang: crate::locale::Language) -> String {
        let Some(part) = self.score.tracks[self.track].bars.get(bar) else {
            return String::new();
        };
        let mut issues = Vec::new();
        for (i, voice) in part.voices.iter().enumerate() {
            if !self.multi_voice && i != self.active_voice || voice.is_empty() {
                continue;
            }
            if let Some(c) = self.score.bar_count(self.track, bar, i)
                && !c.is_complete()
            {
                let issue = if c.ticks > c.expected {
                    "Too long"
                } else {
                    "Too short"
                };
                issues.push(lang.format(
                    "Voice {} {}  {}",
                    &[
                        format_args!("{}", i + 1),
                        format_args!("{}", lang.tr(issue)),
                        format_args!("{}", c.label()),
                    ],
                ));
            }
        }
        issues.join("\n")
    }

    pub fn location(&self, b: BeatRef) -> Option<Location> {
        let tick = self
            .voice(b)?
            .beats
            .get(..b.beat)?
            .iter()
            .map(Beat::ticks)
            .sum();
        Some(Location { bar: b.bar, tick })
    }

    pub fn attack_time(&self, time: f64) -> f64 {
        let seq = &self.sequence;
        let tick = seq.tick_at_time(time);
        let first = seq
            .perf
            .notes
            .iter()
            .take_while(|n| n.start < tick)
            .find(|n| n.onset >= tick);
        first.map_or(time, |n| seq.time_at_tick(n.start))
    }

    pub fn live_until(&self, end: f64) -> Arc<Sequence> {
        if self.sequence.perf.tracks.iter().any(|t| t.muted) {
            Self::limit(&playback_sequence(self, true, self.fixed_bpm), end)
        } else {
            self.playback_until(end)
        }
    }

    pub fn playback_until(&self, end: f64) -> Arc<Sequence> {
        Self::limit(&self.sequence, end)
    }

    fn limit(seq: &Arc<Sequence>, end: f64) -> Arc<Sequence> {
        if end >= seq.duration {
            return seq.clone();
        }
        Self::slice(seq, 0., end)
    }

    pub fn playback_slice(&self, start: f64, end: f64) -> Arc<Sequence> {
        Self::slice(&self.sequence, start, end)
    }

    fn slice(seq: &Arc<Sequence>, start: f64, end: f64) -> Arc<Sequence> {
        // Keep initial program and pan setup without copying all earlier attacks on each step.
        let setup = seq
            .events
            .iter()
            .take_while(|e| e.note.is_none() && e.time < start);
        let first = seq.event_index_at(start);
        // The renderer dispatches an entire audio block before checking duration.
        // Exclude the next attack and click, keeping earlier controller events for seek.
        // An early attack belonging to the next beat must stay outside the loop.
        let events = setup
            .chain(seq.events[first..seq.event_index_at(end)].iter())
            .copied()
            .filter(|event| {
                !matches!(event.event, cecilia_audio::MidiEvent::NoteOn { .. })
                    || event
                        .note
                        .and_then(|i| seq.perf.notes.get(i))
                        .is_none_or(|n| n.start >= n.onset || seq.time_at_tick(n.onset) < end)
            })
            .collect();
        Arc::new(Sequence {
            events,
            beats: seq.beats[seq.beats.partition_point(|b| b.0 < start)
                ..seq.beats.partition_point(|b| b.0 < end)]
                .to_vec(),
            duration: end,
            // Pitch envelopes need the original note indices and tempo map even in a short loop.
            perf: seq.perf.clone(),
            anchors: seq.anchors.clone(),
            offset: seq.offset,
            audio_start: seq.audio_start,
        })
    }

    pub fn time(&self, b: BeatRef) -> Option<f64> {
        self.sequence.time_of(self.performed(b, self.location(b)?))
    }

    pub fn performed(&self, b: BeatRef, mut at: Location) -> Location {
        if let Some(voice) = self.voice(b) {
            let feel = self.score.master_bars[b.bar].triplet_feel;
            if let Some(times) = crate::grace::boundaries(&voice.beats, feel) {
                if let Some(&t) = times.get(b.beat)
                    && !voice.beats.iter().all(|b| b.empty)
                {
                    at.tick = t;
                }
            } else {
                at.tick = crate::rhythm::onset(feel, &voice.beats, b.beat, at.tick);
            }
        }
        at
    }

    pub fn at_voice(&self, loc: Location, voice: usize) -> Option<BeatRef> {
        self.voice_position(self.track, loc, voice, BeatLookup::Written)
            .map(|(beat, _, _)| beat)
    }

    pub fn at_playhead(&self, time: f64, voice: usize) -> Option<BeatRef> {
        self.voice_position(
            self.track,
            self.sequence.location_at(time)?,
            voice,
            BeatLookup::Playhead,
        )
        .map(|(beat, _, _)| beat)
    }

    pub fn instrument_beat(&self, time: f64) -> Option<BeatRef> {
        // Simile marks hide their performed notes from the engraved cursor.
        self.voice_position(
            self.track,
            self.sequence.location_at(time)?,
            self.active_voice,
            BeatLookup::Instrument,
        )
        .filter(|(_, _, live)| *live)
        .map(|(beat, _, _)| beat)
    }

    fn voice_position(
        &self,
        track: usize,
        Location { bar, tick }: Location,
        voice: usize,
        lookup: BeatLookup,
    ) -> Option<(BeatRef, u32, bool)> {
        let beats = &self.score.tracks[track]
            .bars
            .get(bar)?
            .voices
            .get(voice)?
            .beats;
        let played = lookup != BeatLookup::Written;
        let feel = if played {
            self.score.master_bars[bar].triplet_feel
        } else {
            TripletFeel::None
        };
        let grace = if played {
            crate::grace::boundaries(beats, feel)
        } else {
            None
        };
        let mut written = 0;
        let mut end = 0;
        let mut candidate = None;
        for (beat, item) in beats.iter().enumerate() {
            let b = BeatRef {
                track,
                bar,
                voice,
                beat,
            };
            let start = end;
            written += item.ticks();
            end = grace.as_ref().map_or_else(
                || crate::rhythm::onset(feel, beats, beat + 1, written),
                |t| t[beat + 1],
            );
            if lookup == BeatLookup::Instrument || self.layout.beats.contains_key(&b) {
                candidate = Some((b, start, end > tick));
                if end > tick {
                    break;
                }
            }
        }
        candidate
    }

    pub fn cursor(&self, seconds: f64) -> Option<BeatRef> {
        let location = self.sequence.location_at(seconds)?;
        // Follow the selected voice while it has music. In combined view, follow
        // the latest onset even when another voice sustains a longer note.
        let part = |i| {
            (0..MAX_VOICES)
                .filter_map(|v| self.voice_position(i, location, v, BeatLookup::Playhead))
                .max_by_key(|(b, start, live)| {
                    (
                        *live,
                        i == self.track && !self.multi_voice && b.voice == self.active_voice,
                        *start,
                        b.voice == self.active_voice,
                    )
                })
        };
        if !self.multitrack {
            return part(self.track).map(|(b, _, _)| b);
        }
        (0..self.score.tracks.len())
            .filter(|i| !self.hidden_tracks.contains(i))
            .filter_map(part)
            .max_by_key(|(b, start, live)| (*live, *start, b.track == self.track))
            .map(|(b, _, _)| b)
    }

    #[cfg(test)]
    pub fn save_copy(&self, path: &Path) -> Result<(), String> {
        Self::write_copy(path, &self.encoded(path)?)
    }

    pub fn save_extensions(&self) -> Result<Vec<&'static str>, String> {
        let mut formats = Vec::new();
        let mut first_error = None;
        for ext in ["gp", "gp5", "gpx"] {
            match self.prepare_output(ext) {
                Ok(_) => formats.push(ext),
                Err(e) => {
                    first_error.get_or_insert(e);
                }
            }
        }
        if formats.is_empty()
            && let Some(e) = first_error
        {
            return Err(e);
        }
        Ok(formats)
    }

    fn prepare_output(&self, ext: &str) -> Result<std::borrow::Cow<'_, Score>, String> {
        if !matches!(ext, "gp5" | "gp" | "gpx") {
            return Err("Choose .gp, .gpx or .gp5".into());
        }
        if ext == "gp5"
            && self
                .score
                .tracks
                .iter()
                .any(|t| t.equalizer != Equalizer::default())
        {
            return Err("GP5 cannot store EQ. Use .gp or .gpx".into());
        }
        if self.score.audio.is_some() && ext != "gp" {
            return Err("Use .gp to keep audio and sync points".into());
        }
        if let Some(audio) = &self.score.audio
            && audio.embedded.is_some()
        {
            crate::backing::check_asset(audio.file.as_deref().unwrap_or_default())?;
        }
        if ext == "gp5"
            && (self.score.anacrusis || self.score.master_bars.iter().any(|m| m.free_time))
        {
            return Err("GP5 cannot store pickups or free time. Use .gp or .gpx".into());
        }
        if ext == "gp5"
            && self
                .score
                .tracks
                .iter()
                .flat_map(|t| &t.bars)
                .any(|b| b.simile.is_some())
        {
            return Err("Expand simile marks or use .gp or .gpx".into());
        }
        if ext == "gp5"
            && beat_annotations(&self.score).any(|(_, _, _, style)| style != Default::default())
        {
            return Err("Use .gp or .gpx to keep custom beams and stems".into());
        }
        if ext == "gp5" && beat_annotations(&self.score).any(|(_, _, timer, _)| timer) {
            return Err("Use .gp or .gpx to keep timers".into());
        }
        if ext == "gp5" && !self.score.design.is_empty() {
            return Err("Use .gp or .gpx to keep manual layout".into());
        }
        // The GP5 writer stores only an octave flag and would silently change other intervals.
        if ext == "gp5"
            && fretted_notes(&self.score).any(|note| {
                matches!(
                    note.effects.harmonic,
                    Some(Harmonic::Artificial { semitones }) if !matches!(semitones, 12 | 24)
                )
            })
        {
            return Err("Use .gp or .gpx for this harmonic interval".into());
        }
        // The format library checks notes only. Explicit rests in voices 3/4 matter too.
        if ext == "gp5"
            && self
                .score
                .tracks
                .iter()
                .flat_map(|t| &t.bars)
                .any(|b| b.voices.iter().skip(2).any(|v| !v.is_empty()))
        {
            return Err("GP5 supports two voices. Use .gp or .gpx".into());
        }
        if formats::voices_lost(&self.score, ext) > 0
            || formats::lyric_rows_lost(&self.score, ext) > 0
        {
            return Err("Save canceled to preserve voices or lyrics".into());
        }
        let score = &self.score;
        for shape in score.tracks.iter().flat_map(crate::chord::diagrams) {
            if ext == "gp5" && shape.display != Default::default() {
                return Err("Use .gp or .gpx for chord display options".into());
            }
            if shape.barres.len() > 5
                || shape
                    .barres
                    .iter()
                    .any(|b| usize::from(b.first_string.max(b.last_string)) >= shape.frets.len())
                || shape.fingers.iter().any(|(&s, &finger)| {
                    finger > 4 || !matches!(shape.frets.get(usize::from(s)), Some(Some(1..)))
                })
            {
                return Err("Save canceled due to invalid barre or fingering".into());
            }
        }
        let mut output = std::borrow::Cow::Borrowed(score);
        if ext == "gp5" && score.tracks.iter().any(Track::is_percussion) {
            crate::drums::legacy(output.to_mut())?;
        }
        if ext == "gp5"
            && score
                .tracks
                .iter()
                .flat_map(|t| &t.bars)
                .flat_map(|b| &b.voices)
                .flat_map(|v| &v.beats)
                .any(|b| b.effects.wide_vibrato || b.notes.iter().any(|n| n.effects.wide_vibrato))
        {
            return Err("Use .gp or .gpx for wide vibrato".into());
        }
        if ext == "gp5"
            && fretted_notes(score).any(|n| {
                n.effects
                    .slides
                    .iter()
                    .any(cecilia_core::SlideKind::is_scrape)
            })
        {
            return Err("Use .gp or .gpx for pick scrapes".into());
        }
        if ext == "gp5" && crate::grace::present(score) {
            crate::grace::fold_legacy(output.to_mut())?;
        }
        if ext != "gp5"
            && fretted_notes(score).any(|n| {
                n.effects
                    .grace
                    .is_some_and(|g| g.transition == GraceTransition::Bend)
            })
        {
            return Err("Use .gp5 to keep grace note bends".into());
        }
        if ext == "gp5"
            && let Some((&track, lines)) = self.verses.first_key_value()
        {
            if self.verses.len() > 1 || lines.len() > 5 {
                return Err("GP5 allows five lyrics lines on one track. Use .gp or .gpx".into());
            }
            output.to_mut().lyrics = Some(Lyrics {
                track: Some(track),
                lines: lines.clone(),
            });
        }
        if matches!(ext, "gpx" | "gp5")
            && score
                .tracks
                .iter()
                .any(|t| t.staves.contains(&cecilia_core::Staff::Jianpu))
        {
            return Err("Use .gp for numbered notation".into());
        }
        Ok(output)
    }

    fn encoded(&self, path: &Path) -> Result<Vec<u8>, String> {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let output = self.prepare_output(&ext)?;
        let score = &self.score;
        let bytes = formats::write_bytes(&output, &ext).map_err(|e| e.to_string())?;
        let tempos = crate::tempo::points(self);
        let has_tempo = tempos.len() > 1
            || !self.tempo_styles.is_empty()
            || tempos[&(0, 0)].bpm != f64::from(score.tempo);
        // Even a flat mix needs the track icon and explicit EQ state in GP8.
        let bytes = if matches!(ext.as_str(), "gp" | "gpx") {
            gpif::annotate_archive(bytes, &ext, &tempos, self)
                .map_err(|e| format!("Unable to write score · {e}"))?
        } else {
            bytes
        };
        let (saved, verses, styles, _) = gpif::read(&bytes, path).map_err(|e| e.to_string())?;
        if score.page.text != saved.page.text
            || cecilia_core::captions::SCORE
                .iter()
                .any(|&id| score.page.captions[id] != saved.page.captions[id])
        {
            return Err("Save as .gp or .gpx to preserve text styles.".into());
        }
        if score.page.captions != saved.page.captions {
            return Err("Save as .gp or .gpx to preserve headers and footers.".into());
        }
        if score.page.systems != saved.page.systems {
            return Err("Save as .gp or .gpx to keep staff settings.".into());
        }
        if score.page.spacing != saved.page.spacing {
            return Err("Save as .gp or .gpx to keep the score size.".into());
        }
        if crate::paper::dimensions(&score.page) != crate::paper::dimensions(&saved.page) {
            return Err("Save canceled to preserve the page format.".into());
        }
        if score.fingerings != saved.fingerings {
            return Err("Use .gp or .gpx or reset fingering style with F7".into());
        }
        if !crate::drums::preserved(score, &saved) {
            return Err("Save canceled to preserve drum notation. Use .gp".into());
        }
        if score.tracks.iter().zip(&saved.tracks).any(|(a, b)| {
            a.auto_let_ring != b.auto_let_ring
                || a.palm_intensity != b.palm_intensity
                || a.extras.get("gpif.palm_mute") != b.extras.get("gpif.palm_mute")
        }) {
            return Err("Save canceled to preserve let ring and palm mute. Use .gp or .gpx".into());
        }
        if score
            .tracks
            .iter()
            .zip(&saved.tracks)
            .any(|(a, b)| a.playing_style != b.playing_style || a.piano_mode != b.piano_mode)
        {
            return Err("Save canceled to preserve playing style. Use .gp or .gpx".into());
        }
        if saved.audio != score.audio {
            return Err("Save canceled to preserve audio or sync points".into());
        }
        if saved.anacrusis != score.anacrusis
            || score.master_bars.iter().enumerate().any(|(i, m)| {
                saved.master_bars.get(i).is_none_or(|b| {
                    b.free_time != m.free_time
                        || (score.variable_length(i)
                            && saved.played_ticks(i) != score.played_ticks(i))
                })
            })
        {
            return Err("Save canceled to preserve pickup and free time bars".into());
        }
        // GP5 stores only one position per direction and may reorder signs in the same bar.
        if score.master_bars.len() != saved.master_bars.len()
            || score
                .master_bars
                .iter()
                .zip(&saved.master_bars)
                .any(|(a, b)| {
                    a.directions.len() != b.directions.len()
                        || a.directions.iter().any(|d| !b.directions.contains(d))
                })
        {
            return Err("Save canceled to preserve jumps. Use .gp or .gpx".into());
        }
        if score.tracks.len() != saved.tracks.len()
            || score.tracks.iter().zip(&saved.tracks).any(|(a, b)| {
                !a.bars
                    .iter()
                    .map(|b| b.simile)
                    .eq(b.bars.iter().map(|b| b.simile))
            })
        {
            return Err("Save canceled to preserve repeat signs".into());
        }
        if score
            .master_bars
            .iter()
            .zip(&saved.master_bars)
            .any(|(a, b)| a.fermatas != b.fermatas)
        {
            return Err("Use .gp or .gpx to keep fermatas".into());
        }
        // GP5 uses a one-byte text length. Check the target too, since a beat can shift on export.
        if !beat_annotations(score).eq(beat_annotations(&saved)) {
            return Err(
                "Save canceled to preserve text, timers or beaming. Use .gp or .gpx".into(),
            );
        }
        if score.automation != saved.automation
            || !score
                .tracks
                .iter()
                .map(|t| &t.automation)
                .eq(saved.tracks.iter().map(|t| &t.automation))
        {
            return Err("Save canceled to preserve automation. Use .gp or .gpx".into());
        }
        if saved.design != score.design {
            return Err("Save canceled to preserve layout".into());
        }
        if !score
            .tracks
            .iter()
            .map(|t| (&t.name, &t.short_name, t.color))
            .eq(saved
                .tracks
                .iter()
                .map(|t| (&t.name, &t.short_name, t.color)))
        {
            return Err(
                "Save canceled. Shorten track names or use .gp to keep names and colors".into(),
            );
        }
        if saved.meta != score.meta {
            return Err(if ext == "gp5" {
                "Use .gp or .gpx to keep song information"
            } else {
                "Save canceled to preserve song information"
            }
            .into());
        }
        if score
            .tracks
            .iter()
            .zip(&saved.tracks)
            .any(|(original, copy)| {
                original.kind == TrackKind::Fretted
                    && (original.strings != copy.strings
                        || original.capo != copy.capo
                        || original.partial != copy.partial)
            })
        {
            return Err("Save canceled to preserve tuning and capo".into());
        }
        let expected = score.tracks.iter().map(|t| {
            let mut levels = crate::Levels::from(t);
            if ext == "gp5" {
                // GP5 stores mixer values in steps of eight. Shared channels must still agree.
                let rounded = |v: u8| ((v + 4) / 8 * 8).min(127);
                levels.volume = rounded(levels.volume);
                levels.pan = rounded(levels.pan);
            }
            levels
        });
        if !expected.eq(saved.tracks.iter().map(crate::Levels::from)) {
            return Err("Save canceled to preserve mixer settings".into());
        }
        if score
            .tracks
            .iter()
            .zip(&saved.tracks)
            .any(|(before, after)| {
                crate::tracks::editable(before)
                    && crate::notation::flags(before) != crate::notation::flags(after)
            })
        {
            return Err("Use .gp or .gpx to keep notation".into());
        }
        if !score.tracks.iter().zip(&saved.tracks).all(|(a, b)| {
            a.bars
                .iter()
                .map(|q| &q.pedal)
                .eq(b.bars.iter().map(|q| &q.pedal))
        }) {
            return Err("Use .gp or .gpx to keep sustain pedals".into());
        }
        if !crate::dynamics::preserved(score, &saved) {
            return Err("Use .gp or .gpx to keep dynamics and fades".into());
        }
        if !crate::marks::preserved(score, &saved) {
            return Err("Use .gp or .gpx to keep clefs, scales or performance marks".into());
        }
        if !crate::ornament::preserved(score, &saved) {
            return Err(
                "Save canceled to preserve playing techniques. Try .gp5 for picking or trills."
                    .into(),
            );
        }
        if !crate::grace::preserved(score, &saved) {
            return Err("Use .gp or .gpx for grace notes".into());
        }
        if !crate::stroke::markings(score).eq(crate::stroke::markings(&saved)) {
            return Err("Use .gp or .gpx to keep brushes and arpeggios".into());
        }
        if !crate::rhythm::preserved(score, &saved) {
            return Err("Save canceled to preserve octaves and rhythm. Use .gp or .gpx".into());
        }
        if !spelling::preserved(score, &saved) {
            return Err("Use .gp or .gpx for keys, accidentals and fingering".into());
        }
        if has_tempo
            && (styles != self.tempo_styles || !crate::tempo::matches_score(&tempos, &saved))
        {
            return Err("Use .gp or .gpx for tempo changes".into());
        }
        // GPIF has a single middle pitch. Never silently flatten imported GP5 curves.
        if !effect_marks(score).eq(effect_marks(&saved)) {
            if ext == "gp5" && effect_marks(score).any(|(_, _, _, hit, dead)| hit.is_some() || dead)
            {
                return Err("Use .gp or .gpx for body taps and dead slaps".into());
            }
            return Err("Save canceled to keep whammy and wah effects. Try .gp5".into());
        }
        if !bends(score).eq(bends(&saved)) {
            return Err("Save canceled to keep bend curves. Try .gp5".into());
        }
        if verses != self.verses {
            return Err("Save canceled to preserve lyrics. Use .gp or .gpx".into());
        }
        // Legacy formats can truncate names or omit strings. Also check high frets and barres.
        if score
            .tracks
            .iter()
            .zip(&saved.tracks)
            .any(|(a, b)| !crate::chord::diagrams(a).eq(crate::chord::diagrams(b)))
        {
            return Err("Save canceled to preserve chord diagrams".into());
        }
        Ok(bytes)
    }

    pub(crate) fn write_copy(path: &Path, bytes: &[u8]) -> Result<(), String> {
        let mut file = tempfile::NamedTempFile::new_in(path.parent().ok_or("Invalid path")?)
            .map_err(|e| e.to_string())?;
        file.write_all(bytes)
            .and_then(|_| file.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        // Exports and backups must never replace existing files.
        file.persist_noclobber(path)
            .map_err(|e| format!("Choose another file name · {}", e.error))?;
        Ok(())
    }
}
