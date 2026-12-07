<!--
Thanks for contributing to Local Raster.

Base the PR on `main`, the only integration branch. Delete the sections that do not apply.
-->

## What changes

<!-- Which behaviour is different afterwards, and why. If it closes an issue, write `Fixes #123`. -->

## How you verified it

<!-- The commands you ran and what they said. Per crate is enough and preferred:
     `cargo test -p <crate>`. CI runs the whole workspace on every PR. -->

- [ ] `cargo fmt --check` (on the crates I touched, never `--all`)
- [ ] clippy with `-D warnings` on the crates I touched
- [ ] tests pass on the crates I touched
- [ ] `cargo xtask layers` (if I touched a crate boundary or L0-L6)
- [ ] `cargo xtask parity` and `docs/parity-checklist.md` regenerated (if I added or changed commands)

**Tests.** New behaviour needs a test at the right scale: unit, crate integration or end to end. For a
bug fix, **confirm the test fails before the fix**.

## Never-crash

Every file, command, MCP call, preferences file and keystroke is untrusted input
(`AGENTS.md`, `docs/contributing.md`).

- [ ] No new `unwrap`/`expect`/`panic!`/`unreachable!`/`todo!` outside tests
- [ ] No indexing or slicing with a position taken from the input (`get`, and strings only at a
      character boundary); checked or saturating arithmetic; input-sized allocations are bounded;
      recursion has a limit
- [ ] No new `unsafe`
- [ ] Every crash fixed has a synthetic regression test

## Provenance

- [ ] No asset copied from a proprietary product (Photoshop and the like); public specs and observation only
- [ ] No font file committed here (fonts live in `assets/craft-fonts/`, a mirror of
      [`Styx-Studios/local-libs`](https://github.com/Styx-Studios/local-libs))
- [ ] Every new asset has a line in `ATTRIBUTION.md`
- [ ] No `git+` dependency (CI checks this)

## Documentation

- [ ] Docs updated if the documented behaviour changed (`docs/`, `book/`, the crate's README)

## What the reviewer should look at first

<!-- The decision you are least sure about, a deliberate constraint you want pinned, or a
     behaviour change that existing users will notice. -->
