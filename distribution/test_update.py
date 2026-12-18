"""Exercise the embedded Unix updater offline against a fake release."""
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile

with tempfile.TemporaryDirectory(prefix="rpgiv upgrade ") as root:
    directory = Path(root)
    cli = directory / "rpgiv"
    shutil.copy2(sys.argv[1], cli)
    original = cli.read_bytes()
    curl = directory / "curl"
    curl.write_text("""#!/bin/sh
for url do :; done
case "$url" in
  */latest) echo '{"tag_name":"v99.0.0"}';;
  */SHA256SUMS) cat "$MOCK/sums";;
  *) cat "$MOCK/archive";;
esac
""")
    curl.chmod(0o755)
    env = dict(os.environ, MOCK=root, PATH=root + os.pathsep + os.environ["PATH"])

    def run(*args, success=True):
        result = subprocess.run([cli, "update", *args], env=env, capture_output=True)
        assert (result.returncode == 0) == success, result
        return result.stdout + result.stderr

    assert b"Latest 99.0.0" in run("--check")
    run("--unsupported", success=False)
    run("--rollback", success=False)
    assert cli.read_bytes() == original
    for version in ("98.0.0", "99.0.0"):
        new = directory / "new"
        new.write_text(f"#!/bin/sh\necho rpgiv {version}\n")
        with tarfile.open(directory / "archive", "w:gz") as tar:
            tar.add(new, "rpgiv")
        sums = directory / "sums"
        sums.write_text("invalid\n")
        assert b"checksum mismatch" in run(success=False)
        assert cli.read_bytes() == original
        sha = hashlib.sha256((directory / "archive").read_bytes()).hexdigest()
        sums.write_text("".join(f"{sha}  rpgiv-{osname}-{cpu}.tar.gz\n"
                                for osname in ["linux", "macos"] for cpu in ["x64", "arm64"]))
        run(success=version == "99.0.0")
        assert cli.read_bytes() == (new.read_bytes() if version == "99.0.0" else original)
    subprocess.run(["sh", "distribution/update.sh", "--rollback", cli], check=True)
    assert cli.read_bytes() == original
