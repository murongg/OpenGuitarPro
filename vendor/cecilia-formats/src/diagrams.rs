//! GPIF chord coordinates are relative to the first visible fret and start on the bass string.
use cecilia_core::{Barre, Chord};
use roxmltree::Node;
use std::fmt::Write;

const FINGERS: [&str; 5] = ["Thumb", "Index", "Middle", "Ring", "Pinky"];
const IMPLICIT: &str = "OpenGuitarPro.AutoBarre";
const OMITTED: &str = "OpenGuitarPro.Omitted=";

pub(super) fn restore(shape: &mut Chord, node: Node) {
    for comment in node.children().filter(|n| n.is_comment()) {
        if let Some(flags) = comment
            .text()
            .and_then(|text| text.strip_prefix(OMITTED))
            .and_then(|s| s.parse::<u8>().ok())
            .filter(|&n| n < 0x7f)
        {
            shape.omitted = flags;
        }
    }
    for p in node.children().filter(|p| p.has_tag_name("Property")) {
        let value = match p.attribute("value") {
            Some("true" | "1") => true,
            Some("false" | "0") => false,
            _ => continue,
        };
        match p.attribute("name") {
            Some("ShowName") => shape.display.name = value,
            Some("ShowDiagram") => shape.display.diagram = value,
            Some("ShowFingering") => shape.display.fingering = value,
            _ => {}
        }
    }
    let fingers = node.children().find(|n| n.has_tag_name("Fingering"));
    // Earlier Cecilia exports use absolute frets and an empty barsStates attribute.
    let base = if fingers.is_none() && node.attribute("barsStates") == Some("") {
        0
    } else {
        shape.first_fret
    };
    let n = shape.frets.len();
    let decode = |p: Node| {
        let string = p.attribute("string")?.parse::<usize>().ok()?;
        let index = n.checked_sub(1)?.checked_sub(string)?;
        let relative = p.attribute("fret")?.parse::<i16>().ok()?;
        let fret = u8::try_from(i16::from(base).checked_add(relative)?).ok()?;
        Some((index, fret))
    };
    for f in node.children().filter(|f| f.has_tag_name("Fret")) {
        if let Some((i, fret)) = decode(f) {
            shape.frets[i] = Some(fret);
        }
    }
    let Some(fingers) = fingers else {
        return;
    };
    let mut groups: Vec<(u8, Barre)> = vec![];
    for p in fingers.children().filter(|p| p.has_tag_name("Position")) {
        let finger = match p.attribute("finger") {
            Some("Rank") => 3,
            Some(name) => match FINGERS.iter().position(|&f| f == name) {
                Some(i) => i as u8,
                None => continue,
            },
            None => continue,
        };
        let Some((i, fret)) = decode(p) else {
            continue;
        };
        if fret == 0 || shape.frets[i] != Some(fret) {
            continue;
        }
        let Ok(i) = u8::try_from(i) else { continue };
        if !p
            .children()
            .any(|n| n.is_comment() && n.text() == Some(IMPLICIT))
        {
            shape.fingers.insert(i, finger);
        }
        if let Some((_, b)) = groups
            .iter_mut()
            .find(|(f, b)| *f == finger && b.fret == fret)
        {
            b.last_string = b.last_string.max(i);
            b.first_string = b.first_string.min(i);
        } else {
            groups.push((
                finger,
                Barre {
                    fret,
                    first_string: i,
                    last_string: i,
                },
            ));
        }
    }
    shape.barres = groups
        .into_iter()
        .map(|(_, b)| b)
        .filter(|b| b.first_string != b.last_string)
        .collect();
}

pub(super) fn diagram(shape: &Chord, n: usize) -> String {
    let base = shape.first_fret;
    let relative = |f: u8| i16::from(f) - i16::from(base);
    let mut xml = format!(
        r#"<Diagram stringCount="{n}" fretCount="5" baseFret="{base}" barStates="{}">"#,
        vec!["1"; n].join(" ")
    );
    for (i, fret) in shape.frets.iter().take(n).enumerate() {
        if let Some(f) = fret {
            let _ = write!(
                xml,
                r#"<Fret string="{}" fret="{}" />"#,
                n - 1 - i,
                relative(*f)
            );
        }
    }
    xml.push_str("<Fingering>");
    // GPIF represents a barre by repeating a finger. Preserve which labels were implicit.
    let mut positions = shape.fingers.clone();
    for b in &shape.barres {
        let members = shape.barre_strings(b);
        let finger = members
            .clone()
            .find_map(|i| positions.get(&i).copied())
            .or_else(|| {
                [1, 2, 3, 4, 0]
                    .into_iter()
                    .find(|f| !positions.values().any(|v| v == f))
            });
        if let Some(f) = finger {
            for i in members {
                positions.entry(i).or_insert(f);
            }
        }
    }
    for (i, id) in positions {
        let Some(finger) = FINGERS.get(usize::from(id)) else {
            continue;
        };
        let s = usize::from(i);
        let Some(Some(f)) = shape.frets.get(s).filter(|_| s < n) else {
            continue;
        };
        let _ = write!(
            xml,
            r#"<Position finger="{finger}" fret="{}" string="{}""#,
            relative(*f),
            n - 1 - s
        );
        if shape.fingers.contains_key(&i) {
            xml.push_str(" />");
        } else {
            let _ = write!(xml, "><!--{IMPLICIT}--></Position>");
        }
    }
    xml.push_str("</Fingering>");
    for (name, value) in [
        ("ShowName", shape.display.name),
        ("ShowDiagram", shape.display.diagram),
        ("ShowFingering", shape.display.fingering),
    ] {
        let _ = write!(
            xml,
            r#"<Property name="{name}" type="bool" value="{value}" />"#
        );
    }
    // The frets and label remain standard GPIF. The comment distinguishes a built
    // partial voicing from a manually named diagram with the same pitches.
    if shape.omitted != 0 {
        let _ = write!(xml, "<!--{OMITTED}{}-->", shape.omitted);
    }
    xml.push_str("</Diagram>");
    xml
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_fingers_must_match_the_stopped_string_and_relative_fret() {
        let xml = r#"<Diagram>
            <Fret string="3" fret="1"/><Fret string="2" fret="2"/><Fret string="1" fret="-7"/>
            <Fingering>
              <Position finger="Rank" string="3" fret="1"/>
              <Position finger="Index" string="2" fret="1"/>
              <Position finger="Middle" string="1" fret="-7"/>
              <Position finger="Thumb" string="0" fret="1"/>
              <Position finger="Index" string="9" fret="1"/>
            </Fingering>
        </Diagram>"#;
        let doc = roxmltree::Document::parse(xml).unwrap();
        let mut shape = Chord {
            first_fret: 7,
            frets: vec![None; 4],
            ..Default::default()
        };
        restore(&mut shape, doc.root_element());
        assert_eq!(shape.frets, [Some(8), Some(9), Some(0), None]);
        assert_eq!(shape.fingers, [(0, 3)].into());
        assert!(shape.barres.is_empty());
    }

    #[test]
    fn legacy_absolute_frets_are_not_shifted_twice() {
        let doc = roxmltree::Document::parse(
            r#"<Diagram barsStates=""><Fret string="2" fret="8"/></Diagram>"#,
        )
        .unwrap();
        let mut shape = Chord {
            first_fret: 7,
            frets: vec![None; 4],
            ..Default::default()
        };
        restore(&mut shape, doc.root_element());
        assert_eq!(shape.frets[1], Some(8));
    }
}
