use super::*;
use iced::time::Instant;

#[derive(Clone, Copy)]
pub(crate) struct Zoom {
    pub start: Instant,
    last: Instant,
    from: f32,
    pub shown: f32,
    seconds: f32,
}

impl Zoom {
    pub fn new(shown: f32, precise: bool, previous: Option<Self>) -> Self {
        let now = Instant::now();
        // Multiple trackpad events may arrive between two display frames.
        let start = if precise {
            previous.map_or(now, |z| z.last)
        } else {
            now
        };
        Self {
            start,
            last: start,
            from: shown,
            shown,
            seconds: if precise { 0.055 } else { 0.145 },
        }
    }
}

impl App {
    pub fn zoom_frame(&mut self, now: Instant) -> iced::Task<Msg> {
        let Some(motion) = &mut self.doc.motion else {
            return iced::Task::none();
        };
        let t =
            (now.saturating_duration_since(motion.start).as_secs_f32() / motion.seconds).min(1.);
        motion.last = now;
        let target = f32::from(self.doc.zoom) / 100.;
        let previous = motion.shown;
        let shown = target + (motion.from - target) * (1. - t).powi(3);
        motion.shown = shown;
        if t >= 1. {
            self.doc.motion = None;
        }
        self.scroll_zoom(previous, shown)
    }

    pub fn scroll_zoom(&self, previous: f32, shown: f32) -> iced::Task<Msg> {
        if shown == previous {
            return iced::Task::none();
        }
        widget::operate(ZoomScroll {
            previous,
            shown,
            view: self.doc.view,
            pages: self.doc.layout.pages.len(),
            paper_width: self.doc.paper_width(),
        })
    }
}

struct ZoomScroll {
    previous: f32,
    shown: f32,
    view: crate::document::ScoreView,
    pages: usize,
    paper_width: f32,
}

impl Operation<Msg> for ZoomScroll {
    fn traverse(&mut self, apply: &mut dyn FnMut(&mut dyn Operation<Msg>)) {
        apply(self)
    }
    fn scrollable(
        &mut self,
        id: Option<&widget::Id>,
        bounds: Rectangle,
        content: Rectangle,
        offset: Vector,
        state: &mut dyn Scrollable,
    ) {
        if id != Some(&widget::Id::new("parts")) {
            return;
        }
        // GP8's page-grid steps pan by about 1/4 of the viewport width and 1/2 of
        // its height per unit of relative zoom. Log ratios compose across refresh rates.
        let delta = (self.shown / self.previous).ln();
        let mut x = offset.x + bounds.width * 0.25 * delta;
        let mut y = offset.y + bounds.height * 0.5 * delta;
        if self.pages > 1 {
            let old = self
                .view
                .columns(self.pages, bounds.width, self.paper_width * self.previous);
            let new = self
                .view
                .columns(self.pages, bounds.width, self.paper_width * self.shown);
            let gap = crate::document::PAGE_GAP;
            let new_row = (content.height + gap) / self.pages.div_ceil(new) as f32;
            let old_row = (new_row - gap) * self.previous / self.shown + gap;
            let old_cell = self.paper_width * self.previous + gap;
            let new_cell = self.paper_width * self.shown + gap;
            // Anchor the first visible page. The center can land on page two at a grid break.
            let row = ((offset.y / old_row) as usize).min(self.pages.div_ceil(old) - 1);
            let col = ((offset.x / old_cell) as usize).min(old - 1);
            let page = row * old + col;
            x += (page % new) as f32 * new_cell - col as f32 * old_cell;
            y += (page / new) as f32 * new_row - row as f32 * old_row;
        }
        state.scroll_to(
            AbsoluteOffset {
                x: x.clamp(0., (content.width - bounds.width).max(0.)),
                y: y.clamp(0., (content.height - bounds.height).max(0.)),
            }
            .into(),
        );
    }
}
