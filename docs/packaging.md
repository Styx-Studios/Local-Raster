# Packaging Local Raster

What the packaging scripts in `packaging/` build and why. The release itself (merge, version bump, tag) is
done by the suite's `release.sh`; see `docs/git-protocol.md` in the maintainer's `dev-notes` repository.
Every tag `vX.Y.Z` runs `.github/workflows/release.yml`, which builds the Windows installers, the Linux
packages and the Arch package and publishes them, with `SHA256SUMS.txt`, in the GitHub Release of that tag.
It calls no shared workflow of another organisation and needs no secret to run.

User-facing names say **Local Raster**. Files, binaries and ids stay lowercase
(`localraster-<version>-<platform>-<arch>.<ext>`, `com.localraster.app`).

## What gets built

| Platform | Artifacts | Built on |
|---|---|---|
| Windows 10+ x64 | `localraster-<v>-windows-x64.msi`, `localraster-<v>-windows-x64-portable.zip`, `localraster-<v>-windows-x64-symbols.zip` | `windows-latest` |
| Linux x86_64 | `localraster-<v>-linux-x86_64.{AppImage,AppImage.zsync,deb,rpm,tar.gz}`, `localraster-cli-<v>-linux-x86_64.tar.gz` | `ubuntu-22.04` |
| Arch Linux | `*.pkg.tar.zst`, made by `makepkg` from the release tarball (`packaging/arch/PKGBUILD`) | `ubuntu-latest` |

The Windows job runs `packaging/windows/package.ps1` and the Linux job
`packaging/linux/package.sh --formats "appimage deb rpm tar cli"`. The macOS, FreeBSD and Flatpak
packagers in `packaging/` come from the upstream; we do not publish them and no tag runs them.

Every binary reports its version, the commit and the build date: `localraster --version`,
`localraster-cli --version`, and *Help › About Local Raster*. The packaging scripts fill
`LOCALRASTER_BUILD_SHA` and `LOCALRASTER_BUILD_DATE` when the CI or the caller leaves them empty
(`packaging/env.sh` for local builds), and `crates/engine/src/build_info.rs` reads them at compile
time. A plain `cargo build` doesn't set them and reports the workspace version as a dev build.

Both jobs build with the fonts vendored in this repository: the workflow sets
`CRAFT_FONTS_DIR=$GITHUB_WORKSPACE/assets/craft-fonts`, and the packaging scripts carry each font's
licence as `OFL-<family>.txt` (`copy_font_licences` in `packaging/env.sh`; the portable zip on
Windows). A build without `CRAFT_FONTS_DIR` still
compiles and falls back to the system's fonts. Build option: `docs/development.md` › Fonts.

### Windows

`packaging/windows/package.ps1 -Arch x64|x86` builds with `-C target-feature=+crt-static`.
The static C runtime means neither the MSI nor the portable zip needs the Visual C++
redistributable, which matters for a standalone installer and costs only about 100 KB. The flag
goes in `CARGO_TARGET_<TRIPLE>_RUSTFLAGS`, so host build scripts aren't affected.

- `apps/localraster/build.rs` and `apps/localraster-cli/build.rs` embed the icon
  (`assets/app-icon/localraster.ico`) and VERSIONINFO with the `winresource` crate
  (build dependency `0.1`). They only do this when targeting Windows. Elsewhere each
  script is a no-op, even if `LOCALRASTER_REQUIRE_WINRES` is set. Both set ProductName to Local Raster, CompanyName to
  Learning Machines LLC and the same copyright line. The GUI description is
  "Local Raster image editor" (`localraster.exe`). The CLI description is
  "Local Raster command-line interface", with OriginalFilename `localraster-cli.exe`
  and InternalName `localraster-cli`. Version strings are the Cargo package version,
  so a pre-release tag is kept; the numeric file and product versions are
  winresource's `major.minor.patch.0`. A missing resource compiler warns, so an
  optional cross-compile still links. `package.ps1` sets `LOCALRASTER_REQUIRE_WINRES=1`.
  The CLI build script then returns an error naming `rc.exe` or `windres` and does
  not panic.
- Release builds use the GUI subsystem, so Start Menu launches don't open a console window.
  The CLI stays console subsystem 3 so its output reaches the terminal.
