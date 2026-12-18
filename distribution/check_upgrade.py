"""Replay a portable upgrade from a published pre-updater CLI on this host."""
import hashlib
import platform
from pathlib import Path
import json
import os
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import zipfile

version = tomllib.loads(Path("Cargo.toml").read_text())["package"]["version"]
osname = {"darwin": "macos", "linux": "linux", "win32": "windows"}[sys.platform]
cpu = {"x86_64": "x64", "amd64": "x64", "arm64": "arm64", "aarch64": "arm64"}[
    platform.machine().lower()
]
windows = osname == "windows"
archive = f"rpgiv-{osname}-{cpu}" + (".zip" if windows else ".tar.gz")
exe = "rpgiv.exe" if windows else "rpgiv"
script = "update.ps1" if windows else "update.sh"


def download(tag, name):
    base = f"https://github.com/magofdl/rpgiv-rs/releases/download/v{tag}/"
    def fetch(asset):
        return subprocess.check_output(["curl.exe" if windows else "curl", "-qfsSL",
                                        "--retry", "3", "--max-time", "120", base + asset])
    data = fetch(name)
    assert f"{hashlib.sha256(data).hexdigest()}  {name}" in fetch("SHA256SUMS").decode().splitlines()
    Path(name).write_bytes(data)


with tempfile.TemporaryDirectory(prefix="upgrade test ") as tmp:
    os.chdir(tmp)
    target = Path.cwd() / exe
    download("0.1.2", archive)
    if windows:
        with zipfile.ZipFile(archive) as z:
            z.extract(exe)
    else:
        with tarfile.open(archive) as t:
            t.extract(exe, filter="data")
    old = target.read_bytes()
    def run(*args):
        return subprocess.check_output([str(target), *args], text=True).strip()
    assert run("--version") == "rpgiv 0.1.2"
    download(version, script)
    command = (["powershell.exe", "-NoProfile", "-File", script, "-Target", str(target)]
               if windows else ["sh", script, "update", str(target)])
    subprocess.run(command, check=True)
    assert run("--version") == f"rpgiv {version}"
    source = Path("demo.rpgle")
    source.write_text("**free\ndcl-s #año int(10) inz(7); dcl-s @$x int(10); @$x=#AÑO+1; dsply @$x;", encoding="utf8")
    assert json.loads(run("run", str(source)))["effects"] == [{"display": "8"}]
    new = target.read_bytes()
    print(run("update", "--check"))
    print(run("update"))
    assert target.read_bytes() == new
    print(run("update", "--rollback"))
    assert target.read_bytes() == old and run("--version") == "rpgiv 0.1.2"
    print(f"Verified {osname}-{cpu} 0.1.2 -> {version} -> 0.1.2")
    os.chdir(Path(tmp).parent)
