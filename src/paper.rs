//! Document paper is stored in physical millimetres, independent of the view zoom.
use crate::{App, Change};
use cecilia_core::captions::{Captions, Slot};
use cecilia_core::{
    FingeringStyle, PageSetup, Score, StaffGroups, StaffSpacing, SystemStyle, TrackNameStyle,
};
use cecilia_engrave::{Mode, Options, display::Page};

pub const SPACES: [u16; 9] = [925, 1200, 1380, 1500, 1630, 1750, 1850, 1980, 2300];
pub fn millimetres(um: u16) -> String {
    (f64::from(um) / 1000.).to_string()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Paper,
    Sizes,
    Staves,
    Groups,
    Names,
    Captions,
    Texts,
    Fingers,
}

pub const FORMATS: &[(&str, [u32; 2])] = &[
    ("A3", [297, 420]),
    ("A4", [210, 297]),
    ("A5", [148, 210]),
    ("B4", [250, 353]),
    ("B5", [176, 250]),
    ("C5", [162, 229]),
    ("Letter", [216, 279]),
    ("Legal", [216, 356]),
    ("Executive", [184, 267]),
    ("Folio", [210, 330]),
    ("Half Letter", [140, 216]),
    ("Tabloid", [279, 432]),
];

#[derive(Debug, Clone, Copy)]
pub enum Field {
    Width,
    Height,
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Debug, Clone)]
pub enum Action {
    Preset(Option<[u32; 2]>),
    Landscape(bool),
    Input(Field, String),
    Tab(Tab),
    Space(String),
    Link(bool),
    Rhythm(u8),
    Staves(SystemStyle),
    Groups(StaffGroups),
    Names(TrackNameStyle),
    Texts(cecilia_core::TextStyle),
    Slot(Slot),
    FontSlot(Slot),
    Template(String),
    Append(&'static str),
    Visible(bool),
    Align(u8),
    Family(&'static str),
    Size(u16),
    Bold,
    Italic,
    Reset,
    Apply,
}

pub fn dimensions(p: &PageSetup) -> [u32; 6] {
    [
        p.width,
        p.height,
        p.margin_left,
        p.margin_right,
        p.margin_top,
        p.margin_bottom,
    ]
}

pub fn valid(p: &PageSetup) -> bool {
    let [w, h, l, r, t, b] = dimensions(p);
    (80..=1000).contains(&w)
        && (80..=1000).contains(&h)
        && w.saturating_sub(l).saturating_sub(r) >= 60
        && h.saturating_sub(t).saturating_sub(b) >= 60
}

pub fn safe(p: &PageSetup) -> std::borrow::Cow<'_, PageSetup> {
    // Older GP5 files may have zero or corrupt page metrics. Leave their raw fields intact.
    if valid(p) {
        std::borrow::Cow::Borrowed(p)
    } else {
        std::borrow::Cow::Owned(PageSetup::default())
    }
}

pub struct Editor {
    pub fingers: FingeringStyle,
    pub tab: Tab,
    pub space: String,
    pub link: bool,
    pub rhythm: u8,
    pub systems: SystemStyle,
    pub texts: cecilia_core::TextStyle,
    pub captions: Captions,
    pub slot: Slot,
    pub font_slot: Slot,
    pub preview: Option<Page>,
    sample: Option<Score>,
    pub landscape: bool,
    pub preset: Option<[u32; 2]>,
    pub fields: [String; 6],
}

impl Editor {
    pub fn new(page: &PageSetup, fingers: FingeringStyle) -> Self {
        let mut numbers = dimensions(&safe(page));
        let landscape = numbers[0] > numbers[1];
        if landscape {
            numbers.swap(0, 1);
        }
        let preset = FORMATS
            .iter()
            .find(|(_, size)| numbers[..2] == *size)
            .map(|(_, s)| *s);
        Self {
            tab: Tab::Paper,
            space: millimetres(page.spacing.microns),
            link: page.spacing.scale_fonts,
            rhythm: page.spacing.rhythm_tenths,
            systems: page.systems,
            texts: page.text,
            captions: page.captions.clone(),
            slot: Slot::Title,
            font_slot: Slot::BarIndex,
            preview: None,
            sample: None,
            fingers,
            landscape,
            preset,
            fields: numbers.map(|n| n.to_string()),
        }
    }
    pub fn update(&mut self, action: Action, app: &App) {
        let caption = &mut self.captions[if self.tab == Tab::Texts {
            self.font_slot
        } else {
            self.slot
        }];
        match action {
            Action::Slot(slot) => self.slot = slot,
            Action::FontSlot(slot) => self.font_slot = slot,
            Action::Template(v) => caption.template = v,
            Action::Append(key) => caption.template.push_str(key),
            Action::Visible(v) => caption.visible = v,
            Action::Align(a) => caption.align = a,
            Action::Family(name) => caption.family = name.into(),
            Action::Size(pt) => caption.size = pt.clamp(1, 500) * 10,
            Action::Bold => caption.bold = !caption.bold,
            Action::Italic => caption.italic = !caption.italic,
            Action::Reset if self.tab == Tab::Captions => {
                self.captions.copy_page_from(&Captions::default())
            }
            Action::Input(field, value) => {
                if matches!(field, Field::Width | Field::Height) {
                    self.preset = None;
                }
                self.fields[field as usize] = value;
            }
            Action::Landscape(v) => self.landscape = v,
            Action::Preset(p) => {
                self.preset = p;
                if let Some([w, h]) = p {
                    self.fields[0] = w.to_string();
                    self.fields[1] = h.to_string();
                }
            }
            Action::Tab(t) => self.tab = t,
            Action::Space(v) => self.space = v,
            Action::Link(v) => self.link = v,
            Action::Rhythm(v) => self.rhythm = v.min(10),
            Action::Texts(v) => self.texts = v,
            Action::Reset if self.tab == Tab::Texts => {
                self.texts = Default::default();
                self.captions.copy_score_from(&Captions::default());
            }
            Action::Staves(v) => self.systems = v,
            Action::Names(v) => self.systems.names = v,
            Action::Reset if self.tab == Tab::Names => self.systems.names = Default::default(),
            Action::Groups(v) => self.systems.groups = v,
            Action::Reset if self.tab == Tab::Groups => {
                self.systems.groups = StaffGroups::default()
            }
            Action::Reset if self.tab == Tab::Staves => {
                self.systems = SystemStyle {
                    groups: self.systems.groups,
                    names: self.systems.names,
                    ..Default::default()
                }
            }
            Action::Reset if self.tab == Tab::Sizes => {
                let d = StaffSpacing::default();
                self.space = millimetres(d.microns);
                self.link = d.scale_fonts;
                self.rhythm = d.rhythm_tenths;
            }
            Action::Reset => {
                let d = Self::new(&PageSetup::default(), self.fingers);
                (self.preset, self.landscape, self.fields) = (d.preset, d.landscape, d.fields);
            }
            Action::Apply => {}
        }
        match self.tab {
            Tab::Sizes => self.refresh(app),
            Tab::Groups => self.preview = group_preview(self.systems.groups),
            _ => {}
        }
    }

