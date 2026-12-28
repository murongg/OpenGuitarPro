use super::{Document, Layout, Path};
use cecilia_engrave::{layout::mm_to_pt, output::pdf_pages};

impl Document {
    pub fn print_layout(&self) -> Layout {
        // Fixed print spacing keeps the sheet independent of editor zoom and scroll mode.
        self.engrave(super::LayoutTarget::Paper, 70)
    }

    pub(crate) fn excerpt(&self, first: usize, last: usize) -> Result<Layout, String> {
        // Re-engrave only whole selected measures. Off-screen vector paths would
        // otherwise expose unselected music in the exported SVG.
        let mut score = self.score.clone();
        if first > last || last >= score.master_bars.len() {
            return Err("Invalid selection".into());
        }
        let range = first..=last;
        let points = crate::tempo::points(self);
        if let Some((_, p)) = points.range(..=(first, 0)).next_back() {
            score.tempo = p.bpm.round().max(1.) as u32;
        }
        score.audio = None;
        score.automation = Default::default();
        score.anacrusis &= first == 0;
        score.master_bars = score.master_bars.drain(range.clone()).collect();
        for track in &mut score.tracks {
            track.bars = std::mem::take(&mut track.bars)
                .into_iter()
                .skip(first)
                .take(last - first + 1)
                .collect();
            track.automation = Default::default();
        }
        if first > 0 {
            score.design.delete_bars(0, first - 1);
        }
        score.design.clamp_bars(score.master_bars.len());
        let mut part = Document::new(score)?;
        part.track = self.track;
        part.multitrack = self.multitrack;
        part.hidden_tracks.clone_from(&self.hidden_tracks);
        part.diagrams = self.diagrams;
        part.stack_numbers = self.stack_numbers;
        part.show_lyrics = self.show_lyrics;
        part.concert = self.concert;
        part.tempo_styles = self
            .tempo_styles
            .iter()
            .filter(|((bar, _), _)| range.contains(bar))
            .map(|(&(bar, tick), style)| ((bar - first, tick), style.clone()))
            .collect();
        let mut layout = part.notation(super::LayoutTarget::Excerpt, 70);
        // Timers count from the beginning of the original score.
        for page in &mut layout.pages {
            for (beat, _, _) in &mut page.timers {
                beat.bar += first;
            }
        }
        self.update_timers(&mut layout);
        Ok(layout)
    }

    pub(crate) fn outline_text(page: &mut cecilia_engrave::display::Page) {
        for item in &mut page.items {
            if let Some(outline) = crate::sheet::fallback_outline(item) {
                *item = outline;
            }
        }
    }

    fn pdf(&self) -> (Vec<u8>, usize) {
        let mut pages = self.print_layout().pages;
        for page in &mut pages {
            Self::outline_text(page);
        }
        let paper = crate::paper::safe(&self.score.page);
        (
            pdf_pages(
                &pages,
                Some((mm_to_pt(paper.width), mm_to_pt(paper.height))),
            ),
            pages.len(),
        )
    }

    pub fn export_pdf(&self, path: &Path) -> Result<usize, String> {
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
        {
            return Err("Choose a .pdf file name".into());
        }
        let (bytes, count) = self.pdf();
        Self::write_copy(path, &bytes)?;
        Ok(count)
    }

    #[cfg(target_os = "macos")]
    pub fn print(&self) -> Result<String, String> {
        unsafe extern "C" {
            fn ogp_print(bytes: *const u8, len: usize) -> i32;
        }
        let (bytes, _) = self.pdf();
        // PDFKit copies this buffer before entering the synchronous print panel.
        match unsafe { ogp_print(bytes.as_ptr(), bytes.len()) } {
            1 => Ok("Print job sent".into()),
            0 => Ok("Printing canceled or incomplete".into()),
            _ => Err("Cannot open print dialog".into()),
        }
    }
}
