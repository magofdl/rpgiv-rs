#!/bin/sh
# Portable installations only. Also embedded in the CLI.
set -eu
die() { echo "rpgiv update: $*" >&2; exit 1; }
mode=${1:-update}
case "$mode" in update|--check|--rollback) ;; *) die 'expected --check or --rollback';; esac
target=${2:-$(command -v rpgiv || true)}
case "$target" in /*) ;; '') die 'rpgiv not on PATH';; *) target=$PWD/$target;; esac
[ -f "$target" ] && [ -x "$target" ] && [ ! -L "$target" ] || die 'expected a regular portable executable'
case "$target" in */Cellar/*|*/.cargo/bin/*|*/.rustup/*) die 'use your package manager';; esac
version() {
    line=$("$1" --version) || die 'cannot run executable'
    printf '%s\n' "$line" | grep -Eq '^rpgiv [0-9]+\.[0-9]+\.[0-9]+(-rc\.[0-9]+)?$' || die 'unexpected version'
    printf '%s\n' "${line#rpgiv }"
}
current=$(version "$target")
echo "Installed $current ($target)"
backup=$target.previous
if [ "$mode" = --rollback ]; then
    [ -f "$backup" ] && [ ! -L "$backup" ] || die 'no backup'
    old=$(version "$backup")
    mv -f "$backup" "$target"
    echo "Restored $old"
    exit
fi
fetch() {
    curl -q -fsSL --proto '=https' --max-time 120 --retry 2 "$1"
}
repo=magofdl/rpgiv-rs
latest=$(fetch "https://api.github.com/repos/$repo/releases/latest" | sed -nE 's/^.*"tag_name":[[:space:]]*"v([0-9]+\.[0-9]+\.[0-9]+)",?.*/\1/p')
[ "$(printf '%s\n' "$latest" | grep -Ec '^[0-9]+\.[0-9]+\.[0-9]+$')" = 1 ] || die 'cannot resolve latest stable release'
echo "Latest $latest"
if ! awk -v a="$current" -v b="$latest" 'BEGIN{split(a,x,"[.]");split(b,y,"[.]");for(i=1;i<=3;i++)if(x[i]+0!=y[i]+0)exit !(x[i]+0<y[i]+0);exit !(a ~ /-rc[.]/)}'; then
    echo "No upgrade needed"
    exit
fi
[ "$mode" != --check ] || exit 0
case $(uname -s) in Darwin) os=macos;; Linux) os=linux;; *) die 'unsupported OS';; esac
case $(uname -m) in arm64|aarch64) cpu=arm64;; x86_64) cpu=x64;; *) die 'unsupported CPU';; esac
name=rpgiv-$os-$cpu.tar.gz
url=https://github.com/$repo/releases/download/v$latest
dir=$(mktemp -d "$(dirname "$target")/.rpgiv.XXXXXXXX")
trap 'rm -rf "$dir"' EXIT
fetch "$url/SHA256SUMS" > "$dir/sums"
fetch "$url/$name" > "$dir/archive"
if command -v sha256sum >/dev/null; then hash=$(sha256sum < "$dir/archive")
else hash=$(shasum -a 256 < "$dir/archive"); fi
grep -Fxq "${hash%% *}  $name" "$dir/sums" || die 'checksum mismatch'
tar -xOzf "$dir/archive" rpgiv > "$dir/rpgiv"
chmod 755 "$dir/rpgiv"
[ "$(version "$dir/rpgiv")" = "$latest" ] || die 'version mismatch'
[ "$(version "$target")" = "$current" ] || die 'installation changed'
[ ! -L "$backup" ] && [ ! -d "$backup" ] || die 'invalid backup path'
cp -p "$target" "$dir/old"
mv -f "$dir/old" "$backup"
mv -f "$dir/rpgiv" "$target"
echo "Updated to $latest"
