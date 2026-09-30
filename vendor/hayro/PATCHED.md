# hayro 0.7.1, patched

This is `hayro` 0.7.1 from crates.io, unchanged except for one fix in
`src/renderer.rs`, marked `OnePDF patch`. The root `Cargo.toml` and
`OnePDFWeb/Cargo.toml` point `[patch.crates-io]` here, so the phone, the web
build and the tests all draw with it.

## What it fixes

A tiling pattern's tile is drawn into a cell as wide as the pattern's step,
then repeated. The cell was sized by the step alone, clamped to what a `u16`
holds. mPDF writes `/XStep 99999 /YStep 99999` for a pattern it means to paint
once, so the cell became 65535 × 65535 pixels: a 17 GB allocation, and the
process aborted. A real 14-page mPDF report crashed the engine on its first page.

The cell now reaches no further than the canvas's farthest corner plus one tile,
which shows exactly what a cell a whole step wide would, since no second tile
lands on the canvas either way; and never past 4096 pixels a side.

The same code is on hayro's `main` branch as of 2026-09-24. When a release fixes
it, drop this directory and the two `[patch.crates-io]` entries.

hayro is dual-licensed MIT or Apache-2.0; both licences are kept beside it.
