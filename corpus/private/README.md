# Private corpus tier

This directory is for your own `.drawio` files: real diagrams you want Diagrove measured
against, which cannot or should not be published. Everything here except this README is
ignored by git (see `.gitignore`), and `scripts/check-no-upstream-assets.sh` fails if
anything else in this directory is ever tracked. CI never sees these files and does not
run this tier.

The files stay on your machine. The reference renderer runs in local Docker containers
and sends nothing anywhere else.

## Use

Copy files in (subdirectories are fine), then render the references with real draw.io
and measure:

```bash
scripts/reference/render.sh corpus/private
```

```bash
cargo run --release -p diagrove-cli -- parity corpus/private --out parity-out/private
```

`render.sh` writes `X.ref.png` beside each `X.drawio`, plus `X.pN.ref.png` for page N of
a multi-page file. It skips references that already exist; pass `--force` to redo them
after changing a file. The report is `parity-out/private/report.html`, which is also
ignored by git. It names every page and lists what the renderer knows it left out.

Only `.drawio` files are picked up. Diagrams saved as `.drawio.svg`, `.drawio.png` or
`.xml` need to be exported as `.drawio` first.

## Sharing a finding

Do not copy a private file into another tier. If one shows a rendering gap worth
tracking, write a new small diagram from scratch that reproduces it and add that to
`corpus/feature` or `corpus/real` (docs/specs/01-licensing.md, R4).
