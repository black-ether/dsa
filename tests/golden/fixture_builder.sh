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
    "$dest/gitrepo/empty" \
    "$dest/gev/empty" \
    "$dest/match/empty"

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

# Ignored fixture files: matched by the fixtures' own .gitignore,
# so git cannot carry them; create them here or a fresh clone
# cannot reproduce the golden output.
mkdir -p "$dest/gitrepo/ignored" "$dest/gitbin/ignored" "$dest/gitbin/target/debug"
printf 'cache\n' > "$dest/gitrepo/ignored/cache.dat"
printf 'tmp\n' > "$dest/gitrepo/skip.tmp"
printf 'tmp\n' > "$dest/gitbin/skip.tmp"
printf 'cache\n' > "$dest/gitbin/ignored/cache.dat"
python3 -c "import sys; sys.stdout.write('x'*1536)" > "$dest/gitbin/target/debug/app.exe"
printf 'dlldlld\n' > "$dest/gitbin/target/debug/lib.dll"
python3 -c "import sys; sys.stdout.write('MZ'+'x'*1533+'\n')" > "$dest/gitbin/target/debug/tool"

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

# Second git repository for ignored binary artifacts and -is bin sizing.
gitbin_dir=$dest/gitbin
git -C "$gitbin_dir" init -q
git -C "$gitbin_dir" symbolic-ref HEAD refs/heads/main
git -C "$gitbin_dir" config user.name Fixture
git -C "$gitbin_dir" config user.email fixture@example.com
git -C "$gitbin_dir" config commit.gpgsign false
git -C "$gitbin_dir" config core.autocrlf false
git -C "$gitbin_dir" add -- .gitignore README.md src notes.txt
GIT_AUTHOR_DATE='2020-01-01T00:00:00Z' \
GIT_COMMITTER_DATE='2020-01-01T00:00:00Z' \
    git -C "$gitbin_dir" commit -q -m 'fixture commit'

# Best effort executable bit for the Unix extensionless binary shapes.
chmod +x "$dest/bins/app" "$dest/gitbin/target/debug/tool" 2>/dev/null || true

# Deterministic mtime/atime for everything, then distinct times fixture values.
find "$dest" -mindepth 1 -not -type l -not -path "$dest/times/*" -exec touch -t 202001010000 {} + 2>/dev/null || true
# A recent file for -mf age filtering; tests run shortly after building.
touch "$dest/match/fresh/README.md"
set_time() {
    local file=$1 atime=$2 mtime=$3
    touch -m -t "$mtime" "$file"
    touch -a -t "$atime" "$file"
}
# Future dates: on macOS, setting mtime before birth also moves the
# birth time, which would destroy the creation-order sequence above.
set_time "$dest/times/zulu.txt"   203002030101 203001030101
set_time "$dest/times/alpha.md"  203002010101 203001010101
set_time "$dest/times/middle.log" 203002020101 203001020101
