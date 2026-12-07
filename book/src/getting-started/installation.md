# Installation

Local Raster is currently an early-alpha project. Release artifacts, when available, are published through the repository's GitHub Releases page. Verify the release notes and checksums before running downloaded artifacts.

For source builds, continue to [Building](building.md). The desktop application and the headless CLI are separate workspace applications:

- `apps/localraster`: native desktop application
- `apps/localraster-cli`: headless CLI, JSON-lines server, and MCP server

Platform packaging details are in the [packaging notes](https://github.com/Styx-Studios/Local-Raster/blob/main/docs/packaging.md). Release artifacts are not code-signed; check them against `SHA256SUMS.txt` on the release page.

## Trusting input files

Treat PSD, PSB, `.pcraft`, raster images, profiles, LUTs, patterns, and embedded document content as potentially malicious. Review [Secure file handling](../security/secure-file-handling.md) before using unknown files in privileged or sensitive environments.
