#!/usr/bin/env bash
# Regenerate golden expectations from the Bash dsa reference.
# Usage: DSA_BASH=/path/to/dsa.bash tests/golden/regenerate.sh
set -euo pipefail

here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo=$(cd -- "$here/../.." && pwd)
dsa_bash=${DSA_BASH:-}
if [[ -z $dsa_bash ]]; then
    for candidate in \
        "$repo/../powerpath-bash/dsa.bash" \
        "/c/Users/ncode/scripts/powerpath-bash/dsa.bash" \
        "$HOME/scripts/powerpath-bash/dsa.bash"; do
        if [[ -f $candidate ]]; then
            dsa_bash=$candidate
            break
        fi
    done
fi
if [[ -z $dsa_bash || ! -f $dsa_bash ]]; then
    printf 'regenerate.sh: set DSA_BASH to the reference dsa.bash\n' >&2
    exit 1
fi

work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
bash "$here/fixture_builder.sh" "$work/fixtures"

mkdir -p "$here/expected"
declare -A s3_ids=()
while IFS=$'\t' read -r -a fields || [[ ${#fields[@]} -gt 0 ]]; do
    [[ ${#fields[@]} -gt 0 ]] || continue
    id=${fields[0]}
    [[ -n $id && $id != \#* ]] || continue
    if [[ ${fields[1]-} == s3 ]]; then
        s3_ids[$id]=1
    fi
done < "$here/cases.tsv"
for f in "$here"/expected/*; do
    [[ -e $f ]] || continue
    base=${f##*/}
    id=${base%.*}
    if [[ -z ${s3_ids[$id]+x} ]]; then
        rm -f -- "$f"
    fi
done

regenerated=0
while IFS=$'\t' read -r -a fields || [[ ${#fields[@]} -gt 0 ]]; do
    [[ ${#fields[@]} -gt 0 ]] || continue
    id=${fields[0]}
    [[ -n $id && $id != \#* ]] || continue
    scope=${fields[1]}
    if [[ $scope == s3 ]]; then
        continue
    fi
    fixture=${fields[2]}
    args=("${fields[@]:3}")
    fixture_dir=$work/fixtures/$fixture
    if [[ ! -d $fixture_dir ]]; then
        printf 'regenerate.sh: missing fixture %s for %s\n' "$fixture" "$id" >&2
        exit 1
    fi
    root=$(cd "$fixture_dir" && pwd -P)
    # Git Bash's stat -L updates atime on Windows, which makes Bash's
    # -sp la/lad unstable there. If WSL is available, use Linux Bash for
    # those two atime cases so the golden matches Linux semantics.
    if [[ $id == times-sort-la || $id == times-sort-lad ]] &&
        [[ ${OS:-} == Windows_NT ]] && command -v wsl.exe >/dev/null 2>&1; then
        wsl_bash=$(wsl.exe wslpath -u "$dsa_bash" </dev/null 2>/dev/null | tr -d '\r')
        wsl_fixture=$(wsl.exe wslpath -u "$fixture_dir" </dev/null 2>/dev/null | tr -d '\r')
        set +e
        MSYS2_ARG_CONV_EXCL='*' MSYS_NO_PATHCONV=1 \
            wsl.exe -e bash -c \
            'cd "$1" || exit 125; shift; NO_COLOR=1 COLUMNS=100 LC_ALL=C.UTF-8 TERM=dumb bash "$0" "$@"' \
            "$wsl_bash" "$wsl_fixture" "${args[@]}" \
            </dev/null >"$here/expected/$id.stdout" 2>"$here/expected/$id.stderr"
        code=$?
        set -e
    else
        set +e
        (
            cd "$fixture_dir" || exit 125
            NO_COLOR=1 COLUMNS=100 LC_ALL=C.UTF-8 TERM=dumb \
                bash "$dsa_bash" "${args[@]}" \
                >"$here/expected/$id.stdout" 2>"$here/expected/$id.stderr"
        )
        code=$?
        set -e
    fi
    printf '%s\n' "$code" > "$here/expected/$id.exit"
    root_hex=$(printf '%s' "$root" | od -An -tx1 | tr -d ' \n')
    ROOT_HEX=$root_hex python3 - "$here/expected/$id.stdout" "$here/expected/$id.stderr" <<'PY'
import os, sys
root = bytes.fromhex(os.environ["ROOT_HEX"])
needle = root
replacement = b"{ROOT}"
for path in sys.argv[1:]:
    with open(path, "rb") as fh:
        data = fh.read()
    data = data.replace(needle, replacement)
    with open(path, "wb") as fh:
        fh.write(data)
PY
    regenerated=$((regenerated + 1))
done < "$here/cases.tsv"

printf 'regenerated %d cases\n' "$regenerated"
