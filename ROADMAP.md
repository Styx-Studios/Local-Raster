# Local Raster roadmap

**Stage: alpha** · the six core Photoshop workflows (retouch, composite, cut out, draw, paint,
exchange PSD) work end to end and save and reopen the file; four are partial in depth, none is
blocked.

Independent fork of photocraft (ArtCraft) in the Local suite. The yardstick is Adobe Photoshop
2026, measured by the generated artifacts `docs/scorecard.md` (`cargo xtask scorecard`) and
`docs/parity-checklist.md` (`cargo xtask parity`); the architecture is in `docs/architecture.md`.
History and dates: git and the release notes.

## Numbers (measured on 2026-10-10, fork version 0.6.0)

| | Value |
|---|---|
| Feature breadth | ~76% (menus 628/628, tools 56/68, panels 30/35, formats 13+4 of 31) |
| Ready for real work | ~45% (40–50%) |
| Essential practitioner features | ~61% |
| Performance budgets | 3 of 25 (`docs/scorecard.md`, measured) |

Beta needs ~75% ready and no blocking PSD gap.

## Queue (what is missing, in order)

1. **PSD that Photoshop trusts:** Save As without corruption and reopening in Photoshop; oracle floor
   145 → 200+ of 258 (#1281, #2469).
2. **Performance:** the 22 scenarios outside the budget and the GPU crash with 150 layers
   (`docs/scorecard.md`). On OpenGL documents are composited on the CPU (`AGENTS.md`, "OpenGL takes one thread").
3. **Bug backlog:** 953 open issues (2026-10-13) — the fork's issues still count.
4. **Brush and transform depth** (the "feel" of the tools).
5. **The 12 missing tools** in the toolbox (56 of 68).
6. **Pending formats:** JP2, DICOM, DPX, C2PA.
7. **Pro parity:** print, HDR and timeline; CMYK/Lab/Indexed/Bitmap/Duotone, soft proofing,
   Quick Mask, smart object stack modes, artboards and layer comps are partial.
8. **Native pen input on Linux Wayland** (tablet-v2; today through Xwayland, #79). Windows (WM_POINTER),
   macOS (AppKit) and X11 (XInput2) are done.
9. **ML:** backend not started (learned Select Subject, generative features); Photomerge
   implemented, real-world quality validation open.
10. **RTL interface:** panels, dialogs, tabs and canvas stay LTR for now; only the window chrome
    mirrors (crates/ui-egui/src/text/direction.rs).

11. **The suite's graphics start:** `craft_platform::graphics::Launch` can replace `gpu_startup.rs` once it accepts the
    app's own backends and returns a failure before telling it (`AGENTS.md`, "Starting on Windows").

## Languages

Interface: 25 catalogs in `crates/ui-egui/src/i18n/` (pt-br, zh-hans/zh-hant, es, fr, de, it, ja,
ko, ar, ru, uk, cs, pl, el, nl, da, fi, nb, sv, tr, hu, id, vi, sr…). Engine messages are still
in English.

## Suite

Since 2026-11 the app follows the craft standard (kittest guards, dialogs at the minimum width,
AA contrast on the accent, craft-palette/update/icons); what changes in the shell comes from
`docs/planos/padrao-craft.md` in the maintainer's dev-notes repository.
