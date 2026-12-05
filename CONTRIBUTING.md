# Contributing

Contributions are welcome. `epubsana` is licensed under **AGPL-3.0-only**
([`LICENSE`](./LICENSE)), and so is everything contributed to it: by opening a
pull request you agree that your contribution is licensed under AGPL-3.0-only,
and you confirm that you have the right to license it that way. You keep the
copyright in your work. There is no contributor agreement to sign.

## The most useful contribution

A book that `epubsana` repairs wrongly, or a repair it should make and does not.
Please [open an issue](https://github.com/veripublica/epubsana/issues) with the
smallest book that shows it, the output, and what you expected.

## Before a pull request

- For anything larger than a small fix, open an issue first, so we can agree on
  the approach before you spend time on it.
- **A fix is admitted only if there is exactly one correct repair that keeps
  the content.** Each fixer is specified in
  [`docs/FIXERS.md`](./docs/FIXERS.md) before it is written: what it changes,
  why that is safe, and when it declines.
- epubsana repairs what `epubveri` reports. A finding that looks wrong belongs
  in an [epubveri issue](https://github.com/veripublica/epubveri/issues), not
  in a guard here.
- Don't commit test books. Tests build the files they need in code.
- `cargo fmt --check`, `cargo clippy --workspace --all-targets` and
  `cargo test --workspace` must pass.

Questions: baris@kayadelen.com
