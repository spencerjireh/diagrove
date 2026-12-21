# eval

Inputs and records of the evals in [docs/specs/12-evals.md](../docs/specs/12-evals.md).

| Path | What it is |
|---|---|
| `known-failures.tsv` | Pages that fail the strict diff in the gated tiers. CI is green when exactly these fail |
| `history.tsv` | One line per number per scorecard run, appended by `diagrove scorecard` |
| `seeded/` | Diagrams with one deliberate defect each, and draw.io's renders of them |
| `features.tsv` | Inventory of draw.io's features (`kind`, `name`, `source`), extracted from upstream source |
| `census.tsv` | How often each feature occurs in the external corpus (`kind`, `name`, `files`, `pages`, `cells`) |
| `fixtures/` | Inputs for evals of later stages; no harness reads them yet |

`features.tsv` and `census.tsv` are optional; the scorecard says what it fell back to
when one is missing.
