<p align="center">
  <img src="assets/app-icon/hicolor/256x256/apps/com.localraster.app.png" width="96" height="96" alt="Local Raster icon">
</p>

<h1 align="center">Local Raster</h1>

<p align="center">
  A layered image editor for Windows and Linux, with real PSD files. Works offline, needs no account, written in Rust.<br>
  <a href="https://github.com/Styx-Studios/Local-Raster/releases/latest">Download</a> ·
  <a href="ROADMAP.md">Roadmap and status</a> ·
  <a href="#where-it-comes-from">Where it comes from</a> ·
  <a href="#how-it-is-made">How it is made</a>
</p>

<p align="center">
  <img src="docs/images/localraster-demo.jpg" width="820" alt="Local Raster editing The Great Wave off Kanagawa with a Curves adjustment layer and the Layers panel open">
</p>

## What it does

- Layers, groups, masks, adjustment layers and layer styles, with the usual blend modes.
- Selection, painting, retouching, crop and transform tools, brushes, gradients and fills.
- Type layers and vector shapes and paths.
- Filters and adjustments (Curves, Levels, Hue/Saturation and many more).
- Opens and saves PSD and PSB, plus the common raster formats and camera raw files
  ([book/src/formats](book/src/formats/overview.md)).
- Runs the same commands from the command line, or lets an AI agent drive the open app over MCP
  ([book/src/automation](book/src/automation/mcp.md)).

The app is in **alpha**: the main workflows (retouch, composite, cut out, draw, paint, exchange PSD)
work end to end, and several are still shallow. What works, what is weak and what is planned is in
the [roadmap](ROADMAP.md).

### Keyboard only and screen readers

Controls announce a name and a role to screen readers through AccessKit (UI Automation on Windows, AT-SPI on
Linux), and a test checks that every control of each screen and dialog has a name and can take keyboard focus.
`Tab` works as in Photoshop, though: with nothing focused it hides the panels, and in a dialog it moves between
the text and number fields only, with `Enter` for OK and `Esc` for Cancel. The menu bar opens with `Alt` or `F10`.
The image is painted, so a screen reader does not read it, and painting, selecting and transforming need a
pointer. We have not yet run the app end to end with NVDA, Narrator or Orca: if something reads wrong or cannot
be reached, please open an issue.

<h4>🧰 68 tools</h4>
Move · Artboard · Rectangular Marquee · Elliptical Marquee · Single Row Marquee · Single Column Marquee · Brush · Pencil · Mixer Brush · Color Replacement · Eraser · Background Eraser · Magic Eraser · Eyedropper · Color Sampler · Ruler · Note · Count · Lasso · Polygonal Lasso · Magnetic Lasso · Magic Wand · Crop · Perspective Crop · Slice · Slice Select · Frame · Gradient · Paint Bucket · Horizontal Type · Vertical Type · Horizontal Type Mask · Vertical Type Mask · Hand · Rotate View · Zoom · Remove · Spot Healing Brush · Healing Brush · Patch · Content-Aware Move · Red Eye · Clone Stamp · Pattern Stamp · History Brush · Art History Brush · Blur · Sharpen · Smudge · Dodge · Burn · Sponge · Quick Selection · Object Selection · Pen · Freeform Pen · Curvature Pen · Add Anchor Point · Delete Anchor Point · Convert Point · Path Selection · Direct Selection · Rectangle · Ellipse · Triangle · Polygon · Line · Custom Shape

## Download

Windows 10 version 1709 or later, 64-bit: `.msi` installer or portable `.zip`. Without a graphics card
that DirectX 12 can use, Windows' own software renderer draws the window. If the graphics fail as the window opens,
the app starts itself again in CPU mode (`--safe-gpu` asks for it); if that start fails within 15 seconds, a
message says so. Linux (x86_64): `.AppImage`, `.deb`,
`.rpm`, Arch `.pkg.tar.zst` or `.tar.gz`, and the command-line tool on its own. All in
[Releases](https://github.com/Styx-Studios/Local-Raster/releases/latest). macOS and FreeBSD are not
published.

Each release has a `SHA256SUMS.txt` with the SHA-256 of every file. To check a download, compare
its hash with the file's line there (`sha256sum <file>` on Linux, `Get-FileHash <file>` in
PowerShell). The in-app updater makes the same check and refuses a file that doesn't match.

