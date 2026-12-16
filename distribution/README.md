# Building releases

The portable workflow is provided as [distribution.yml](distribution.yml). To activate it, move it to `.github/workflows/distribution.yml` and push with a GitHub identity allowed to edit workflows. The workflow uses the [GitHub-hosted runner matrix](https://docs.github.com/en/actions/reference/runners/github-hosted-runners) for public repositories.

On main and pull requests each machine runs formatting, lint, tests, a locked release build and a smoke test from the extracted archive. Download CI artifacts for review. For a new release, update the Cargo package version and lockfile, wait for all five jobs to pass, then push the matching version tag (for example `v0.2.0`). Only tag pushes publish. Check the draft if publication fails. Never replace a public version with different bytes.

## Manual release

1. On each native host run `cargo build --release --locked` and `python3 distribution/package.py PLATFORM` with Python 3.12 or newer. Choose `windows-x64`, `linux-x64`, `linux-arm64`, `macos-arm64` or `macos-x64`. Use `python` on Windows. Use a clean build environment and remap private source paths before distributing binaries.
2. Collect exactly those five archives in a clean `target/dist`. For cross builds, `--cross PLATFORM` reads the Rust target directory specified in the script. It checks extracted bytes and runs Intel Mac binaries under Rosetta on Apple Silicon. Validate Linux and Windows executables separately on compatible machines. Explicitly identify untested platforms in the release notes.
3. Run `python3 distribution/manifests.py vX.Y.Z` with the exact package version and `(cd target/dist && shasum -a 256 -c SHA256SUMS)`. Review the generated manifests and archives. Publish only the nine files in that directory against the matching commit. Download them again and verify the hashes.