- `localraster.wxs` (WiX v5) is a **per-machine** package (`Scope="perMachine"`): it installs into
  `Program Files\Local Raster` (`Program Files (x86)\Local Raster` for the 32-bit build), needs an
  elevated setup, and refuses a per-user install (`<Launch Condition="ALLUSERS = 1 OR (Installed
  AND REMOVE = "ALL")">`, so an older per-user copy can still be uninstalled). It creates a plain
  Start Menu shortcut and a desktop shortcut — not advertised MSI shortcuts, whose descriptor
  Windows can't use as a file handler — each in its own component with an HKLM key path, so
  Windows Installer removes them on uninstall. Local Raster becomes the default app for `.pcraft` and
  is listed under "Open with" for PSD/PSB and image files, it registers App Paths (Win+R
  `localraster`), and it writes `HKLM\Software\Anon5T4R\LocalRaster\InstallDir` so the updater knows
  this is an MSI install and updates with the next MSI rather than the portable zip. The MSI
  version is the numeric `X.Y.Z`, because MSI has no pre-release field. Same-version upgrades are
  allowed so that release candidates replace each other; a downgrade is refused.
- Double-clicking the MSI opens the `WixUI_Minimal` wizard: welcome with the licence (the project's
  `LICENSE-MIT`/`LICENSE-APACHE` text), a progress page, and a Finish page that says where to find
  the app, with a ticked "Launch Local Raster" box. The pages name the full version
  (`localraster.en-us.wxl`). `package.ps1` draws the wizard's banner and side bitmaps from the app
  icon, so no WiX stock art ships. `msiexec /qn` installs silently per-machine, as the launch
  condition requires. Building needs the WiX UI
  and Util extensions: `wix extension add -g WixToolset.UI.wixext/5.0.2 WixToolset.Util.wixext/5.0.2`.
- Shortcut icon identifiers keep the executable's `.exe` extension: MSI uses the identifier
  as the cached icon filename, and an extensionless filename can render as a blank document
  icon. `packaging/windows/check-icons.ps1` checks the references and extensions; run it on a
  packaging change. `package.ps1` also validates the built MSI with ICE50 before signing it.
