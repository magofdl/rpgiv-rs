## Check RPG sources before compiling on IBM i

Run `rpgiv check sources --json --rpgppopt lvl2` to scan a directory of RPG units and their copies without executing them. See the [checker guide](https://github.com/magofdl/rpgiv-rs/blob/v0.1.5/docs/compile-checks.md) for catalog inputs, diagnostics and exit codes.

- Multi-row FETCH recognizes literal counts, host variables and qualified counts. SQL5011 reason 21 flags a missing destination array. DIM(%ELEM(...)) receives a conditional warning for reason 22. Check the target precompiler and the allocated capacity.
- The scanner handles nested and labeled SQL blocks and distinguishes labels from host variables.
- Two ordinary RPG statements on a line can trigger RNF5508. After an SQL terminator the checker instead reports `sql-trailing-code` under `incomplete`. The precompiler may omit the following assignment even when compilation succeeds. Put it on its own line.

These are static checks. Confirm compilation, binding and runtime behavior on IBM i.

## Upgrade

For a portable v0.1.4 installation run `rpgiv update`, then `rpgiv --version`. Use `rpgiv update --rollback` to restore the previous executable.

## Installation

Download the archive for your OS and CPU, check it against SHA256SUMS and extract it into a new directory. Run `./rpgiv --help` or `.\rpgiv.exe --help`. Each archive includes three synthetic examples. Rust and IBM i are not required.

The optional rpgiv.rb, rpgiv.json and magofdl.rpgiv.yaml files are local Homebrew, Scoop and WinGet manifests. See the README for installation instructions. Binaries are not signed with a publisher certificate or notarized. This experimental interpreter covers a subset of RPG. Confirm critical behavior on IBM i.

The release workflow runs the Rust tests and launches the extracted CLI on each target platform before publishing. Linux builds target Ubuntu 22.04 with glibc. Windows builds target x64 MSVC. The Windows ZIP check reads the completed archive before running the included examples.
