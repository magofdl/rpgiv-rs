## RPG IV and RPG/400 execution and diagnostics

- Exercise file templates, shared cursors, external field names, array I/O, printer output, procedure calls and local transactions with synthetic fixtures.
- Check source units, binding and runtime dependencies before compiling on IBM i.
- Reproduce the [compatibility matrix](https://github.com/magofdl/rpgiv-rs/blob/v0.1.6/compatibility/README.md) with `python3 compatibility/report.py`. All 653 inventory entries have a passing local example. This count does not measure all variants, branch coverage or native equivalence.

External devices and Java callbacks use local simulations. Validate critical behavior on the target IBM i system. Rust consumers should review changes to public enums and file specifications before upgrading.

## Upgrade

For a portable v0.1.5 installation run `rpgiv update`, then `rpgiv --version`. Use `rpgiv update --rollback` to restore the previous executable.

## Installation

Download the archive for your OS and CPU, check it against SHA256SUMS and extract it into a new directory. Run `./rpgiv --help` or `.\rpgiv.exe --help`. Each archive includes three synthetic examples. Rust and IBM i are not required.

The optional rpgiv.rb, rpgiv.json and magofdl.rpgiv.yaml files are local Homebrew, Scoop and WinGet manifests. See the README for installation instructions. Binaries are not signed with a publisher certificate or notarized. This experimental interpreter covers a subset of RPG. Confirm critical behavior on IBM i.

The release workflow runs the Rust tests and launches the extracted CLI on each target platform before publishing. Linux builds target Ubuntu 22.04 with glibc. Windows builds target x64 MSVC. The Windows ZIP check reads the completed archive before running the included examples.