    fn spacing(&self) -> Result<StaffSpacing, &'static str> {
        let error = "Enter 0.8–3 mm with up to three decimal places.";
        let input = self.space.trim().replace(',', ".");
        if input.contains(|c: char| !c.is_ascii_digit() && c != '.')
            || input
                .split_once('.')
                .is_some_and(|(_, tail)| tail.len() > 3)
        {
            return Err(error);
        }
        let microns = (input.parse::<f64>().map_err(|_| error)? * 1000.).round() as u16;
        let spacing = StaffSpacing {
            microns,
            scale_fonts: self.link,
            rhythm_tenths: self.rhythm,
        };
        spacing.valid().then_some(spacing).ok_or(error)
    }

    fn refresh(&mut self, app: &App) {
        let Ok(spacing) = self.spacing() else {
            self.preview = None;
            return;
        };
        // Keep a single measure while typing. Rebuilding the full score would also rebuild playback.
        let score = self.sample.get_or_insert_with(|| {
            let source = &app.doc.score;
            let bar = app.bar();
            let mut track = source.tracks[app.doc.track].clone();
            let one = track.bars.get(bar).cloned().unwrap_or_default();
            track.bars = vec![one];
            Score {
                master_bars: vec![source.master_bars[bar].clone()],
                tracks: vec![track],
                tempo: source.tempo,
                ..Default::default()
            }
        });
        score.page.spacing = spacing;
        score.page.systems = self.systems;
        score.page.text = self.texts;
        score.page.captions.copy_score_from(&self.captions);
        score.fingerings = self.fingers;
        let options = Options {
            sp: cecilia_engrave::layout::mm_to_pt(1) * 1.5 * spacing.factor(),
            mode: Mode::Horizontal,
            header: false,
            page_numbers: false,
            margin: 10.,
            beat_diagrams: true,
            diagram_sizing: app.doc.diagrams.sizing,
            stack_numbers: app.doc.stack_numbers,
            preserve_drum_voices: true,
            ..Default::default()
        };
        self.preview = cecilia_engrave::engrave(score, 0, &options)
            .pages
            .into_iter()
            .next();
    }
    pub fn page(&self, base: &PageSetup) -> Result<PageSetup, &'static str> {
        let mut page = base.clone();
        page.spacing = self.spacing()?;
        if !self.systems.valid() {
            return Err("Staff settings out of range");
        }
        page.systems = self.systems;
        page.text = self.texts;
        if !self.captions.valid() {
            return Err("Invalid header or footer settings");
        }
        page.captions = self.captions.clone();
        let [w, h, l, r, t, b] = self.fields.each_ref().map(|s| s.trim().parse::<u32>().ok());
        let error = "Enter 80–1000 mm, shorter side first.";
        let (w, h) = (w.ok_or(error)?, h.ok_or(error)?);
        if !(80..=1000).contains(&w) || !(w..=1000).contains(&h) {
            return Err(error);
        }
        (page.width, page.height) = if self.landscape { (h, w) } else { (w, h) };
        let error = "Leave at least 60 × 60 mm for the score.";
        page.margin_left = l.ok_or(error)?;
        page.margin_right = r.ok_or(error)?;
        page.margin_top = t.ok_or(error)?;
        page.margin_bottom = b.ok_or(error)?;
        valid(&page).then_some(page).ok_or(error)
    }
    pub fn commit(&self, app: &mut App) -> bool {
        let Ok(page) = self.page(&app.doc.score.page) else {
            return false;
        };
        if page != app.doc.score.page || self.fingers != app.doc.score.fingerings {
            app.edit(Change::Stylesheet(Box::new(page), self.fingers));
        }
        true
    }
}

// Two blank guitar parts make both kinds of brackets visible, even on a single-staff score.
fn group_preview(groups: StaffGroups) -> Option<Page> {
    use crate::document::Instrument;
    use cecilia_core::{Bar, Clef, MasterBar, Staff, design::LineStart};
    let mut tracks = vec![Instrument::Steel.track(), Instrument::Electric.track()];
    for (i, t) in tracks.iter_mut().enumerate() {
        t.name = format!("Gtr. {}", i + 1);
        t.bars = vec![Bar::default(); 12];
        t.staves = vec![Staff::Standard(Clef::Treble), Staff::Tab];
    }
    let mut score = Score {
        tracks,
        tempo: 96,
        master_bars: vec![MasterBar::default(); 12],
        ..Default::default()
    };
    score.page.systems.groups = groups;
    for bar in [0, 6] {
        score.design.line_starts.push(LineStart {
            bar,
            count: Some(6),
        });
    }
    let opts = Options {
        mode: Mode::PageScroll { width: 252. },
        sp: 3.,
        margin: 6.,
        header: false,
        page_numbers: false,
        ..Default::default()
    };
    cecilia_engrave::engrave_tracks(&score, &[0, 1], &opts)
        .pages
        .into_iter()
        .next()
}
