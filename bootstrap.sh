#!/usr/bin/env bash
# Install the latest dsa release on Unix into ~/.local/bin (or DSA_INSTALL_DIR).
# Local archive override: DSA_ARCHIVE=/path/to/dsa-<version>-<target>.tar.gz
set -euo pipefail

repo=black-ether/dsa
install_dir=${DSA_INSTALL_DIR:-$HOME/.local/bin}
version=${DSA_VERSION:-}
archive=${DSA_ARCHIVE:-}
os=$(uname -s)
arch=$(uname -m)
case "$os:$arch" in
    Linux:x86_64) target=x86_64-unknown-linux-gnu ;;
    Darwin:arm64|Darwin:aarch64) target=aarch64-apple-darwin ;;
    Darwin:x86_64) target=x86_64-apple-darwin ;;
    *)
        printf 'bootstrap.sh: unsupported platform %s %s\n' "$os" "$arch" >&2
        exit 1
        ;;
esac

tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
if [[ -z $archive ]]; then
    if [[ -z $version ]]; then
        # Resolve "latest" from the github.com redirect first: the
        # unauthenticated api.github.com rate limit is per-IP and shared
        # egress IPs hit it fast. Fall back to the API if that fails.
        location=$(curl -fsSI --connect-timeout 10 --max-time 60 \
            "https://github.com/$repo/releases/latest" 2>/dev/null |
            sed -n 's/^[Ll]ocation:.*\/releases\/tag\/v\{0,1\}\([^[:space:]]*\).*/\1/p' |
            tr -d '\r' | head -1) || location=
        version=$location
        if [[ -z $version ]]; then
            api=${DSA_UPDATE_API_URL:-https://api.github.com/repos/$repo/releases/latest}
            metadata=$(curl -fsSL --connect-timeout 10 --max-time 60 "$api") || {
                printf 'bootstrap.sh: could not fetch latest release metadata\n' >&2
                exit 1
            }
            version=$(printf '%s\n' "$metadata" |
                sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"v\{0,1\}\([^"]*\)".*/\1/p' |
                head -1)
        fi
        if [[ -z $version ]]; then
            printf 'bootstrap.sh: could not determine latest release version\n' >&2
            exit 1
        fi
    fi
    archive=$tmp/dsa-$version-$target.tar.gz
    url=https://github.com/$repo/releases/download/v$version/dsa-$version-$target.tar.gz
    curl -fsSL --connect-timeout 10 --max-time 120 -o "$archive" "$url" || {
        printf 'bootstrap.sh: could not download %s\n' "$url" >&2
        exit 1
    }
fi
extract=$tmp/extract
mkdir -p "$extract"
tar -xzf "$archive" -C "$extract" || {
    printf 'bootstrap.sh: could not extract %s\n' "$archive" >&2
    exit 1
}
find_file() {
    local name=$1
    find "$extract" -type f -name "$name" -print -quit 2>/dev/null
}
bin_src=$(find_file dsa)
wrapper_bash=$(find_file dsa.bash)
wrapper_ps=$(find_file dsa.ps1)
readme_src=$(find_file README.md)
license_src=$(find_file LICENSE)
if [[ -z $bin_src || -z $wrapper_bash || -z $wrapper_ps ]]; then
    printf 'bootstrap.sh: archive is missing dsa, dsa.bash or dsa.ps1\n' >&2
    exit 1
fi
mkdir -p "$install_dir"
cp -- "$bin_src" "$install_dir/dsa"
chmod 755 "$install_dir/dsa"
cp -- "$wrapper_bash" "$install_dir/dsa.bash"
cp -- "$wrapper_ps" "$install_dir/dsa.ps1"
if [[ -n $readme_src ]]; then
    cp -- "$readme_src" "$install_dir/README.md"
fi
if [[ -n $license_src ]]; then
    cp -- "$license_src" "$install_dir/LICENSE"
fi
printf 'dsa installed to %s\n' "$install_dir"
printf 'Add to PATH: export PATH="%s:$PATH"\n' "$install_dir"
printf 'For Bash $aN support: source "%s/dsa.bash"\n' "$install_dir"
