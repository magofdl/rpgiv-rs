## SQL diagnostics and catalog approval

- Distinguish SQL nulls, blanks and zero. Inspect SQLCODE, SQLSTATE, indicators and the ordered diagnostic trace after a recoverable error.
- Test cursor snapshots, selected exact decimal aggregates, date and time conversions, and nullable DDS input files.
- Check argument types, substring operands and message statements. Use [catalog approval](https://github.com/magofdl/rpgiv-rs/blob/v0.1.7/docs/catalog-approval.md) to verify source and copy hashes against independent evidence. The gate rejects embedded SQL and incomplete analysis.
- Review changes to public Rust enum variants and SQL targets. The [compatibility matrix](https://github.com/magofdl/rpgiv-rs/blob/v0.1.7/compatibility/README.md) tracks 653 entries with local examples. Validate critical behavior on IBM i.

## Upgrade

For a portable v0.1.6 installation run `rpgiv update`, then `rpgiv --version`. Use `rpgiv update --rollback` to restore the previous executable.

## Installation

Download the archive for your OS and CPU, check it against SHA256SUMS and extract it into a new directory. Run `./rpgiv --help` or `.\rpgiv.exe --help`. Each archive includes three synthetic examples. Rust and IBM i are not required.

The optional rpgiv.rb, rpgiv.json and magofdl.rpgiv.yaml files are local Homebrew, Scoop and WinGet manifests. See the README for installation instructions. Binaries are not signed with a publisher certificate or notarized. This experimental interpreter covers a subset of RPG. Confirm critical behavior on IBM i.

The release workflow runs the Rust tests and launches the extracted CLI on each target platform before publishing. Linux builds target Ubuntu 22.04 with glibc. Windows builds target x64 MSVC. The Windows ZIP check reads the completed archive before running the included examples.
