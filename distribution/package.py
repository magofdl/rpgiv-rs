"""Package native or cross builds. Always smoke-test native binaries."""
import json
import shutil
import platform
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import zipfile
from pathlib import Path

out = Path("target/dist")
out.mkdir(parents=True, exist_ok=True)
system = {"darwin": "macos", "win32": "windows", "linux": "linux"}[sys.platform]
arch = {"amd64": "x64", "x86_64": "x64", "arm64": "arm64", "aarch64": "arm64"}[
    platform.machine().lower()
]
name = f"{system}-{arch}"
cross_targets = {
    "macos-x64": "x86_64-apple-darwin",
    "linux-x64": "x86_64-unknown-linux-musl",
    "linux-arm64": "aarch64-unknown-linux-musl",
    "windows-x64": "x86_64-pc-windows-gnu",
}
release = Path("target/release")
cross = len(sys.argv) == 3 and sys.argv[1] == "--cross"
if cross:
    name = sys.argv[2]
    release = Path("target") / cross_targets[name] / "release"
elif sys.argv[1:] != [name]:
    raise SystemExit(f"Expected native package {name}")
windows = name == "windows-x64"
exe = "rpgiv.exe" if windows else "rpgiv"
files = {exe: release / exe, "README.md": Path("README.md")}
for demo in ["price.rpgle", "edit-panel.rpg3", "edit-panel.rpgle"]:
    files[f"examples/{demo}"] = Path("examples") / demo

with tempfile.TemporaryDirectory(prefix="rpgiv test ") as tmp:
    if windows:
        path = out / f"rpgiv-{name}.zip"
        with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
            for dest, src in files.items():
                z.write(src, dest)
        with zipfile.ZipFile(path) as z:
            z.extractall(tmp)
    else:
        with tarfile.open(out / f"rpgiv-{name}.tar.gz", "w:gz") as tar:
            for dest, src in files.items():
                tar.add(src, dest)
        with tarfile.open(tar.name) as archive:
            archive.extractall(tmp, filter="data")

    for dest, src in files.items():
        if (Path(tmp) / dest).read_bytes() != src.read_bytes():
            sys.exit(f"Archive mismatch for {dest}")
    if cross and name != "macos-x64":
        print(f"Checked archive contents only for {name}")
        sys.exit(0)

    def run(*args):
        return subprocess.check_output([str(Path(tmp) / exe), *args], cwd=tmp, text=True)

    version = tomllib.loads(Path("Cargo.toml").read_text())["package"]["version"]
    assert run("--version").strip() == f"rpgiv {version}"
    assert "update" in run("--help") and "verify" in run("--help")
    # Exercise replacement of a running executable on each native runner.
    backup = Path(tmp) / (exe + (".previous.exe" if windows else ".previous"))
    shutil.copy2(Path(tmp) / exe, backup)
    run("update", "--rollback")
    assert not backup.exists() and run("--version").strip() == f"rpgiv {version}"
    assert json.loads(run("run", "examples/price.rpgle"))["effects"] == [{"display": "0.3"}]
    src = "examples/edit-panel.rpg3"
    run("verify", "--generate", src, "test case")
    result = json.loads(run("verify", src, "examples/edit-panel.rpgle", "test case/plan.json", "--coverage"))
    assert result["passed"] and result["coverage"]["left"]["covered"] > 0

    if not windows:
        subprocess.run([sys.executable, "distribution/test_update.py", str(Path(tmp) / exe)], check=True)
