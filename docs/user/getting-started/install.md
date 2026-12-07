---
title: Install Local Raster
description: Download Local Raster for Windows 10 or 11 or for Linux from GitHub.
order: 10
verified: 0.8.2
---

Take a build from the [latest release](https://github.com/Styx-Studios/Local-Raster/releases/latest) on GitHub. In the file names below, `<version>` stands for the version number, for example `0.8.2`.

## Windows

Local Raster needs Windows 10 or later. On Windows 7 and 8 the installer stops with "Local Raster needs Windows 10 or later."

1. Open the [latest release](https://github.com/Styx-Studios/Local-Raster/releases/latest).
2. Download `localraster-<version>-windows-x64.msi`. It fits most PCs (64-bit Intel and AMD).
3. Run the file and follow the installer.

To run without installing, download `localraster-<version>-windows-x64-portable.zip` instead and unzip it.

The Windows builds are for 64-bit Intel and AMD PCs. The installer and the executables are not code-signed, so Windows SmartScreen may warn on first run; compare the file with `SHA256SUMS.txt` (see below) if you want to be sure.

## Linux

Pick one file from the release. The Linux builds are for 64-bit Intel and AMD (`x86_64`).

| Format              | File                                         | Notes                                                                              |
|---------------------|----------------------------------------------|------------------------------------------------------------------------------------|
| AppImage            | `localraster-<version>-linux-x86_64.AppImage` | Runs anywhere and needs no install.                                                |
| Debian and Ubuntu   | `localraster-<version>-linux-x86_64.deb`      |                                                                                    |
| Fedora and openSUSE | `localraster-<version>-linux-x86_64.rpm`      |                                                                                    |
| Arch Linux          | `*.pkg.tar.zst`                               | Install with `sudo pacman -U <file>`.                                              |
| Tarball             | `localraster-<version>-linux-x86_64.tar.gz`   | Unpack it anywhere.                                                                |

The first time you run the AppImage, it adds its icon and menu entry under `~/.local/share`. Set `LOCALRASTER_NO_DESKTOP_INTEGRATION=1` to skip that.

On a Wayland session, files dropped on the Local Raster window do not open yet. Use **File › Open…** instead, or copy the image in your file manager and paste it with Ctrl+V. To drag and drop, start Local Raster under XWayland with `WAYLAND_DISPLAY= localraster`. Local Raster shows the right command for your install in a notice until you dismiss it.

## Check your download

`SHA256SUMS.txt` on the release lists a checksum for every file.

## Next step

Open an image: [Open and save files](../guides/open-and-save-files.md).