- **Portable zip:** it ships `packaging/windows/portable.txt` beside `localraster.exe`. That
  marker (or a `LocalRaster.portable` file) switches on portable mode: preferences, presets,
  recovery autosaves and the GPU startup marker go to `LocalRasterData\` next to the exe instead
  of `%APPDATA%\LocalRaster`. If that folder isn't writable the app warns and uses `%APPDATA%`.
  The MSI has no marker. The logic is in `apps/localraster/src/app_dirs.rs` and works the same
  on macOS and Linux.
- **Symbols zip:** `localraster.pdb` and `localraster_cli.pdb` from the same release build, plus
  `packaging/windows/symbols.txt` (how to load them in a profiler). An optional download, so the
  MSI and portable zip stay their size; it lets anyone profile the released exes with function
  names (#688). Only that build's PDBs match its exes, so they can't be rebuilt later; the
  release profile has no line tables, so they carry function names, not source lines.
- **Signing:** the release workflow signs nothing and holds no signing secrets, so the MSI and the executables are unsigned.
  `packaging/windows/sign.ps1` can sign with `signtool` when certificate material is in the environment; that is a local run, not a CI feature.

Locally on Windows: `dotnet tool install -g wix --version 5.0.2`,
`wix extension add -g WixToolset.UI.wixext/5.0.2 WixToolset.Util.wixext/5.0.2`, then
`pwsh packaging/windows/package.ps1 -Arch x64`.

### Linux

`packaging/linux/package.sh` stages one FHS tree and makes every format from it. The tree
holds both binaries, `com.localraster.app.desktop`, hicolor icons from 16 px to 512 px
plus a scalable SVG, AppStream metainfo, a shared-mime-info file for `.pcraft`, `.psb` and
`.qoi`, and `localraster-cli`'s man pages and bash, zsh and fish completions. The
`man-and-completions` example, built with the binaries, writes those; a cross build runs it
through `EMULATOR` and leaves them out without one. The zsh completion is in
`/usr/share/zsh/site-functions`, which Fedora's and openSUSE's zsh read; the `.deb` also links it
from `/usr/share/zsh/vendor-completions`, which Debian's zsh reads instead.

Why these formats:

- **AppImage** runs on any distribution without installing anything. The
  download-and-go option and the fallback for distros the packages don't cover. It's built
  with the maintained `AppImage/appimagetool`, whose static runtime doesn't need libfuse2.
  The packaging script verifies pinned AppImageTool 1.9.1 and type2 runtime 20251108 binaries.
  For an offline build, pre-seed `$CARGO_TARGET_DIR/appimagetool-1.9.1-$ARCH.AppImage` and
  `$CARGO_TARGET_DIR/type2-runtime-20251108-$ARCH` with the matching official release assets;
  the script checks both SHA-256 digests and makes the cached AppImageTool executable after verification;
  the runtime is only read as data.
  An `APPIMAGETOOL` override must point to that same verified AppImageTool binary and already be
  executable (`chmod +x` it before packaging).
  Each AppImage embeds update information (`gh-releases-zsync|…|latest|…`, #349) and ships
  with a `.zsync` beside it, so AppImageUpdate, AppImageLauncher and similar tools can find
  the next release and download only the blocks that changed.
  Its `AppRun` (`packaging/linux/AppRun`) also integrates with the desktop on launch: on
  Wayland the dock icon comes from the compositor resolving the window's app_id against an
  *installed* `.desktop` file, which an AppImage alone never provides — without this every
  AppImage run shows the generic Wayland logo (#593). Best effort: it installs
  `~/.local/share/applications/com.localraster.app.desktop` with `Exec` rewritten to
  the AppImage's path (`TryExec` dropped, the binary isn't on the host PATH) and the
  hicolor icons beside it, rewriting only when the content changed, and any failure leaves
  the launch untouched. `LOCALRASTER_NO_DESKTOP_INTEGRATION=1` opts out; to uninstall, `rm
  ~/.local/share/applications/com.localraster.app.desktop` and `find
  ~/.local/share/icons/hicolor -name 'com.localraster.app*' -delete`. The script is
  covered by `packaging/linux/apprun-test.sh`.
  A leading `--cli` launches the bundled `usr/bin/localraster-cli`, without desktop
  integration: `./localraster-<version>-linux-x86_64.AppImage --cli mcp` serves MCP on
  stdio. A symlink named `localraster-cli` also selects that binary via the runtime's
  `ARGV0`. Arguments and process streams pass through unchanged; the entry point
  uses `exec` so signals and exit status reach the caller directly. CLI routing is
  covered by `packaging/linux/apprun-cli-test.sh`.
- **.deb** covers Debian, Ubuntu, Mint, Pop!_OS and elementary. **.rpm** covers Fedora, RHEL
  and its clones, and openSUSE. Both integrate with the menu, MIME and icon caches (the
  `postinst.sh` hook) and uninstall cleanly. Both are built by
  [nfpm](https://nfpm.goreleaser.com/): one maintained, dependency-free tool and one config
  (`nfpm.yaml`). It doesn't need cargo-deb and cargo-generate-rpm metadata in our crates, and
  it can build both formats on Ubuntu.
- **.tar.gz** is for people who manage their own `/opt` or `~/.local`.
All Linux binaries are built on Ubuntu 22.04 and need **glibc ≥ 2.35**: Ubuntu 22.04+,
Debian 12+, Fedora 36+, RHEL 10, openSUSE Tumbleweed. They link only glibc and libgcc_s. X11,
Wayland, xkbcommon, Vulkan and EGL are loaded at runtime from the system, which is also where
the GPU driver has to come from. That's why the .deb and .rpm declare them as dependencies
(the full list, and why each is there, is in `packaging/linux/nfpm.yaml`) and the AppImage
doesn't bundle them. Because the AppImage
and the tarball can't declare dependencies, `localraster` checks for the libraries its session
(X11 or Wayland) needs before it opens a window (`apps/localraster/src/linux_libs.rs`) and, if
one is missing, prints the package to install and exits with status 1 instead of crashing.
`LOCALRASTER_SKIP_LIB_CHECK=1` skips the check.

Locally (on Linux): install [nfpm](https://nfpm.goreleaser.com/install/), then
`packaging/linux/package.sh` (or `--formats "deb tar"`).

## Icons

`assets/app-icon/localraster.svg` is the canonical icon: the suite owner's drawing of a painter's
palette crossed by a brush, on an amber gradient tile, vectorised (MIT OR Apache-2.0, see
`LICENSE.txt` there; palette and geometry in `README.md`). `packaging/icons.sh` regenerates the
1024 px PNG, the `.icns`, the `.ico` (packed by
`cargo xtask ico`) and the hicolor PNGs from it. It needs `resvg`.
The outputs are committed, so packaging never needs those tools.

## Checks

`.github/workflows/ci.yml` runs fmt, clippy, build and test on Ubuntu and Windows, a `makepkg
--printsrcinfo` parse of the Arch `PKGBUILD`, and the git-sources gate. The packaging scripts also
carry their own checks, which you run by hand on a change to `packaging/`: `packaging/windows/check-icons.ps1`,
`packaging/linux/apprun-test.sh` and `packaging/linux/apprun-cli-test.sh`.
