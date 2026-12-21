# External corpus tier

Diagrams drawn by other people in the real editor, taken from the documentation of
open-source projects. They show how Diagrove does on files nobody wrote with Diagrove in
mind, which the authored tiers cannot.

The diagrams are not in this repository. `manifest.tsv` lists where each one lives
(repository, exact commit, path, licence) and a script downloads them into this
directory, which git ignores apart from this README and the manifest.
`scripts/check-no-upstream-assets.sh` fails if anything else here is ever tracked. CI
does not run this tier.

## Use

```bash
scripts/fetch-external-corpus.sh
```

```bash
scripts/reference/render.sh corpus/external
```

```bash
cargo run --release -p diagrove-cli -- parity corpus/external --out parity-out/external
```

Two more commands read this directory without comparing images: the crash and hang
gate, and the feature census that `eval/census.tsv` is made from.

```bash
cargo run --release -p diagrove-cli -- gate corpus/external --output parity-out/gate-external.tsv
```

```bash
cargo run --release -p diagrove-cli -- census corpus/external --output eval/census.tsv
```

## What is in the manifest

300 files from 199 repositories owned by 113 accounts: 153 Apache-2.0, 140 MIT, 7 BSD.
At the pinned commits they hold 381 pages and 18,181 cells.

The entries were found on 2026-12-15 with GitHub code search for `.drawio` files, by
organisation and by file size. A file was kept when:

- GitHub reports the repository's licence as Apache-2.0, MIT, BSD-2-Clause,
  BSD-3-Clause or CC-BY-4.0, and the repository is not a fork. MIT-0 and other
  licences were left out, permissive or not, to keep to the list below.
- The repository is not one of draw.io's own, its name does not suggest a copy of
  draw.io or its libraries, and the path does not contain `template`.
- The `<mxfile>` element carries the `host` and `agent` or `version` attributes the
  editor writes, so files produced by scripts and generators are left out, as are
  paths that say so (`fixture`, `generated`, `output`).
- It has at least 10 cells, at most 12 pages and is under 2 MB.
- No other kept file has the same bytes, or the same file name and cell count.

draw.io at the pinned reference images renders 364 of the 381 pages. The other 17
(in 15 files) fail inside its export with `Cannot read properties of undefined
(reading 'drawShape')`, also when rendered one at a time, so they have no reference
and are not measured.

At most five files come from one repository; selection went round the repositories
one file at a time, so 150 of the 199 contribute a single file. The mix leans towards
cloud architecture diagrams, because that is what projects publish most.

## Rules for the manifest

- Only files from repositories under a permissive licence (Apache-2.0, MIT, BSD, CC-BY).
  Repositories with no clear licence are left out.
- Nothing from draw.io's own repositories: its templates and example diagrams carry
  separate terms (docs/specs/01-licensing.md).
- Every entry is pinned to a full commit, so the tier does not change under us.
- Skip trivial files (under 10 cells) and duplicates, and keep to about five files per
  repository so that no project's house style dominates the numbers.
- The files stay out of git even though their licences would allow copies: several
  embed vendor icons whose terms differ from the repository's licence.

## Sharing a finding

Do not copy an external file into another tier. If one shows a rendering gap worth
tracking, write a new small diagram from scratch that reproduces it and add that to
`corpus/feature` or `corpus/real`.
