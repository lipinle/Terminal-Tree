#!/usr/bin/env bash
# Install a native preview side by side, without editing .bashrc or Python runtime.
set -euo pipefail
if (( EUID == 0 )); then echo "Run as normal user, not sudo." >&2; exit 1; fi
IFS= read -r -d '' script_path < <(realpath -ze -- "$0")
here=${script_path%/*}
usage() {
    echo "Usage: bash rust/install-preview.sh NEW_DIRECTORY" >&2
    echo "       bash rust/install-preview.sh --update OLD_DIRECTORY NEW_DIRECTORY" >&2
    exit 2
}
if [[ ${1:-} == --update ]]; then
    (( $# == 3 )) && [[ -n "$2" && -n "$3" ]] || usage
    bash "$here/verify-preview-install.sh" "$2"
    shift 2
fi
(( $# == 1 )) && [[ -n "$1" ]] || usage
IFS= read -r -d '' target < <(realpath -zm -- "$1")
IFS= read -r -d '' lexical < <(realpath -zms -- "$1")
[[ "$target" == "$lexical" && ! -L "$1" ]] ||
    { echo "Plain installation path required." >&2; exit 1; }
if [[ -e "$target" || -L "$target" ]]; then echo "Refusing existing destination." >&2; exit 1; fi
IFS= read -r -d '' parent < <(dirname -z -- "$target")
[[ -d "$parent" && -O "$parent" ]] || { echo "Owned existing parent required." >&2; exit 1; }
parent_mode=$(stat -c "%a" -- "$parent")
(( (8#$parent_mode & 022) == 0 )) || { echo "Non-writable-by-others parent required." >&2; exit 1; }
parent_identity=$(stat -c "%d:%i:%u:%a" -- "$parent")
leaf=${target##*/}
builtin cd -- "$parent"
[[ $(stat -c "%d:%i:%u:%a" -- .) == "$parent_identity" ]] ||
    { echo "Installation parent changed before build." >&2; exit 1; }
# Use the same explicit build directory that supplies the installed binary.
# An inherited CARGO_TARGET_DIR or cargo configuration must not select a
# different artifact while this script copies a stale local executable.
(
    builtin cd -- "$here"
    cargo build --locked --release --manifest-path "$here/Cargo.toml" --target-dir "$here/target" --features native-ops --bin terminal-tree
)
[[ $(stat -c "%d:%i:%u:%a" -- .) == "$parent_identity" &&
   $(stat -c "%d:%i:%u:%a" -- "$parent") == "$parent_identity" ]] ||
    { echo "Installation parent changed during build." >&2; exit 1; }
umask 077
mkdir -- "./$leaf"
# Anchor writes to the new directory, not to a repeatedly resolved absolute
# pathname. Refuse path substitution; not a same-user race guarantee.
[[ -d "./$leaf" && ! -L "./$leaf" ]] ||
    { echo "Installation directory changed." >&2; exit 1; }
install_identity=$(stat -c "%d:%i:%u:%a" -- "./$leaf")
builtin cd -- "./$leaf"
[[ $(stat -c "%d:%i:%u:%a" -- .) == "$install_identity" &&
   $(stat -c "%u:%a" -- .) == "$EUID:700" &&
   $(stat -c "%d:%i:%u:%a" -- "$target") == "$install_identity" ]] ||
    { echo "Installation directory changed." >&2; exit 1; }
# Never overwrite existing files. Failure leaves a new directory for inspection.
( set -o noclobber; cat -- "$here/target/release/terminal-tree" > terminal-tree )
chmod 700 -- terminal-tree
( set -o noclobber; cat -- "$here/integration-preview.sh" > integration.sh )
( set -o noclobber; sha256sum -- terminal-tree integration.sh > manifest.sha256 )
bash "$here/verify-preview-install.sh" "$target"
[[ $(stat -c "%d:%i:%u:%a" -- .) == "$install_identity" &&
   $(stat -c "%d:%i:%u:%a" -- "$target") == "$install_identity" ]] ||
    { echo "Installation directory changed during verification." >&2; exit 1; }
sync -f -- .
./terminal-tree --version
printf 'Preview installed. Explicit opt-in: source %q\n' "$target/integration.sh"
printf 'Existing Python installation and .bashrc unchanged.\n'
