# Thin Bash wrapper for the dsa binary.
# Source this file: the wrapper only manages session index variables ($aN).
# All traversal, filtering and rendering logic lives in the binary.

if [[ -n ${BASH_SOURCE[0]-} ]]; then
    _DSA_WRAPPER_DIR=$(CDPATH= cd -- "$(dirname -- "${BASH_SOURCE[0]}")" 2>/dev/null && pwd -P)
fi

_dsa_binary() {
    local candidate
    if [[ -n ${_DSA_WRAPPER_DIR-} ]]; then
        for candidate in "$_DSA_WRAPPER_DIR/dsa" "$_DSA_WRAPPER_DIR/dsa.exe"; do
            if [[ -f $candidate && -x $candidate ]]; then
                printf '%s\n' "$candidate"
                return 0
            fi
        done
    fi
    candidate=$(type -P dsa 2>/dev/null || true)
    if [[ -n $candidate && -x $candidate ]]; then
        printf '%s\n' "$candidate"
        return 0
    fi
    candidate=$(type -P dsa.exe 2>/dev/null || true)
    if [[ -n $candidate && -x $candidate ]]; then
        printf '%s\n' "$candidate"
        return 0
    fi
    return 1
}

_dsa_has_index_flag() {
    local arg literal=0 skip=0
    for arg in "$@"; do
        if (( literal )); then
            continue
        fi
        if (( skip )); then
            skip=0
            continue
        fi
        case $arg in
            --) literal=1 ;;
            -i|--index) return 0 ;;
            -l|--depth|-sp|--sort|-xf|--exclude-file|-xd|--exclude-dir|-xdr|--exclude-dir-regex|-is|--isolate|-mf|--match-file|-mfd|--match-folder|--out)
                skip=1 ;;
        esac
    done
    return 1
}

dsa() {
    local bin tmp status old_count new_count i tmp_arg win
    bin=$(_dsa_binary) || {
        printf 'dsa: binary not found beside wrapper or on PATH\n' >&2
        return 127
    }
    if ! _dsa_has_index_flag "$@"; then
        "$bin" "$@"
        return $?
    fi
    old_count=0
    if [[ ${_asd_index_var_count:-} =~ ^[0-9]+$ ]]; then
        old_count=$_asd_index_var_count
    fi
    tmp=$(mktemp "${TMPDIR:-/tmp}/dsa-index.XXXXXX" 2>/dev/null) || {
        printf 'dsa: cannot create temporary file for index variables\n' >&2
        return 1
    }
    tmp_arg=$tmp
    if command -v cygpath >/dev/null 2>&1; then
        win=$(cygpath -w -- "$tmp" 2>/dev/null) || win=
        if [[ -n $win ]]; then
            tmp_arg=$win
        fi
    fi
    if "$bin" --index-vars-file="$tmp_arg" --shell=bash "$@"; then
        status=0
    else
        status=$?
    fi
    if (( status == 0 )) && [[ -f $tmp ]]; then
        . "$tmp"
        new_count=${_asd_index_var_count:-0}
        if ! [[ $new_count =~ ^[0-9]+$ ]]; then
            printf 'dsa: invalid index variable count from binary\n' >&2
            rm -f -- "$tmp" 2>/dev/null || :
            return 1
        fi
        for ((i = new_count + 1; i <= old_count; i++)); do
            unset "a$i" 2>/dev/null || :
        done
    fi
    rm -f -- "$tmp" 2>/dev/null || :
    return "$status"
}

dsaup() {
    local repo=${DSA_REPO:-"$HOME/scripts/dsa"}
    local dest_dir=${DSA_INSTALL_DIR-}
    if [[ -z $dest_dir ]]; then
        case ${OSTYPE-} in
            msys*|cygwin*|win32*) dest_dir="$HOME/AppData/Local/dsa/bin" ;;
            *) dest_dir="$HOME/.local/bin" ;;
        esac
    fi
    local manifest="$repo/Cargo.toml"
    local built="$repo/target/release/dsa.exe"
    local dest
    if [[ ! -f $manifest ]]; then
        printf 'dsaup: repo not found at %s (set DSA_REPO)\n' "$repo" >&2
        return 1
    fi
    cargo build --release --manifest-path "$manifest" || return $?
    if [[ ! -f $built && -f "$repo/target/release/dsa" ]]; then
        built="$repo/target/release/dsa"
    fi
    if [[ ! -f $built ]]; then
        printf 'dsaup: built binary not found in %s/target/release\n' "$repo" >&2
        return 1
    fi
    # Install under the built binary's own name: dsa.exe on Windows,
    # plain dsa elsewhere. Installing a Unix build as dsa.exe would
    # leave the wrapper running the stale dsa beside it.
    dest="$dest_dir/${built##*/}"
    mkdir -p -- "$dest_dir" || return $?
    if [[ -f $dest ]]; then
        cp -- "$dest" "$dest.bak" || return $?
    fi
    cp -- "$built" "$dest" || return $?
    chmod +x -- "$dest" 2>/dev/null || :
    "$dest" --version
}
