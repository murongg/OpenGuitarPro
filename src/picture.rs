use crate::{App, Document};
use cecilia_engrave::{display::Page, output};
use std::{path::PathBuf, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Svg,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Pages,
    Selection,
}

#[derive(Clone, Debug)]
pub enum Action {
    Name(String),
    Folder,
    Dpi(String),
    First(String),
    Last(String),
    All,
    Transparent(bool),
    Reveal(bool),
    Scope(Scope),
}

#[derive(Clone)]
pub struct Editor {
    pub format: Format,
    pub name: String,
    pub folder: PathBuf,
    pub dpi: String,
    pub transparent: bool,
    pub reveal: bool,
    pub scope: Scope,
    pub first: String,
    pub last: String,
    pub busy: bool,
    pub error: Option<String>,
    tokens: [(char, String); 7],
    pages: Arc<Vec<Page>>,
    excerpt: Option<Arc<Vec<Page>>>,
}

impl Editor {
    pub fn new(
        app: &App,
        format: Format,
        language: crate::locale::Language,
    ) -> Result<Self, String> {
        let doc = &app.doc;
        let source = doc.source_path();
        let title = app.title(language);
        let now = chrono::Local::now();
        let tokens = [
            (
                'f',
                source
                    .and_then(|p| p.file_stem()?.to_str())
                    .unwrap_or(title)
                    .to_owned(),
            ),
            ('T', title.to_owned()),
            ('t', doc.score.tracks[doc.track].name.clone()),
            ('n', (doc.track + 1).to_string()),
            ('N', doc.score.tracks.len().to_string()),
            ('d', now.format("%Y-%m-%d").to_string()),
            ('h', now.format("%H-%M").to_string()),
        ];
        let pages = doc.print_layout().pages;
        let excerpt = app
            .playback_span()
            .map(|(a, b)| {
                doc.excerpt(a.beat.bar, b.beat.bar)
                    .map(|l| Arc::new(l.pages))
            })
            .transpose()?;
        Ok(Self {
            format,
            name: "%f".into(),
            tokens,
            folder: source
                .and_then(|p| p.parent())
                .map(PathBuf::from)
                .or_else(dirs::document_dir)
                .unwrap_or_else(|| PathBuf::from(".")),
            dpi: "72".into(),
            transparent: false,
            reveal: true,
            scope: if excerpt.is_some() {
                Scope::Selection
            } else {
                Scope::Pages
            },
            first: "1".into(),
            last: pages.len().to_string(),
            pages: Arc::new(pages),
            excerpt,
            busy: false,
            error: None,
        })
    }

    pub fn update(&mut self, action: Action) {
        self.error = None;
        match action {
            Action::Name(v) => self.name = v,
            Action::Folder => {
                if let Some(dir) = rfd::FileDialog::new()
                    .set_directory(&self.folder)
                    .pick_folder()
                {
                    self.folder = dir;
                }
            }
            Action::Dpi(v) => self.dpi = v,
            Action::Transparent(v) => self.transparent = v,
            Action::Reveal(v) => self.reveal = v,
            Action::Scope(v) => self.scope = v,
            Action::First(v) => self.first = v,
            Action::Last(v) => self.last = v,
            Action::All => {
                self.scope = Scope::Pages;
                self.first = "1".into();
                self.last = self.total().to_string();
            }
        }
    }

    pub fn has_selection(&self) -> bool {
        self.excerpt.is_some()
    }
    pub fn total(&self) -> usize {
        self.pages.len()
    }

    fn range(&self) -> Result<(usize, &[Page]), String> {
        if self.scope == Scope::Selection {
            if let Some(pages) = &self.excerpt
                && !pages.is_empty()
            {
                return Ok((1, pages));
            }
        } else if let (Ok(first), Ok(last)) =
            (self.first.parse::<usize>(), self.last.parse::<usize>())
            && first > 0
            && first <= last
            && last <= self.total()
        {
            return Ok((first, &self.pages[first - 1..last]));
        }
        Err("Invalid page range".into())
    }

    pub fn pages(&self) -> Result<&[Page], String> {
        self.range().map(|(_, p)| p)
    }

    fn filename(&self, page: usize) -> Result<String, String> {
        let invalid = |c: char| c.is_control() || "/\\:*?\"<>|".contains(c);
        if self.name.contains(invalid) {
            return Err("Invalid filename".into());
        }
        // Expand only the pattern. Score and track names may themselves contain tokens.
        let mut stem = String::new();
        let mut chars = self.name.trim().chars().peekable();
        while let Some(c) = chars.next() {
            if c == '%'
                && let Some((_, value)) = self
                    .tokens
                    .iter()
                    .find(|(key, _)| Some(key) == chars.peek())
            {
                stem.push_str(&value.replace(invalid, "-"));
                chars.next();
            } else {
                stem.push(c);
            }
        }
        if stem.trim_matches([' ', '.']).is_empty() {
            return Err("Invalid filename".into());
        }
        let ext = match self.format {
            Format::Png => "png",
            Format::Svg => "svg",
        };
        Ok(format!("{stem}#{page}.{ext}"))
    }

    pub fn preview_name(&self) -> Result<String, String> {
        self.filename(self.range()?.0)
    }

    pub fn resolution(&self) -> Result<u16, String> {
        self.dpi
            .parse()
            .ok()
            .filter(|n| (1..=600).contains(n))
            .ok_or_else(|| "Enter 1–600 DPI".into())
    }

    pub fn export(&self) -> Result<usize, String> {
        let dpi = self.resolution()?;
        let (first, pages) = self.range()?;
        let mut paths = Vec::with_capacity(pages.len());
        for i in first..first + pages.len() {
            let path = self.folder.join(self.filename(i)?);
            match path.symlink_metadata() {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Ok(_) => return Err("File already exists. Choose another name.".into()),
                Err(e) => return Err(e.to_string()),
            }
            paths.push(path);
        }
        for (source, path) in pages.iter().zip(paths) {
            let mut page = source.clone();
            Document::outline_text(&mut page);
            let bytes = match self.format {
                Format::Png => output::png_image(&page, dpi, self.transparent)
                    .map_err(|_| "Cannot create image. Try a lower resolution.")?,
                Format::Svg => output::svg_image(&page, dpi, self.transparent).into_bytes(),
            };
            Document::write_copy(&path, &bytes)?;
        }
        if self.reveal {
            let opener = if cfg!(target_os = "macos") {
                "open"
            } else if cfg!(windows) {
                "explorer"
            } else {
                "xdg-open"
            };
            if let Ok(dir) = self.folder.canonicalize() {
                let _ = std::process::Command::new(opener).arg(dir).status();
            }
        }
        Ok(pages.len())
    }
}
