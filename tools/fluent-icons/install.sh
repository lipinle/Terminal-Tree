#!/usr/bin/env bash
# Explicit per-user setup; never edits shell startup or terminal profiles.
set -euo pipefail
umask 077
(( EUID != 0 )) || { echo 'Run without sudo.' >&2; exit 1; }
here=$(dirname -- "$(realpath -e -- "$0")")
data_home=$HOME/.local/share
if [[ -n ${XDG_DATA_HOME:-} ]]; then data_home=$XDG_DATA_HOME; fi
root="$data_home/fonts/terminal-tree-icons-v1"
[[ $root == /* && ! -L $root ]] || { echo 'Invalid font directory.' >&2; exit 1; }
for c in fc-cache sha256sum cmp; do command -v "$c" >/dev/null; done
if [[ ${1:-} == --uninstall ]]; then
    (( $# == 1 )) || exit 2
    [[ -d $root && -O $root && -f $root/manifest.sha256 && ! -L $root/manifest.sha256 ]] || exit 1
    cd -- "$root"
    [[ -f TerminalTreeIcons.otf && -f LICENSE && ! -L TerminalTreeIcons.otf && ! -L LICENSE ]] || exit 1
    sha256sum -- TerminalTreeIcons.otf LICENSE | cmp -s - manifest.sha256 || { echo 'Modified files: refusing removal.' >&2; exit 1; }
    rm -- TerminalTreeIcons.otf LICENSE manifest.sha256
    cd ..
    rmdir -- "$root" || true
    fc-cache -f
    echo 'Remove your terminal font mapping and TT_FLUENT_FONT_READY setting manually.'
    exit
fi
(( $# == 1 )) || { echo 'Usage: install.sh --download | SOURCE_DIR | --uninstall' >&2; exit 2; }
python3 -c 'import fontTools' || { echo 'Install python3-fonttools first.' >&2; exit 1; }
[[ ! -e $root && ! -L $root ]] || { echo 'Font directory already exists; uninstall verified old version first.' >&2; exit 1; }
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
if [[ $1 == --download ]]; then
    command -v curl >/dev/null
    base=https://raw.githubusercontent.com/microsoft/fluentui-system-icons/a3de63245b4fa49c30e20d9838593a105affe774
    for f in FluentSystemIcons-Filled.ttf FluentSystemIcons-Filled.json FluentSystemIcons-Regular.ttf FluentSystemIcons-Regular.json; do
        curl --fail --silent --show-error --location --proto '=https' --max-time 120 --output "$tmp/$f" "$base/fonts/$f"
    done
    curl --fail --silent --show-error --location --proto '=https' --max-time 120 --output "$tmp/LICENSE" "$base/LICENSE"
    source=$tmp
else
    source=$(realpath -e -- "$1")
fi
python3 "$here/build.py" "$source" "$tmp/TerminalTreeIcons.otf"
[[ -s $source/LICENSE ]] || { echo 'Upstream LICENSE missing.' >&2; exit 1; }
mkdir -p -- "$(dirname -- "$root")"
mkdir -- "$root"
install -m 644 -- "$tmp/TerminalTreeIcons.otf" "$root/TerminalTreeIcons.otf"
install -m 644 -- "$source/LICENSE" "$root/LICENSE"
(cd -- "$root"; sha256sum -- TerminalTreeIcons.otf LICENSE > manifest.sha256)
fc-cache -f
printf '%s\n' 'Ghostty: font-codepoint-map = U+E100-U+E136=Terminal Tree Icons' 'Kitty: symbol_map U+E100-U+E136 Terminal Tree Icons' 'Restart terminal and inspect the glyphs before exporting TT_FLUENT_FONT_READY=1.'
printf 'Font test: \uE101 \uE108 \uE12A \uE136\n'
