# Cecilia engrave 0.51.0

Source from the published crate at [c51535b](https://github.com/kjmcnamara1/cecilia/tree/c51535bc8936d771004bce5f7c520361b3ff7f5a/crates/cecilia-engrave), used under the MIT license. Bundled fonts retain their OFL licenses in fonts/. Examples are omitted.

OpenGuitarPro lays out visible tracks together. They share rhythmic columns, system breaks and score annotations while retaining their individual staff settings and beat references.

Dynamics and hairpins use separate rows for voices that need them. A wedge spanning bars is grouped by voice before being split into systems. Its two lines carry the same track and voice metadata as the notes.

Octave signs shift staff notation while preserving TAB positions. Voice-specific lines are measured before lyrics and resume on each system.

Left and right fingerings share their symbols with the editor. Each rhythmic column reserves space for the preceding fingerings, including separate voices at a unison.

Numbered notation uses the written pitch, shares beat columns and note selection marks with the other staves, and stacks chords above each voice’s rhythm lines.

A page expands to fit an oversized system even for a single track, so combined staves and stacked chords can scroll without clipping.

Free text uses the measured beat columns, wraps at the system edge and shares rows where labels fit. The page exposes a hit rectangle for each displayed line, linked to its original beat.

Timer labels share the free text layout. Page.timers links each beat to its text item and hit rectangle so the application can update elapsed times without reflow.

Standard, rhythmic TAB and numbered staves use MasterBar::joins_beam. Secondary beam breaks also apply on TAB. Standard notation inverts the group direction after the vote across its noteheads.

A two-bar simile stays on one system so both halves share the barline that carries the sign. The saved layout overrides are unchanged.

Systems with directions reserve space below free text for Segno and Coda symbols and italic jump instructions. Only the top staff draws them.

Free-time transitions repeat the time signature even without a meter change. Page records the staff warning item ranges so the editor can hide them under the caret without reflow.

PageScroll retains manual line breaks, bar widths and beat offsets while laying out the full score on one vertical canvas without page numbers.

layout::diagrams::draw paints explicit finger numbers after the barre and reserves a separate row below the strings for the same labels in print and on screen.

Chord visibility affects beat spacing, hit regions and both diagram placements. The chord library keeps the full set, including hidden items. Options::diagram_sizing controls header scale, horizontal header gap in tenths of a staff space, and beat scale. Beat layout and hit testing use the same scaled rectangles.
