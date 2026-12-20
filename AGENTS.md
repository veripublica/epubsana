# epubsana: detail for code agents and maintainers

`README.md` is the short introduction. This file holds the detail and is kept
true at every release. Each fixer's exact edit and its declines are in
[`docs/FIXERS.md`](docs/FIXERS.md), and the walk-through for people, with the
`--apply` workflow and full JSON examples, is in
[`docs/USAGE.md`](docs/USAGE.md). Past changes: `CHANGELOG.md`. API docs:
<https://docs.rs/epubsana>.

Figures below name the versions they were measured on.

## Scope

epubsana repairs EPUB files. It is the fixer in a chain: epubveri detects,
epubsana repairs, epublift modernizes. It turns the findings of
[epubveri](https://github.com/veripublica/epubveri) that are safe to fix into
edits a person or a program approves one at a time, applies them, checks the
result and reports what changed.

- **A fixer exists only where there is exactly one correct, content-preserving
  repair.** Everything else is reported and left alone. Reaching 100% of findings
  is not the aim.
- **epubsana repairs what epubveri reports, and nothing else.** It is not a second
  validator. A finding that looks wrong is a question for epubveri, not a local
  guard here. Fixers dispatch on the finding's id, its stable `rule` key and its
  `params`, never on message text.
- **Where a parser recovers the same way every time, the repair writes down what
  readers already render,** not what the author may have meant.
- **The specs decide:** EPUB 3.3, CSS and XHTML, with epubcheck parity as the
  floor. Where EPUB 2 and EPUB 3 both allow a form, a fix emits the current one,
  such as `<meta charset="utf-8">`.
- **Every frontend calls the one core `repair()`:** the CLI, the WebAssembly
  package and epublift. The same book with the same approvals comes back byte for
  byte the same from each.

There are 85 fixers. Three act on findings below error severity
(`opf.metadata.empty_element`, `opf.manifest_item.non_preferred_media_type`,
`opf.guide.duplicate_reference`), so they clear findings without moving the error
count.

### How a run works

`Workspace::load` → `detect` (epubveri) → `fixers::plan` → the caller approves or
rejects each fix → apply → `detect` again → report.

If the count of any `(id, rule)` pair rose after applying, the journal is bisected
to find the fix responsible, that fix is marked `reverted`, and the rest are
replayed. A rise under a fix that lowered the fatal count, or that cleared a rule
which stops the validator seeing the book, is accepted as *revealed*: those
findings were always there. The report gives the count, and running again can
repair some of them.

While nothing has been edited, `detect` validates the original bytes. After edits
it validates the re-serialized container.

Some fixers ask the detector before proposing: `fix.svg_attribute_case` applies its
renames to a copy of the book and leaves out what epubveri still reports, and
`fix.svg_element_case` also leaves out every rename in a document where any other
`(id, rule)` count rises. A new fixer should reuse this rather than keep its own
table of what is allowed.

## What it declines to do

- **Guess.** If choosing a value means choosing what the author meant, it declines:
  two candidate identifiers, `lang` and `xml:lang` carrying different real values,
  a reference path matching several files, a fragment defined in several documents.
- **Invent content.** `<title>` is filled only from the book's own TOC label, first
  heading, or `dc:title`, in that order.
- **Modernize.** It keeps the NCX and other legacy features, and makes them valid
  in place. Upgrades are epublift's job.
- **Normalize the container on the way through.** A defect it did not propose and
  you did not approve is left as it was, even a misplaced `mimetype`.
- **Delete an NCX entry whose target is absent from the book.** Where exactly one
  file carries that name, the path is repointed; otherwise the entry stays.
- **Repair malformed CSS or invalid CSS values.** It handles three CSS findings:
  `css.font_face.missing_target`, `css.stylesheet.unterminated` and
  `css.url.missing_resource`. epubveri's advisory CSS checks (`--advisory`, such as
  ADV-024) are not requested, reported or repaired.
- **Remove `page-map` from an EPUB 3 spine,** at present. Removing it would lose the
  page numbers Adobe readers show.
- **Edit a book.** Some findings are an editor's job. epubsana is an engine, with no
  editor and no library database.

## Install

