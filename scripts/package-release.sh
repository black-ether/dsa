#!/usr/bin/env bash
# Build a plan §8 release asset from a built binary.
# Usage: scripts/package-release.sh TARGET_TRIPLE [BINARY]
# Version defaults to Cargo.toml's version; set DSA_VERSION to override.
set -euo pipefail

here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo=$(cd -- "$here/.." && pwd)
target=${1-}
if [[ -z $target ]]; then
    printf 'usage: scripts/package-release.sh TARGET_TRIPLE [BINARY]\n' >&2
    exit 2
fi
version=${DSA_VERSION:-}
if [[ -z $version ]]; then
    version=$(sed -n 's/^version[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "$repo/Cargo.toml" | head -1)
fi
if [[ -z $version ]]; then
    printf 'package-release.sh: cannot determine version\n' >&2
    exit 1
fi
if [[ -n ${2-} ]]; then
    binary=$2
else
    case $target in
        *windows*) binary=$repo/target/release/dsa.exe ;;
        *) binary=$repo/target/release/dsa ;;
    esac
fi
if [[ ! -f $binary ]]; then
    printf 'package-release.sh: binary not found: %s\n' "$binary" >&2
    exit 1
fi
dist=${DIST_DIR:-$repo/dist}
mkdir -p "$dist"
staging=$(mktemp -d)
trap 'rm -rf -- "$staging"' EXIT
if [[ $target == *windows* ]]; then
    bin_name=dsa.exe
    archive=$dist/dsa-$version-$target.zip
else
    bin_name=dsa
    archive=$dist/dsa-$version-$target.tar.gz
fi
cp -- "$binary" "$staging/$bin_name"
chmod 755 "$staging/$bin_name"
cp -- "$repo/wrappers/dsa.bash" "$staging/dsa.bash"
cp -- "$repo/wrappers/dsa.ps1" "$staging/dsa.ps1"
cp -- "$repo/README.md" "$staging/README.md"
cp -- "$repo/LICENSE" "$staging/LICENSE"
rm -f -- "$archive"
if [[ $target == *windows* ]]; then
    if command -v zip >/dev/null 2>&1; then
        (cd "$staging" && zip -qr "$archive" dsa.exe dsa.bash dsa.ps1 README.md LICENSE)
    elif command -v pwsh >/dev/null 2>&1; then
        # Git Bash paths (/d/a/...) are not valid for PowerShell; convert.
        win_archive=$(cygpath -w "$archive" 2>/dev/null || printf '%s' "$archive")
        (cd "$staging" && pwsh -NoProfile -Command \
            "Compress-Archive -Path dsa.exe,dsa.bash,dsa.ps1,README.md,LICENSE -DestinationPath '$win_archive' -Force")
    elif command -v powershell.exe >/dev/null 2>&1; then
        win_archive=$(cygpath -w "$archive" 2>/dev/null || printf '%s' "$archive")
        (cd "$staging" && powershell.exe -NoProfile -Command \
            "Compress-Archive -Path dsa.exe,dsa.bash,dsa.ps1,README.md,LICENSE -DestinationPath '$win_archive' -Force")
    else
        printf 'package-release.sh: need zip or PowerShell to build a zip\n' >&2
        exit 1
    fi
else
    tar -czf "$archive" -C "$staging" dsa dsa.bash dsa.ps1 README.md LICENSE
fi
printf '%s\n' "$archive"
