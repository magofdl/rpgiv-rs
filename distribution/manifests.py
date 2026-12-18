"""Generate install metadata from exactly five built artifacts."""
import hashlib
import json
from pathlib import Path
import sys
import tomllib

version = tomllib.loads(Path("Cargo.toml").read_text())["package"]["version"]
if sys.argv[1:] != [f"v{version}"]:
    sys.exit(f"Expected tag v{version}")
home = "https://github.com/magofdl/rpgiv-rs"
base = f"{home}/releases/download/v{version}"
out = Path("target/dist")
win = "rpgiv-windows-x64.zip"
unix = [f"rpgiv-{os}-{arch}.tar.gz" for os in ("linux", "macos") for arch in ("arm64", "x64")]
if {p.name for p in out.iterdir()} != {win, *unix}:
    sys.exit("Expected only the five native archives in target/dist")


def checksum(name):
    return hashlib.sha256((out / name).read_bytes()).hexdigest()


description = "Local RPG III and RPG IV interpreter and test runner"
(out / "rpgiv.json").write_text(json.dumps({
    "version": version, "description": description, "homepage": home,
    "architecture": {"64bit": {"url": f"{base}/{win}", "hash": checksum(win)}},
    "bin": "rpgiv.exe"
}, indent=2) + "\n")
(out / "magofdl.rpgiv.yaml").write_text(f"""PackageIdentifier: magofdl.rpgiv
PackageVersion: {version}
PackageLocale: en-US
Publisher: magofdl
PackageName: rpgiv
License: No license specified
ShortDescription: {description}
Installers:
  - Architecture: x64
    InstallerType: zip
    NestedInstallerType: portable
    NestedInstallerFiles:
      - RelativeFilePath: rpgiv.exe
        PortableCommandAlias: rpgiv
    InstallerUrl: {base}/{win}
    InstallerSha256: {checksum(win).upper()}
ManifestType: singleton
ManifestVersion: 1.6.0
""")
formula = f"""class Rpgiv < Formula
  desc "{description}"
  homepage "{home}"
  version "{version}"

"""
for os in ("macos", "linux"):
    formula += f"  on_{os} do\n"
    for arch, cpu in [("arm64", "arm"), ("x64", "intel")]:
        name = f"rpgiv-{os}-{arch}.tar.gz"
        formula += f'''    on_{cpu} do
      url "{base}/{name}"
      sha256 "{checksum(name)}"
    end
'''
    formula += "  end\n\n"
(out / "rpgiv.rb").write_text(formula + '''  def install
    bin.install "rpgiv"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/rpgiv --version")
  end
end
''')
for script in ["update.ps1", "update.sh"]:
    (out / script).write_bytes((Path("distribution") / script).read_bytes())
sums = "".join(f"{checksum(p.name)}  {p.name}\n" for p in sorted(out.iterdir()))
(out / "SHA256SUMS").write_text(sums)
