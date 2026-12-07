# Release security

Pushing a `vX.Y.Z` tag runs `.github/workflows/release.yml`, which builds the Windows, Linux and Arch packages and publishes them in the GitHub Release of that tag. What each package contains is in [`docs/packaging.md`](https://github.com/Styx-Studios/Local-Raster/blob/main/docs/packaging.md).

## Implemented workflow elements

- the workflow needs no secrets; only the final `publish` job receives `contents: write`, and the build jobs run read-only;
- the release includes `SHA256SUMS.txt` with a checksum for every artifact;
- publishing is idempotent: a re-run of the same tag uploads the files again instead of failing.

The artifacts are **not code-signed**: the repository holds no signing material. Consumers should verify the checksums rather than assume a signature.

## Future hardening

- generate a machine-readable SBOM for each release;
- publish provenance/attestations tied to the source commit and workflow;
- sign the Windows installer and executables;
- review action pinning and release-tool provenance.

Building and publishing are separate states. A successful build must not be reported as a published release.
