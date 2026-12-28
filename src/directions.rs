use crate::App;
use cecilia_core::{Direction, Direction::*, Score, performance::play_order};

pub struct Editor {
    language: crate::locale::Language,
    pub bar: usize,
    pub signs: Vec<Direction>,
    pub preview: String,
}

impl Editor {
    pub fn open(app: &App) -> Self {
        let bar = app.bar();
        let score = &app.doc.score;
        let mut editor = Self {
            language: app.language,
            bar,
            signs: score.master_bars[bar].directions.clone(),
            preview: String::new(),
        };
        editor.update_preview(score);
        editor
    }

    pub fn toggle(&mut self, sign: Option<Direction>, score: &Score) {
        match sign {
            None => self.signs.clear(),
            Some(d) if self.signs.contains(&d) => self.signs.retain(|s| *s != d),
            Some(d) => {
                if d.return_jump().is_some() {
                    self.signs.retain(|s| s.return_jump().is_none());
                }
                self.signs.push(d);
            }
        }
        self.update_preview(score);
    }

    fn update_preview(&mut self, score: &Score) {
        // Preview uses exactly the player's navigation rules without rebuilding notes or audio.
        let mut draft = Score {
            master_bars: score.master_bars.clone(),
            anacrusis: score.anacrusis,
            ..Default::default()
        };
        draft.master_bars[self.bar]
            .directions
            .clone_from(&self.signs);
        let bars = &draft.master_bars;
        let has = |sign| bars.iter().any(|b| b.directions.contains(&sign));
        for sign in &self.signs {
            if let Some((to, until)) = sign.return_jump() {
                if let Some(target) = to
                    && !bars[..self.bar]
                        .iter()
                        .any(|b| b.directions.contains(&target))
                {
                    self.preview = self.language.format(
                        "Missing earlier {}. Jump inactive",
                        &[format_args!("{}", target.label())],
                    );
                    return;
                }
                if until == Some(Fine) && !has(Fine) {
                    self.preview = "No Fine. Playback continues after the jump".into();
                    return;
                }
            }
            for (jump, target) in [(DaCoda, Coda), (DaDoubleCoda, DoubleCoda)] {
                if *sign == jump
                    && !bars[self.bar + 1..]
                        .iter()
                        .any(|b| b.directions.contains(&target))
                {
                    self.preview = self.language.format(
                        "Missing later {}. Jump inactive",
                        &[format_args!("{}", target.label())],
                    );
                    return;
                }
                if sign.return_jump().is_some_and(|(_, al)| al == Some(target))
                    && !(has(jump) && has(target))
                {
                    self.preview = self.language.format(
                        "Pair {} with {}",
                        &[
                            format_args!("{}", jump.label()),
                            format_args!("{}", target.label()),
                        ],
                    );
                    return;
                }
            }
        }
        let order = play_order(&draft);
        let center = order.iter().position(|&b| b == self.bar).unwrap_or(0);
        let start = center.saturating_sub(4).min(order.len().saturating_sub(12));
        let end = (start + 12).min(order.len());
        self.preview = order[start..end]
            .iter()
            .map(|i| (i + 1).to_string())
            .collect::<Vec<_>>()
            .join(" → ");
        if start > 0 {
            self.preview.insert_str(0, "… ");
        }
        if end < order.len() {
            self.preview.push_str(" …");
        }
        if order.is_empty() {
            self.preview = "No playable bars".into();
        }
    }
}