## Network and privacy

- Your images never leave the computer.
- On start, the app asks GitHub if a newer version exists. If you accept an update, it downloads it
  from this repository's releases. "Check for updates at startup" in Preferences turns the check
  off.
- No account, analytics or crash reporting.

## Where it comes from

Local Raster is a fork of [PhotoCraft](https://github.com/storytold/photocraft) by
[ArtCraft](https://getartcraft.com), licensed MIT or Apache-2.0. The image engine (documents,
layers, compositing, PSD, tools) is their work, and so is the decision to write it all in Rust.

**Why a fork.** We wanted a set of desktop apps that look and behave the same, update the same way,
and follow our own priorities: Windows and Linux first, files that stay local, and agents able to
drive every app. A fork lets us decide that without asking the upstream to change direction.

**What changed here:** name, icon and app identifiers (the app was called Local Paint before); the
shell shared by all Local apps; our own updater, which checks each download against its SHA-256, and
our own release pipeline; live automation through `craft-mcp`, shared by every Local app.

**What we still take from upstream:** bug fixes that matter to us (crashes, data loss, security,
file compatibility), reviewed one by one and adapted. Each sync is recorded in
[docs/UPSTREAM-SYNC.md](docs/UPSTREAM-SYNC.md).

## How the app is built

One Cargo workspace: library crates in layers, the desktop app `localraster`, and
`localraster-cli`. A crate may depend only on lower layers; `cargo xtask layers` enforces it.
Details: [docs/architecture.md](docs/architecture.md) and the [documentation book](book/src/SUMMARY.md).

## How it is made

Local Raster follows the same rules as every Local app: local files and no account, Rust only
(including the UI and the cryptography), one self-contained repository per app, forks with selective
sync, governed dependencies, releases built from a tag, and MCP so agents can use the app. Most of
the code is written by AI coding agents from written plans, reviewed by the maintainer and held to
the same checks and CI. The reasons for each decision:
[How we make the Local apps](https://github.com/Styx-Studios/.github/blob/main/profile/README.md#how-we-make-the-local-apps).

## Build from source

Rust 1.95 or newer.

```sh
git clone https://github.com/Styx-Studios/Local-Raster
cd Local-Raster
cargo run --release -p localraster     # the app
cargo xtask ci                         # all local checks
```

Japanese and other CJK fonts for the UI and the Type tool come from
[craft-fonts](https://github.com/storytold/craft-fonts), vendored under `assets/craft-fonts/`.
More in [docs/development.md](docs/development.md).

## The Local apps

[Local Writer](https://github.com/Styx-Studios/Local-Writer) ·
[Local Sheets](https://github.com/Styx-Studios/Local-Sheets) ·
[Local Slides](https://github.com/Styx-Studios/Local-Slides) ·
[Local PDF](https://github.com/Styx-Studios/Local-PDF) ·
[Local Keys](https://github.com/Styx-Studios/Local-Keys) ·
[Local Image](https://github.com/Styx-Studios/Local-Image) ·
[Local Photo](https://github.com/Styx-Studios/Local-Photo) ·
[Local Raster](https://github.com/Styx-Studios/Local-Raster) ·
[Local Vector](https://github.com/Styx-Studios/Local-Vector) ·
[Local Player](https://github.com/Styx-Studios/Local-Player) ·
[Local Sound](https://github.com/Styx-Studios/Local-Sound) ·
[Local Notebook](https://github.com/Styx-Studios/Local-Notebook) ·
[Local Mind](https://github.com/Styx-Studios/Local-Mindmap) ·
[Local Agenda](https://github.com/Styx-Studios/Local-Agenda) ·
[Local Utils](https://github.com/Styx-Studios/Local-Utils)

## License and credits

MIT or Apache-2.0, at your option ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE),
[NOTICE](NOTICE)). The original PhotoCraft authors' credits, and every bundled font, icon and image
with its license, are in [ATTRIBUTION.md](ATTRIBUTION.md); the screenshot artwork is public domain
([docs/images/SOURCES.md](docs/images/SOURCES.md)). Release builds embed the fonts of
[craft-fonts](https://github.com/storytold/craft-fonts/blob/main/ATTRIBUTION.md) (SIL Open Font
License 1.1).
