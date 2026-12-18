## Shared external fields in RPG III

Compatible unqualified fields now share values across logical files and external structures. Each file retains its own cursor and updates. Incompatible DDS definitions still fail. The interpreter also recognizes matching RPG III result fields and display fields in external status structures.

The converter emits the interpreter extension `r3 result` for calculation result definitions. Rust clients that match every `Op` variant should handle `Op::ResultField`. Shared fields do not simulate multiple access paths over a single physical table.

## Installation

Download the archive for your OS and CPU, check it against SHA256SUMS and extract it into a new directory. Run `./rpgiv --help` or `.\rpgiv.exe --help`. Each archive includes three synthetic examples. Rust and IBM i are not required.

The optional rpgiv.rb, rpgiv.json and magofdl.rpgiv.yaml files are local Homebrew, Scoop and WinGet manifests. See the README for installation instructions. Binaries are not signed with a publisher certificate or notarized. This experimental interpreter covers a subset of RPG. Confirm critical behavior on IBM i.

The release workflow runs the Rust tests and launches the extracted CLI on each target platform before publishing. Linux builds target Ubuntu 22.04 with glibc. Windows builds target x64 MSVC. The Windows ZIP check reads the completed archive before running the included examples.
