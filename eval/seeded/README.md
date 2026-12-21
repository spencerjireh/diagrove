# Seeded defects

Files for the seeded-defect suite (`crates/cli/tests/seeded_defects.rs`,
docs/specs/12-evals.md). They judge the strict diff, not the renderer.

- `base.drawio`: one diagram with a bold label, a plain label, a gradient, a shadow, an
  ellipse, a rhombus, a dashed outline, a coloured box, two edges and a free label.
- One `<defect>.drawio` per line of `manifest.tsv`: the base with exactly one deliberate
  change, in the cell named there.
- `X.ref.png`: draw.io's render of `X.drawio`, made by `scripts/reference/render.sh`.

All files were written for this project. To add a defect: copy `base.drawio`, make one
change, add a line to `manifest.tsv` (`name`, `category`, `cell`, `defect`), render the
reference, and run the suite. If the strict diff cannot catch it, say so in
`KNOWN_UNDETECTED` in the test and in the spec; do not leave it out.

The two small squares in the corners of every file pin the exported area, so that
moving or removing a cell cannot shift the whole image.
