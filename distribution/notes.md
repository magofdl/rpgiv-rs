## Windows updater compatibility

SHA-256 verification now uses .NET directly, including when Windows PowerShell cannot load Get-FileHash. If an older Windows updater fails, run this release’s standalone update.ps1 on your portable installation.

## Free-form identifiers

Use Ñ, ñ, #, @ and $ directly in free-form RPG names. Existing ASCII literal and fixed-column restrictions still apply.

## Portable updates and record images

From v0.1.2 or earlier, verify the standalone updater against SHA256SUMS and run `sh update.sh` on Linux or macOS or `.\update.ps1` in Windows PowerShell with the portable executable on PATH. Future upgrades use `rpgiv update`. Check availability with `rpgiv update --check` or restore the last backup with `rpgiv update --rollback`.

Packed fields use signed BCD storage. Review saved image expectations and binary report values before migration. Script a competing change during EXFMT and link compatible keyed read views to test confirmation and rejection paths.

## Installation

Download the archive for your OS and CPU, check it against SHA256SUMS and extract it into a new directory. Run `./rpgiv --help` or `.\rpgiv.exe --help`. Each archive includes three synthetic examples. Rust and IBM i are not required.

The optional rpgiv.rb, rpgiv.json and magofdl.rpgiv.yaml files are local Homebrew, Scoop and WinGet manifests. See the README for installation instructions. Binaries are not signed with a publisher certificate or notarized. This experimental interpreter covers a subset of RPG. Confirm critical behavior on IBM i.

The release workflow runs the Rust tests and launches the extracted CLI on each target platform before publishing. Linux builds target Ubuntu 22.04 with glibc. Windows builds target x64 MSVC. The Windows ZIP check reads the completed archive before running the included examples.
