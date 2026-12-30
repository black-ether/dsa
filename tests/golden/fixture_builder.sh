#!/usr/bin/env bash
# Materialise the deterministic golden fixture trees under DEST.
# Used by regenerate.sh and by the Rust golden test.
set -euo pipefail

dest=${1:?usage: fixture_builder.sh DEST}
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
src=$here/fixtures

rm -rf -- "$dest"
mkdir -p -- "$dest"
cp -R "$src/." "$dest/"

# Empty directories (git cannot carry them on its own).
mkdir -p \
    "$dest/basic/empty" \
    "$dest/basic/nested/empty" \
    "$dest/deep/a/empty" \
    "$dest/gitrepo/empty"

# The times fixture is created in a fixed order so creation-time sorts
# have a deterministic sequence; contents come from the committed tree.
rm -rf -- "$dest/times"
mkdir -p -- "$dest/times"
for name in zulu.txt alpha.md middle.log; do
    cp "$src/times/$name" "$dest/times/$name"
    if [[ $name != middle.log ]]; then
        sleep 0.1
    fi
done

# Symlinks fixture: file link, directory link and a broken link.
rm -f "$dest/symlinks/link.txt" "$dest/symlinks/linkdir" "$dest/symlinks/broken"
MSYS=winsymlinks:nativestrict ln -s target.txt "$dest/symlinks/link.txt"
MSYS=winsymlinks:nativestrict ln -s dir "$dest/symlinks/linkdir"
MSYS=winsymlinks:nativestrict ln -s missing.txt "$dest/symlinks/broken"

# Small git repository with tracked, untracked and ignored files.
git_dir=$dest/gitrepo
git -C "$git_dir" init -q
git -C "$git_dir" symbolic-ref HEAD refs/heads/main
git -C "$git_dir" config user.name Fixture
git -C "$git_dir" config user.email fixture@example.com
git -C "$git_dir" config commit.gpgsign false
git -C "$git_dir" config core.autocrlf false
git -C "$git_dir" add -- .gitignore tracked.txt src docs
GIT_AUTHOR_DATE='2020-01-01T00:00:00Z' \
GIT_COMMITTER_DATE='2020-01-01T00:00:00Z' \
    git -C "$git_dir" commit -q -m 'fixture commit'

# Best effort executable bit for the Unix extensionless binary shape.
chmod +x "$dest/bins/app" 2>/dev/null || true

# Deterministic mtime/atime for everything, then distinct times fixture values.
find "$dest" -mindepth 1 -not -type l -exec touch -t 202001010000 {} + 2>/dev/null || true
set_time() {
    local file=$1 atime=$2 mtime=$3
    touch -m -t "$mtime" "$file"
    touch -a -t "$atime" "$file"
}
set_time "$dest/times/zulu.txt"   202002030101 202001030101
set_time "$dest/times/alpha.md"  202002010101 202001010101
set_time "$dest/times/middle.log" 202002020101 202001020101
