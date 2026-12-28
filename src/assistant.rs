//! Shared beat selection and inclusive bar range for notation assistants.
use crate::{App, voices::Span};
use std::ops::Range;

#[derive(Debug, Clone)]
pub enum Action {
    Selection(bool),
    Bar(usize, String),
}

pub struct Scope {
    pub bars: [String; 2],
    pub total: usize,
    pub selection: bool,
    pub has_selection: bool,
    pub warning: Option<&'static str>,
}

impl Scope {
    pub fn new(total: usize, has_selection: bool) -> Self {
        Self {
            bars: ["1".into(), total.to_string()],
            total,
            selection: has_selection,
            has_selection,
            warning: None,
        }
    }

    pub fn update(&mut self, action: Action) {
        self.warning = None;
        match action {
            Action::Selection(v) => self.selection = v && self.has_selection,
            Action::Bar(i, s) => {
                if let Some(field) = self.bars.get_mut(i) {
                    *field = s;
                    self.selection = false;
                }
            }
        }
    }

    pub fn resolve(&self, app: &App) -> Result<(Range<usize>, Option<Span>), &'static str> {
        let span = self
            .selection
            .then(|| Span::selected(app).ok_or("Selection not found"))
            .transpose()?;
        let bars = if let Some(s) = &span {
            s.start.bar..s.end.bar + 1
        } else {
            let [first, last] = self
                .bars
                .each_ref()
                .map(|s| s.trim().parse::<usize>().unwrap_or(0));
            if first == 0 || first > last || last > self.total {
                return Err("Enter a valid bar range in ascending order");
            }
            first - 1..last
        };
        Ok((bars, span))
    }
}
