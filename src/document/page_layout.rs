//! GPIF stores counts per system and relative bar widths. Only OpenGuitarPro
//! distinguishes forced starts from automatic wraps and keeps individual beat nudges.
use cecilia_core::{
    Score,
    design::{AUTO_WIDTH, BeatOffset, LineStart, MAX_WIDTH, MIN_WIDTH},
};

const WIDTH: &str = "1124073984";
const HINT: &str = "OpenGuitarPro.Layout ";

pub(super) fn read(xml: &roxmltree::Document, score: &mut Score) {
    let bars = score.master_bars.len();
    let d = &mut score.design;
    let root = xml.root_element();
    if let Some(master) = root.children().find(|n| n.has_tag_name("MasterBars")) {
        for (bar, node) in master
            .children()
            .filter(|n| n.has_tag_name("MasterBar"))
            .take(bars)
            .enumerate()
        {
            if let Some(value) = node
                .descendants()
                .find(|n| n.has_tag_name("XProperty") && n.attribute("id") == Some(WIDTH))
                .and_then(|n| super::gpif::child_text(n, "Double"))
                .and_then(|v| v.parse::<f64>().ok())
            {
                let weight = (value * 1000.).round() as u32;
                if (MIN_WIDTH..=MAX_WIDTH).contains(&weight) {
                    d.set_width(bar, weight);
                }
            }
        }
    }
    let Some(info) = root.children().find(|n| n.has_tag_name("Score")) else {
        return;
    };
    let counts = super::gpif::child_text(info, "ScoreSystemsLayout").unwrap_or_default();
    if let Some(raw) = info
        .children()
        .filter(|n| n.is_comment())
        .find_map(|n| n.text()?.strip_prefix(HINT))
        && let Ok((written, starts, offsets)) =
            serde_json::from_str::<(String, Vec<LineStart>, Vec<BeatOffset>)>(raw)
        && written == counts
        && starts
            .iter()
            .all(|s| s.bar < bars && s.count.is_none_or(|n| (1..=64).contains(&n)))
        && starts.windows(2).all(|p| p[0].bar < p[1].bar)
        && offsets.iter().all(|o| {
            o.bar < bars
                && o.track < score.tracks.len()
                && o.voice < cecilia_core::MAX_VOICES
                && o.tenths.unsigned_abs() <= 256
        })
    {
        d.line_starts = starts;
        d.beat_offsets = offsets;
        return;
    }
    // Cecilia writes a lone 4 as a default even when the score has many systems.
    if counts == "4" || counts.is_empty() {
        return;
    }
    let mut start = 0;
    let mut lines = Vec::new();
    for token in counts.split_whitespace() {
        let Ok(n @ 1..=64) = token.parse::<u32>() else {
            return;
        };
        lines.push(LineStart {
            bar: start,
            count: Some(n),
        });
        start += n as usize;
        if start > bars {
            return;
        }
    }
    if start == bars {
        d.line_starts = lines;
    }
}

pub(super) fn counts(score: &Score) -> String {
    if score.design.line_starts.is_empty() {
        return String::new();
    }
    // Keep saved line breaks independent of screen zoom and the currently visible track.
    let tracks = (0..score.tracks.len()).collect::<Vec<_>>();
    super::base_layout(
        score,
        &tracks,
        100,
        super::LayoutTarget::Screen(super::ScoreView::Page),
        false,
        Default::default(),
    )
    .systems
    .iter()
    .map(|s| s.bars.to_string())
    .collect::<Vec<_>>()
    .join(" ")
}

pub(super) fn systems(score: &Score, tag: &str, counts: &str) -> super::gpif::Result<String> {
    let d = &score.design;
    let mut text = format!("<{tag}>{counts}</{tag}>");
    if tag == "ScoreSystemsLayout" && (!d.line_starts.is_empty() || !d.beat_offsets.is_empty()) {
        // The payload has numeric fields and a space-separated count list only.
        let hints = serde_json::to_string(&(counts, &d.line_starts, &d.beat_offsets))?;
        text.push_str(&format!("<!--{HINT}{hints}-->"));
    }
    Ok(text)
}

pub(super) fn width(score: &Score, bar: usize) -> Option<String> {
    let weight = score.design.width(bar);
    (weight != AUTO_WIDTH).then(|| {
        format!(
            r#"<XProperties><XProperty id="{WIDTH}"><Double>{}</Double></XProperty></XProperties>"#,
            weight as f64 / 1000.
        )
    })
}
