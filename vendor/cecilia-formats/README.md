# Cecilia formats 0.51.0

Source from the published crate at [c51535b](https://github.com/kjmcnamara1/cecilia/tree/c51535bc8936d771004bce5f7c520361b3ff7f5a/crates/cecilia-formats), used under the MIT license. This copy contains the library and its unit tests. Examples and corpus tests are excluded.

OpenGuitarPro keeps chord fingering, fret offsets and barre geometry in the same diagram as the frets. GP4/5 store a signed byte per string. GPIF uses positions on the diagram, ordered from the bass string. The package override can be removed once upstream preserves these attributes.

The diagram properties ShowName, ShowDiagram and ShowFingering are stored per item in both the collection and working set. Label-only items without a Diagram node remain editable.

The GP5 reader and writer honor the per-note swapAccidentals bit for fretted notes. The bit switches the default sharp or flat for the bar key. See [PyGuitarPro GP5](https://pyguitarpro.readthedocs.io/en/stable/_modules/guitarpro/gp5.html) and [alphaTab GP3–5](https://github.com/CoderLine/alphaTab/blob/develop/packages/alphatab/src/importer/Gp3To5Importer.ts).

GP4/5 chord flags represent included tones. The reader treats seven zero bytes from earlier Cecilia exports as unspecified. See [PyGuitarPro chord fields](https://pyguitarpro.readthedocs.io/en/stable/_modules/guitarpro/gp4.html). GPIF diagram comments carry explicit omission choices for OpenGuitarPro. A foreign editor may remove these comments.

GPIF export follows each string into the adjacent bar of the same voice. This preserves both tie endpoints and hammer-on or pull-off destinations across barlines. A written rest or an empty intervening bar ends the link.
