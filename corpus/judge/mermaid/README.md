# Sources for the Mermaid judge

Read by `diagrove-mermaidjudge` (`crates/mermaidjudge`, 12-evals M1 to M4). Every
`.mmd` file here was written for this project from `docs/specs/06-mermaid.md`; none is
copied from Mermaid's repository, tests or documentation (licensing rule R4).

| Folder | Files | |
|---|---|---|
| `flowchart/` | 186 | accepted flowcharts (`fc-*`) |
| `sequence/` | 104 | accepted sequence diagrams (`sq-*`) |
| `class/` | 96 | accepted class diagrams (`cl-*`) |
| `state/` | 74 | accepted state diagrams (`st-*`) |
| `er/` | 56 | accepted ER diagrams (`er-*`) |
| `invalid/` | 108 | sources that must be refused with kind `parse` (`no-*`; `no-cl-*`, `no-st-*`, `no-er-*` are of the three types of the third round) |
| `unsupported/` | 68 | must be refused with kind `unsupported`: 33 use syntax of a built type the contract leaves for later (`un-fc-*`, `un-sq-*`, `un-cl-*`, `un-st-*`, `un-er-*`), 35 start another diagram type (`un-type-*`) |
| `live/` | 28 | for M4 (live blocks): 18 accepted sources (`lv-*`) and 10 that must be refused (`lr-*`); they have no expected structure, since M4 compares a block with what `diagrove mermaid` writes for the same source |
| `expected/` | 516 + 2 | per accepted source, the structure upstream Mermaid 13.0.0 extracts, in the contract's JSON; `upstream-refusals.json` (what upstream does with each refused source); `upstream-differences.json` (where the adapter followed the contract's wording over upstream's model) |

`refusals.json` gives, per refused source, the kind and the lines the error may name.
There is more than one line only where "the first thing that is wrong" can fairly be
read two ways (an unclosed block: the line that opens it, or the end of the source);
the line upstream names is always among them. Seventeen sources have more than one.

`expected/` is written by `scripts/reference/mermaid/run.sh` and committed;
`run.sh --check` fails when the committed files differ from what upstream gives. After
adding or changing a source, run `run.sh` and commit the result.

`contract-only.json` names the sources upstream cannot be the oracle of, each with the
sentence of the contract it stands on: the contract accepts, refuses or reads them and
upstream 13.0.0 does otherwise. `run.sh` keeps the expected file of such a source as
it is (it is written by hand from the sentence) and records what upstream does with
it in `expected/upstream-differences.json`.