Pre-built binaries are attached to every
[GitHub Release](https://github.com/veripublica/epubsana/releases/latest), for macOS
(Intel and Apple Silicon), Windows (x64 and ARM) and Linux (x64 and ARM, each as a
fully static `musl` build plus a dynamically linked `gnu` variant). They need no
toolchain. The browser version is at <https://veripublica.github.io/epubsana/>.

```sh
cargo install --locked epubsana         # the CLI
npm install @veripublica/epubsana-wasm  # WASM bindings for the browser
```

`--locked` builds with the exact dependency versions the release was tested
against. On Windows, Rust also needs Microsoft's linker, which comes with
[Build Tools for Visual Studio](https://visualstudio.microsoft.com/visual-cpp-build-tools/)
when you tick *Desktop development with C++*.

## CLI

Conforms to the [veripublica CLI convention v0.7](https://github.com/veripublica/conventions/blob/main/CLI.md).

```
epubsana -i <PATH> [OPTIONS]
```

| Option | Meaning |
| --- | --- |
| `-i`, `--input <PATH>` | The input. Positional paths are not accepted. |
| `-o`, `--output <PATH>` | Output path. Default `<input-stem>_fixed.epub` beside the input. Must not be the input. |
| `-f`, `--force` | Permit replacing an existing output file. Never lifts the output-equals-input refusal. |
| `--format <FORMAT>` | `human` (default) or `json`. |
| `--dry-run` | Report what would happen; change nothing on disk. |
| `-y`, `--yes` | Approve every fix, no prompts. Not permission to overwrite; that is `-f`. |
| `--auto-safe` | Apply `AutoSafe` fixes without asking; prompt for the rest. |
| `--apply <LIST>` | Apply exactly the listed fixes and ask nothing. Comma-separated 1-based plan indices and/or fix ids. For a plugin or script that has already asked a person. |
| `--goal <valid\|openable>` | The bar the exit code measures. Default `valid`. |
| `-v`, `--verbose` | Show each fix's rationale. |
| `-V`, `--version` | Print the version and exit `0`. |
| `-h`, `--help` | Print help and exit `0`. |

With no mode flag, every fix prompts `[y/N]`. Both goals propose the same fixes
today; the goal changes only what counts as success.

### Exit codes

| Code | Meaning |
| --- | --- |
| `0` | The goal was met. `valid`: no fatal or error findings remain. `openable`: no fatal findings remain, even if errors do. |
| `1` | The goal was not met: fixes were declined, or defects epubsana cannot fix remain. |
| `2` | It could not run: usage error, unreadable EPUB, `-o` equal to the input, existing output without `-f`, unanswerable prompt, or an I/O failure. |

Severity has five values, and a fatal is not an error. `ChangeReport` keeps
`fatals_*` and `errors_*` apart, so read both.

### JSON report

`--format json` prints one object on stdout, in the shared envelope
([FORMATS.md](https://github.com/veripublica/conventions/blob/main/FORMATS.md)) that
epubveri also emits. Top level: `tool`, `tool_version`, `convention`, `status`,
`inputs`.

Each input has `path`, `status`, `output`, `summary` and `items`, or `error` when
the run failed.

- **`summary`:** `*_before` and `*_after` for fatals, errors, warnings, infos and
  usages; `applied`, `skipped`, `proposed`, `reverted`; `goal`; and `dry_run: true`
  on a dry run.
- **Each item:** `type: "fix"`, `outcome`, `code`, `rule`, `severity`, `location`,
  `message`, and `data` with `index`, `fix_id`, `tier` and `changes` (`path`,
  `note`).

Outcomes are `applied`, `skipped`, `proposed` and `reverted`. Tiers are `auto_safe`
(one correct, content-preserving fix, safe unattended) and `confirm_needed` (a good
fix that makes a visible change). Full examples are in `docs/USAGE.md`.

## API

### Rust

```rust
use epubsana::{repair, Confirmer, Decision, Goal, Policy, ProposedFix, Workspace};

struct ApproveAll;
impl Confirmer for ApproveAll {
    fn decide(&mut self, _fix: &ProposedFix) -> Decision { Decision::Approve }
}

let mut ws = Workspace::load(&bytes)?;
let report = repair(&mut ws, Goal::Valid, Policy::AskEach, &mut ApproveAll)?;
if report.changed() {
    std::fs::write("book_fixed.epub", ws.serialize()?)?;
}
```

- **`Workspace`:** `load`, `serialize`, `detect`.
- **`repair(ws, goal, policy, confirmer)`:** the whole contract, returning a
  `ChangeReport`.
- **`Policy`:** `AskEach`, `AutoSafeThenAsk`, `DryRun`.
- **`ChangeReport`:** `fixes` (each a `ReportedFix` with an `Outcome`),
  `fatals_before`/`after`, `errors_before`/`after`, `goal`, `goal_met`, and
  `revealed`.
- **`fixers::plan(&report, &ws, goal)`:** the proposals, without applying anything.
- **`envelope`:** maps a `ChangeReport` to the JSON the CLI emits.

epubveri's types are in this API, so moving its floor is always a minor release.

### WebAssembly

`@veripublica/epubsana-wasm` exposes `Session` and `version()`. `Session.load(bytes)`
reads a book, and `plan()` returns the proposals. `repair(approved, goal)` runs the
core `repair()` on the listed plan indices, always from the book as loaded, so
calling it again replaces the previous run. After that, read `revealed()`,
`report(goal)` and `result_bytes()`. See
[`epubsana-wasm/README.md`](epubsana-wasm/README.md).

## Limits

- **Inflated size:** a book with an entry past 64 MiB, or past 256 MiB in total, is
  refused whole (`MAX_ENTRY_BYTES`, `MAX_BOOK_BYTES`). The largest book in my test
  library inflates to 86.5 MB.
- **XML:** every parse first goes through epubveri's `xmlguard`: depth 256, 256
  attributes per element, 1,000,000 elements, and entity expansion up to the entry
  limit. A document past any of them is left untouched and gets no proposal.
- **Planned once.** Proposals are built from the first detection, so a fixer that
  cannot parse a document before an earlier fix cleans it up declines that document
  until the next run. Running again on the output can help.
- **The container writer** (`src/zipwrite.rs`) copies untouched entries verbatim:
  both headers, data descriptor and order, with only the offset patched. Rewritten
  entries keep their header fields; CRC and sizes follow the new data, deflated at
  level 9. Bytes outside
  every entry are not written. `zip` is used for reading only.
- **MSRV** is Rust 1.95. Pure Rust, with no C dependencies.

## Measurements

From a private library of real books, one person's, so a number here says nothing
about books unlike those. A zero means only that this library holds no such case.

| Date, version | Books | Result |
| --- | --- | --- |
| 2026-10-28, 0.36.0 | 562 | Written with no fix applied, each book comes back byte-identical. |
| 2026-11-04, 0.37.0 → 0.38.0 | 562 | `(id, rule)` counts before and after, plan, outcomes and repaired bytes: no difference. No hostile file was tried. |
| 2026-11-04, 0.38.0 → 0.39.0 | 562 | Every fix approved: exactly 3 books change, each through `fix.email_as_http_url`, with one fewer error and no fix reverted. |
| 2026-11-11, 0.39.0 → 0.40.0 | 562 | Every fix approved: plan, outcomes and repaired bytes unchanged. epubveri 0.40.1 reports more errors in 19 books, so 6 no longer end valid. |
| 2026-11-13, 0.40.0 → 0.41.0 | 562 | Every fix approved: findings (with their severity), plan, outcomes and repaired bytes unchanged. Every book here with a CSS parse error is EPUB 2, so the change of severity in EPUB 3 does not show. |
| 2026-11-18, 0.41.0 → 0.42.0 | 562 | Every fix approved: findings (with their severity), plan, outcomes and repaired bytes unchanged across the epubveri 0.46.0, `Block::closed` and epubveri 0.47.0 steps. The new `fix.br_clear_without_float` is applied in 6 books (35 findings), none reverted; those 6 end with no error. Nothing else moves. |
| 2026-11-22, 0.42.0 → 0.43.0 | 562 | Every fix approved, measured one step at a time. `fix.body_link_colors` changes 1 book (4 findings cleared); the other nine new fixers, and `fix.mimetype_packaging` now storing a compressed `mimetype`, change none. The epubveri 0.48.0 step changes plan, outcomes and repaired bytes in no book; the 0.49.0 step moves 12 `<body text>` findings in 2 books to `htm.obsolete_attribute` at the same count, and their plans and bytes stay the same. Outside this library, 31 sets of epub-test-books (696 at `8049bd2`) change and each ends with no error, and Doitsu's sample book goes from 99 errors to 0. |
| 2026-11-22, 0.43.0 → 0.44.0 | 562 | Every fix approved, with epubveri 0.50.0, styloria 0.23.1 and zip 9.8.1: findings (with their severity), plan, outcomes and repaired bytes unchanged in every book. The same holds for the 690 of 696 epub-test-books sets that load and for Doitsu's sample book. |
| 2026-11-29, 0.44.0 → 0.45.0 | 562 | Every fix approved, with epubveri 0.51.1 and styloria 0.23.2: findings (with their severity), plan, outcomes and repaired bytes unchanged in every book. In the 710 of 716 epub-test-books sets (at `8fd98909`) that load, plan, outcomes and repaired bytes are unchanged; findings move in 5 sets, as epubveri's release note says, and no fix reads them. |
| 2026-11-29, 0.45.1 → 0.46.0 | 562 | Every fix approved: findings, plan, outcomes and repaired bytes unchanged in every book, and in the 710 epub-test-books sets that load; no book here has a spine itemref whose file lost its manifest item. On the book reported on MobileRead that has one, the new `fix.manifest_item_restore` replaces the drop and the book ends with no finding. |
| 2026-11-29, 0.46.0 → 0.46.1 | 562 | The update round's lock (epubveri 0.51.2, zip 9.9.0, zlib-rs 0.6.9, crc32fast 1.5.6, constant_time_eq 0.6.2). Every fix approved: findings, plan, outcomes and repaired bytes unchanged in every book, and in the 710 epub-test-books sets that load. |
| 2026-11-29, 0.46.1 → 0.47.0 | 562 | Every fix approved: findings, plan, outcomes and repaired bytes unchanged in every book, and in the 710 epub-test-books sets that load; none of them has a `<wbr>`. On copies of the 587 EPUB 2 books of both sets with one `<wbr/>` written into each content document, the new `fix.wbr_epub2` is applied in 17,213 of the 17,252 documents that draw the finding, none reverted, and each repaired document is byte-identical to the original's repair but one, where the copy itself changed the file's encoding. |
| 2026-12-04, 0.47.0 → 0.48.0 | 574 | Every fix approved, with epubveri 0.55.0: plan, outcomes and repaired bytes unchanged in every book. epubveri reports new errors in some (`target` on a link in EPUB 2, and text not in Unicode Normalization Form C), so 11 books no longer end valid. In the 908 of 914 epub-test-books sets (at `eae787a1`) that load, the plan changes in 3: one finding was false and is gone, and two manifest items with `href="?x"` are now reported under another rule and left alone. |
| 2026-12-04, 0.48.0 → 0.49.0 | 574 | Every fix approved: 21 books change, 11 through the new `fix.link_target` and 10 through the new `fix.text_nfc`, none reverted, and 11 more books end valid. In the 908 of 914 epub-test-books sets (at `eae787a1`) that load, 6 change and all 6 end valid. On copies of the books with one byte that is not UTF-8 written into each of 23,774 chapters, 0.49.0 keeps the byte in all 2,505 chapters it edits; the code before the fix lost it in all 2,502 it edited. |
| 2026-12-05, 0.49.0 → 0.50.0 | 575 | Every fix approved, with epubveri 0.56.0 and styloria 0.24.0: findings, plan, outcomes and repaired bytes unchanged in every book. In the 908 of 914 epub-test-books sets (at `eae787a1`) that load, 2 change, both repaired by a new or widened fix (`direction-inherit`, `button-is-no-hyphen`). On copies upgraded by epublift (repair, upgrade, repair), the new and widened fixes repair 48 findings in 9 of the 12 books that carry these errors, none reverted. |
| 2026-12-09, 0.50.0 → 0.51.0 | 1,624 (shelf and epub-test-books) | Every fix approved, measured one step at a time. With epubveri 0.57.0 and styloria 0.25.0 alone: findings, plan, outcomes and repaired bytes unchanged in every book. With the new `fix.stray_end_tag`: exactly six books change, the epub-test-books sets built for it, each from one fatal to no finding, none reverted; the sets it must decline are left. No shelf book has the shape. |
| 2026-12-10, 0.51.0 → epubveri 0.58.0 | 1,635 (shelf and epub-test-books at `137d068c`) | Every fix approved: plan, outcomes and repaired bytes unchanged in every book, none reverted. epubveri now reports EPUB 2 style sheets that go beyond CSS2, so findings change in 314 books, all under `css.css2.*`; in 5 of them a few appear only after `fix.package_version` makes the book EPUB 2, and are counted as revealed. 142 shelf books and 54 epub-test-books sets that ended valid no longer do. |
| 2026-12-10, with `fix.border_current_color` | 1,635 (shelf and epub-test-books at `137d068c`) | Every fix approved, against the same code without it. 31 shelf books change: `currentColor` goes from 32 style sheets' border shorthands, none reverted, 56 `css.css2.value` findings go and no other count moves, and 11 books end valid. Applied alone, each rewritten file differs from its original only by the deleted keyword and its whitespace. |
| 2026-12-10, with four more CSS2 repairs | 1,635 (shelf and epub-test-books at `137d068c`) | Every fix approved, against the code before them. 120 books change, 198 fixes, none reverted: 110 unused `@namespace` rules deleted, 82 `grey` or `overflow: unset` rewritten, 4 `@charset` labels quoted, 2 pseudo-elements written with one colon. 198 findings go and no other count moves; 25 books end valid. Applied alone, each changed file differs from its original only by that edit. |
| 2026-12-18, 0.52.0 → 0.53.0 | 1,406 (452 shelf books, epub-test-books v0.14.0) | Every fix approved, with epubveri 0.59.0 and the round's lock: findings, plan and outcomes unchanged in every book but two, none reverted. The two are the epub-test-books sets for `&lang=` in a link (#955, #958): 0.52.0 wrote `〈` into the URL, 0.53.0 writes `&amp;lang=` and both end with no finding. Repaired bytes change in 253 books through deflate level 9: 184 smaller, 69 larger, 0.04% smaller in all; the largest growth is 1.6%, in a sample of scrambled text, where zlib-rs at level 9 compresses worse than at 8. No shelf book draws `fix.entity_missing_semicolon`. |
| 2026-12-20, 0.53.0 → 0.54.0 | 1,513 (452 shelf books, epub-test-books v0.16.0) | Every fix approved, measured one step at a time. With epubveri 0.61.0, styloria 0.26.0 and the round's lock alone: plan, outcomes and repaired bytes unchanged in every book; epubveri reports new findings (mostly EPUB 2 rules SPEC-010 to SPEC-017), and 7 shelf books that ended valid no longer do. With the six new fixes: 76 books change, 81 fixes, none reverted, each taking away its own finding and no other count rising; the 7 books end valid again and 27 more shelf books do. The fix for comments and CDATA in `fix.entity_missing_semicolon` changes no book here. |

Before a release, `scripts/preflight.sh` runs everything CI runs. At 0.54.0,
`cargo test --workspace` passes 707 tests. It also runs `examples/test_books.rs`:
`repair`, every fix approved, over the latest epub-test-books release, failing on a
worse verdict, a new U+FFFD or a character that disappears from the book (RELEASING
§4). `examples/fuzz.rs` corrupts two defective
seed books and runs each result through `repair()` with every fix approved, looking
for panics.

## Layout

| Path | What |
| --- | --- |
| `src/lib.rs` | Core types and `repair()`: journal, bisect, revert. |
| `src/fixers.rs` | Every fixer, `plan()`, and their tests. |
| `src/workspace.rs` | The book in memory: reading, edits, `detect`. |
| `src/zipwrite.rs` | The container writer. |
| `src/envelope.rs` | The JSON envelope. |
| `src/entities.rs` | HTML named character references to their characters. |
| `src/main.rs` | The CLI. |
| `epubsana-wasm/` | WebAssembly bindings and the demo page. |
| `docs/FIXERS.md` | The specification of each fixer. Written before its code. |
| `docs/USAGE.md` | The guide for people. |
| `examples/fuzz.rs` | The mutation fuzzer. |
| `scripts/` | `bump.sh`, `preflight.sh`, `wait-runs.sh`, `release-verify.sh`. |

## Build and test

```sh
cargo build --release
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
cargo fmt --all --check
cargo build -p epubsana-wasm --target wasm32-unknown-unknown --locked
wasm-pack build epubsana-wasm --target web
cargo run --release --example fuzz
```

To add a fixer:

1. Spec it in `docs/FIXERS.md` first.
2. Dispatch on `rule` and `params`.
3. Give every guard a test that fails when the guard is removed.
4. Check it on real books, diffing per book, because a total can hide a traded
   defect.

There must be one `styloria`, one `epubveri` and one `zip` in the lock. Preflight
fails otherwise.

## Contributing and licence

`AGPL-3.0-only` (until 0.49.0 also offered under a commercial licence; that
offer has ended). `LICENSING-FAQ.md` explains what it asks of whom. The books you
repair are yours. Pull requests are welcome under AGPL-3.0-only, with no
contributor agreement (`CONTRIBUTING.md`). Security reports: `SECURITY.md`.
