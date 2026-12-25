# Sincronização com o upstream

Porta/rebrand da suíte Local: o main é nosso, o upstream é fonte de mudanças candidatas e nada entra sem revisão. Regras gerais em `docs/planos/licoes-de-porta.md` (dev-notes).

## Base

- Upstream: `storytold/photocraft`, commit **fab871da** (2026-11-01, merge do #10535; sem tag no
  commit — `git describe` dele é `v0.19.0-71-gfab871dad`, primeira tag que o contém é `v0.20.1`). A
  árvore partiu desse commit.
- `crates/compose` andou depois, por sync seletivo, até **41d6490ef** (2026-11-07, teste CMYK); a
  mudança desse commit está aqui (`crates/compose/src/cmyk/tests.rs`).
- Prova (conferida em 2026-11-21): 15 dos 17 arquivos testáveis de `fab871da^..fab871da` batem com o
  upstream; os dois que não batem (`docs/development.md`, `crates/engine/src/cmd/atn_cmds.rs`) foram
  editados no rebrand.
- Fork: `Styx-Studios/Local-Raster`, versão própria na linha `0.20.x`.
- Nada é lido de `C:\Dev\storytold` em build, teste ou release; a pasta é só referência local para a
  skill `sync-upstream`.

## craft-update vendored: fork permanente da suíte (fora do sync)

`libs/craft-libs/crates/update` está **fora do escopo** deste sync com o upstream. É um crate nosso, hospedado no `craft-libs` da suíte Local, e um **fork permanente consciente** do `craft-update` upstream — unificado nos 10 apps em 2026-11-13, com um diff de milhares de linhas contra `storytold/craft-libs/crates/update` (MSI context/migrate, pins do launcher, `offers_update`, `desktop_register`, catálogo único de apps). Nenhum diff de sync encaixa nele.

Bugfix e feature vão **direto na fonte única** — repo `Styx-Studios/local-libs` (crate `crates/update`) — e daí são replicados para os apps pelo script de sincronização (`sync.ps1 -Mode push`, guarda de hash ×10; a cópia vendored aqui é espelho). Nunca edite a cópia local diretamente: o próximo sync sobrescreve. Contribuições ao upstream só via **Issue/PR manual**, em inglês, quando o problema também existir lá - mesma política do `UPSTREAM-CONTRIBUTIONS.md` do local-office. O restante do `craft-libs` segue o fluxo normal deste documento.

`craft-platform` and `craft-i18n` (`libs/craft-libs/crates/platform`, `crates/i18n`) are ours too since 2026-12-04 and are **out of scope** for the same reason: their source is `Styx-Studios/local-libs`, they change only there and are replicated with `sync.ps1 -Crate <crate> -Mode push`; `scripts/check-mirror.sh` fails on an edited copy.

## Closing, updates and tests (ours)

`crates/ui-egui/src/closing.rs` (what holds an update back, the end of the Windows session), `system_tests.rs` and `test_temp.rs` are
ours, and so are the seams they need: `Services::{updater, system_printers}`, `services::Folders`, the `Result` of
`DiscardAutosaveFn`, `render_and_spool(.., stand_ins)`, one shared socket in `AuthDeadlineStream` and `windows_auto_backends` without
OpenGL. An upstream change to those functions is adapted, not taken as is.

## winprint vendored

`libs/winprint.rs` is `storytold/winprint.rs` at `f084d35`, byte for byte (the upstream's formatting), the same tree
as in Local Sheets and Local Vector (Local PDF has the same content). What came in with it: PDF job by stream (`17f5f1e`, `b334ebb`, `03a4fb6`,
`800a6f9`), page rendered at the job's resolution (`6f3012d`), multi-thread Direct2D factory (`f256775`), XML ticket
(`2390a37`, `cbffb07`), `PrintTicket::from_dev_mode` and `PrinterDevice::is_xps_driver` unused for now (`8ae097e`,
`bc06a7c`), the teardown of the tests' file ports (`f084d35`) and the PDFium download's build-dependencies optional
behind the `pdfium` feature (`6758393`). Left out: the upstream's CI, StepSecurity and Harden-Runner commits
(`.github/workflows/` stays at `c32b8e7` and `675a33c`) and `crates/gdi/Cargo.lock`. The app uses `winprint` through
`craft-print` with `default-features = false`, so `reqwest`, `sigstore-*` and `aws-lc-sys` are not compiled;
`deny.toml` bans `aws-lc-*` and `ring`.

## Registro de sync

A base continua `fab871da`: só pontos escolhidos entram (skill `sync-upstream`), não um bump.

| Data | Alvo (photocraft) | Pegos | Descartados relevantes |
|---|---|---|---|
| 2026-11-21 | `origin/main` do dia (rodada de segurança contra arquivo hostil) | `ab4ba9f37` (tamanhos checados nos encoders, nome no EXR, limite float do FITS, cópias de plano do VP8, bytes da miniatura EXIF), `c6a71929e` (CLUT do ICC num orçamento por perfil), `f7f2983f7` (geração pós-salvar presa ao `DocId` do documento salvo), `f373ec181` adaptado (janela do zstd em `decompress_bounded`, `atomic_write_no_follow` para o preset store, `set_permissions` pelo handle do bundle; `replace_with` com `follow` foi refeito sobre o nosso `atomic.rs`, que ainda não tinha o refactor do upstream) | `7426cb985` (orçamento do `.lpaint` pela RAM/scratch: o nosso `raster` não tem `memory::system::current()` nem `spill::scratch_capacity()`, e criar API de memória nova só por isso está fora), `4ff192733` e `50ceabe43` (orçamento de texto decodificado do SVG: não temos o caminho de retry do `craft_svg::svgz` — o nosso `crates/io/src/svg.rs` infla com `flate2` e recusa o que não for UTF-8, sem decode Latin-1) |
