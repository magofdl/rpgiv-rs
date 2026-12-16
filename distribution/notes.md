Download the archive for your OS and CPU, check it against SHA256SUMS and extract it into a new directory. Run `./rpgiv --help` or `.\rpgiv.exe --help`. Each archive includes three synthetic examples. Rust and IBM i are not required.

The optional rpgiv.rb, rpgiv.json and magofdl.rpgiv.yaml files are local Homebrew, Scoop and WinGet manifests. See the README for installation instructions. Binaries are not signed with a publisher certificate or notarized. This experimental interpreter covers a subset of RPG. Confirm critical behavior on IBM i.

The release workflow runs the Rust tests and launches the extracted CLI on each target platform before publishing. Linux builds target Ubuntu 22.04 with glibc. Windows builds target x64 MSVC. The Windows ZIP check reads the completed archive before running the included examples.
