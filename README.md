<div align="center">

# Terminal Tree

**A desktop-inspired file manager, right inside your terminal.**

Browse a real directory tree, switch between desktop-style file views, inspect documents and manage files within explicitly approved workspaces — without leaving your terminal.

[![Stable](https://img.shields.io/badge/Stable-3.0.0-238636?style=flat-square)](https://github.com/lipinle/Terminal-Tree/releases/tag/v3.0.0)
[![Preview](https://img.shields.io/badge/Preview-3.1.0--alpha.1-64748b?style=flat-square)](#ux-preview-linux-build-from-source)
[![Rust](https://img.shields.io/badge/Rust-000000?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Linux](https://img.shields.io/badge/Linux-native-FCC624?style=flat-square&logo=linux&logoColor=black)](#system-requirements)
[![License](https://img.shields.io/badge/License-MIT-2563eb?style=flat-square)](LICENSE)

[Download](#install) · [Features](#features) · [Compatibility](#terminal-compatibility) · [Update & Uninstall](#update-and-uninstall) · [Fonts](#fonts-and-file-icons) · [Add-ons](#add-ons) · [Troubleshooting](#help-and-troubleshooting)

</div>

> **Choose your version:** [Standard 3.0.0](https://github.com/lipinle/Terminal-Tree/releases/tag/v3.0.0) is the stable Rust release. This development branch contains the experimental 3.1.0-alpha.1 UX preview described below. New UI features and graphics add-ons are not part of the stable release archive.

The Rust edition is the actively maintained implementation. Legacy Python installations are not modified by the preview installer.

| Edition | Status | Intended use |
| :--- | :--- | :--- |
| Standard 3.0.0 | Published stable release | Existing stable installations |
| Standard 3.1.0-alpha.1 | Development preview | Testing the new file manager UI and integrations |
| Paranoid 3.1.0-alpha.1 | Development preview, source/CI build | Advanced journal analysis and explicit recovery tools |

**Candidate validation:** the latest completed source-test snapshot, [`111026f`](https://github.com/lipinle/Terminal-Tree/commit/111026f859f4423ee035c5805c71ec6cb6a6d179), passed 26 of 28 jobs, including all 13 virtual power-cut scenarios. Development and Ubuntu 22.04 runtime checks failed in the Visual Preview UI test after the Add-ons menu changed. This is not a security certification or stable-release approval. Native Mint visual acceptance, COSMIC testing and independent security review remain open.

[GitHub Actions](https://github.com/lipinle/Terminal-Tree/actions) · [Preview build artifacts](https://github.com/lipinle/Terminal-Tree/actions/workflows/rust.yml) · [Release acceptance](tests/P0-ACCEPTANCE.md)

CI artifacts are experimental builds, not published stable installers. Sign in to GitHub to download available artifacts and check the exact commit and its test results.

<a id="features"></a>

## ✨ Features

| Explore | Work | Personalize |
| :--- | :--- | :--- |
| Tree, List and Grid views | Dual-pane file management | Dark and light themes |
| Clickable sidebar and bookmarks | Scoped copy, move and rename | File-type icons and colors |
| Tabs and clickable breadcrumbs | File and folder creation | Resizable panels and layout zoom |
| Text, Markdown, image and PDF preview | Git manager and archive inspection | Custom navigation shortcuts |
| Folder filter and command palette | Read-only archive inspection | Native icons, font profiles and custom mappings |

Session and application preferences can be saved through Settings.

Image/PDF previews require optional helpers. Terminal Tree is a file manager, not a terminal emulator. It uses native rendering for navigation, file icons and colors, and delegates new terminal tabs or windows to the user's emulator. See [terminal compatibility](#terminal-compatibility) for the supported routes.

<a id="system-requirements"></a>

## 💻 System requirements

| Operating system | Availability |
| :--- | :--- |
| Linux (Ubuntu 22.04 / 24.04) | Native file operations; candidate CI covers both, with the current 22.04 Visual Preview UI test outstanding |
| Linux Mint / Debian-based distributions | Build from source; compatibility depends on system libraries |
| Other Linux distributions | Source build; not individually certified |
| Windows | Reduced read-only source build; candidate Windows CI passed on the recorded snapshot; no published binary |
| macOS | Not runtime-validated; no supported release package yet |

The stable prebuilt archive is Linux x86-64 and targets Ubuntu 24.04-compatible system libraries. For the development preview, use a current stable Rust toolchain, a C toolchain and GNU/Linux utilities. The optional visual helper requires Rust 1.92 or newer. The development preview has CI coverage; the exact release candidate must pass the release acceptance matrix before publication.

<a id="terminal-compatibility"></a>

## 🖥️ Terminal compatibility

Terminal Tree shares the same file manager UI across terminals. Graphics quality depends on the terminal's capabilities.

| Terminal | Live image/PDF | Expanded image/PDF |
| :--- | :--- | :--- |
| Kitty / Ghostty / WezTerm (primary) | Native RGB² | Native RGB² |
| GNOME Terminal (X11; compatibility) | X11 RGB¹ | X11 RGB¹ |
| Konsole (primary) | Unicode or explicit Kitty RGB² | Kitty RGB or Sixel² |
| Alacritty / COSMIC Terminal (primary) | Unicode | Unicode |
| Ptyxis (primary) | Unicode | Unicode or explicit Sixel on a compatible VTE build² |
| foot / mlterm | Unicode | Sixel² |
| xterm | Unicode | Sixel² |
| XFCE Terminal | Unicode | Unicode |
| tmux / screen / other terminals | Unicode | Unicode |

¹ Experimental X11 helper; use a dedicated single-tab GNOME Terminal on X11. If placement fails, the program uses Unicode.

² Requires a compatible terminal version and protocol. Kitty, Ghostty and WezTerm are automatically recognized; foot and mlterm use Sixel in expanded previews. Other terminals may require manual selection. Individual terminal integrations still need real-world validation.

### External terminal integration

Kitty, Ghostty, WezTerm, Alacritty, Ptyxis, COSMIC Terminal and Konsole are primary development targets; GNOME Terminal is a compatibility target.

| Terminal | Ctrl+Y / Terminal button |
| :--- | :--- |
| Kitty | Tab via an already permitted local remote-control socket |
| Ghostty | Tab via its Linux tab command (1.4+) |
| WezTerm | Tab via the inherited local Unix socket and current pane ID |
| Ptyxis / Konsole / GNOME Terminal | Tab using emulator-specific commands |
| Alacritty | Window via local IPC |
| COSMIC Terminal | Separate window using the working-directory option; native desktop acceptance pending |

The terminal decides where to place its tab or window. Terminal Tree does not enable remote control, open a TCP connection or dispatch terminal commands through SSH, tmux or screen. If detection is ambiguous, set `TT_TERMINAL` to `kitty`, `ghostty`, `wezterm`, `alacritty`, `ptyxis`, `cosmic-term`, `konsole` or `gnome-terminal`; `auto` is the default. Use your emulator's own shortcut if its version does not support the requested route.

Desktop CI has exercised real navigation, resize and exit on six primary terminals, and working-directory tab creation on Kitty and WezTerm. This does not certify all external-tab routes or pixel rendering.

If graphics do not work, start with `TT_GRAPHICS=unicode`. For compatible terminals, `TT_GRAPHICS=kitty` (also `TT_GRAPHICS=ghostty`, `TT_GRAPHICS=wezterm` or `TT_GRAPHICS=konsole`) or `TT_GRAPHICS=sixel` selects the protocol explicitly. Native graphics are optional; browsing does not depend on them.

<a id="install"></a>

## 📦 Install

### Stable release (Linux x86-64)

1. Download `terminal-tree-3.0.0-linux-x86_64.tar.gz` and `SHA256SUMS` from [Standard 3.0.0](https://github.com/lipinle/Terminal-Tree/releases/tag/v3.0.0).
2. In the download directory, verify and extract:

~~~bash
sha256sum -c SHA256SUMS && \
  mkdir "$HOME/terminal-tree-3.0.0" && \
  tar -xzf terminal-tree-3.0.0-linux-x86_64.tar.gz \
    -C "$HOME/terminal-tree-3.0.0"
~~~

3. Open the extracted directory and run the included executable:

~~~bash
cd "$HOME/terminal-tree-3.0.0" && ./terminal-tree --version
./terminal-tree --browse "$HOME"
~~~

If the binary cannot run on your distribution, build from source instead. The downloaded archive is not a package-manager installation.

### UX preview (Linux, build from source)

Install [Rust](https://www.rust-lang.org/tools/install) first. On Ubuntu or Linux Mint:

~~~bash
sudo apt install git build-essential coreutils gzip
git clone --branch release-candidate/3.1.0-p0 \
  https://github.com/lipinle/Terminal-Tree.git terminal-tree-source
cd terminal-tree-source
bash rust/install-preview.sh "$HOME/terminal-tree-preview"
~~~

Open the application:

~~~bash
"$HOME/terminal-tree-preview/terminal-tree" --app "$HOME"
~~~

The installer builds the native Standard preview with the locked dependencies, verifies the installed binary and integration script, and refuses to overwrite an existing directory. Run it as a normal user, not with sudo. It does not change your shell configuration or replace existing installations.

### Bash launcher shortcut (Ctrl+Down)

Source the installed integration from an interactive Bash shell:

~~~bash
source "$HOME/terminal-tree-preview/integration.sh"
~~~

Press **Ctrl+Down** at the Bash prompt to open Terminal Tree's read-only Dashboard in the current directory. The binding launches `tt` (the same command used by earlier managed preview installers; `tt_rust_app` remains a compatibility alias), preserves an unfinished command line and returns to the same shell on exit. It does not open an embedded terminal or automatically change directory. Use `tt_rust_nav` separately for shell directory selection.

To enable the shortcut in future Bash sessions, add the same `source` line to `~/.bashrc` yourself. Sourcing explicitly replaces the Ctrl+Down Readline binding in Emacs and Vi keymaps; set `TT_CTRL_DOWN=0` before sourcing if you prefer not to install that binding. For upgrades, replace the old managed integration source path rather than loading two installations. The last sourced installation determines the active launcher binary; a Readline binding does not run both commands. The installer does not edit shell startup files. The terminal must deliver the standard Ctrl+Down sequence (`ESC [ 1 ; 5 B`); terminal or desktop shortcuts can intercept it.

### Windows (read-only source build)

No Windows binary or installer is published. With Rust and its Windows MSVC C++ build tools installed, you can build the portable edition from the checkout in PowerShell:

~~~powershell
cargo build --locked --release --manifest-path rust/Cargo.toml --no-default-features --bin terminal-tree
.\rust\target\release\terminal-tree.exe --app $HOME
~~~

Native file writes and Linux-only add-ons are unavailable. The portable Windows build is read-only; the exact release candidate must pass Windows CI before publication.

<a id="update-and-uninstall"></a>

## 🔄 Update and uninstall

### Update the UX preview

From your source checkout:

~~~bash
git pull --ff-only
bash rust/install-preview.sh --update \
  "$HOME/terminal-tree-preview" \
  "$HOME/terminal-tree-preview-new"
~~~

The update installs alongside the old version. Try the new executable before removing the previous installation. Use a fresh destination name each time. Rebuild any optional helpers from the same checkout if you use them.

The 3.0.0 release archive is not a manifest-managed preview: do not pass it to `--update` or the preview uninstaller. To try this candidate alongside 3.0.0, use the fresh-directory install command above, keep the old executable, and use a separate `TT_APP_CONFIG_DIR` and disposable workspace for candidate testing. Roll back by running the old executable. The installer does not migrate configuration files. The candidate can read older companion preferences, retains the 7-Zip and Git toggles, and keeps its serialized settings compatible with the previous preview format; use separate settings directories when comparing versions. For future stable archives, download and verify the next release and extract into a new directory rather than overwriting the old version.

### Uninstall

Close Terminal Tree first. From the source checkout:

~~~bash
bash rust/uninstall-preview.sh "$HOME/terminal-tree-preview" --yes
~~~

The script removes only the verified, managed installation files. It leaves the empty directory, your files and preferences untouched. Substitute the exact installation directory you want to remove. For a downloaded archive, remove only the dedicated extracted application directory using your file manager; do not use the source-install uninstaller for it.

<a id="getting-started"></a>

## 🚀 Getting started

The UX preview opens in Tree view. Use the toolbar to switch views, click folders in Places, and select a file to preview it. Drag panel dividers to resize them. The file view uses the available height above the status bar. Open **Settings** to customize the layout and save preferences. Settings and Add-ons use a shared list and detail view: navigate with arrows, Enter/Right or mouse, and Back/Esc to return. Narrow windows switch to a single-column list; settings cannot be activated when their labels are clipped. The dashboard keeps the folder filter and match count in the file header, separate from operation messages. Click Search (or press /) to edit the current-folder name filter; Enter accepts, Esc restores the previous filter, and Clear removes it when the full button is visible. Grid view centers file icons and wraps names within each tile. The sidebar groups My Computer, Bookmarks and Devices; the preview yields space when the file area would become too narrow.

### Tree, Grid and List

Tree View uses continuous branch connectors (`├─▸`, `└─▸`, `│`) and lazy expansion of plain directories. Right expands a selected folder or moves to its first child; Left collapses or moves to its parent. Click a folder's own branch marker to expand/collapse at any depth. Expanded rows remain read-only inspection; Enter navigates to a directory or selects a file in its parent before scoped writes. Deep indentation compacts in narrow windows. Symlink and mount boundaries and existing scan limits remain in effect.

Desktop grid: press `1` for a full-width icon layout with original multi-cell folder artwork, distinct common-folder colors, centered names and clickable zoom controls. Preview closes when entering Grid from another view and the previous setting is restored when returning to Tree or List. F9 can reopen preview while in Grid. ASCII and hidden-icon preferences are respected. This is terminal-cell artwork, not a graphical desktop widget or copied Nemo icons. Tree remains the default. In read-only browsing, Tree automatically expands one level of plain subdirectories, with a bounded initial scan (up to 64 attempts, 512 entries per folder and 2048 added rows). Unreadable, oversized or cross-device directories stay collapsed. Escape returns to ordinary rows; selecting Tree again restores the initial hierarchy. Set `TT_TREE_AUTO_EXPAND=0` for manual-only expansion. Writable workspaces retain explicit expansion to avoid changing file-action targets.

Native bitmap Grid icons are enabled by default on local Kitty-protocol terminals; set `TT_GRID_GRAPHICS=0` to disable them. Original fixed-size RGB artwork is generated in memory (up to 32 visible tiles); the existing cell-art remains the fallback and no file image decoder is used. This is opt-in pending native pixel, resize and modal-placement verification. The folder filter retains incremental redraws while typing, with fresh filesystem scans and scoped checks.

### File operations

The default application is read-only. To try copy, move, rename and other scoped file actions in an empty test workspace:

~~~bash
demo=$(mktemp -d)
mkdir -m 700 "$demo/work" "$demo/journal" "$demo/work/data"
"$HOME/terminal-tree-preview/terminal-tree" \
  --app-workspace "$demo/work" "$demo/journal" "$demo/work/data"
~~~

Review the displayed paths before confirming an operation. Opening a writable workspace checks its private journal and displays pending entries, including source, destination and staging paths. Pending does not prove failure or that an original remains at its initial path. No automatic recovery or cleanup is performed.

Standard retains verified, synced, no-replace transfers and original retention for supported cross-device moves. Advanced journal classification and explicit retained recovery copy are compiled only with `native-ops,paranoid-preview`; the journal format remains shared. The Paranoid preview is not a separate certified release. The journal is not a backup. External Bash and Git commands use ordinary OS permissions outside the file-operation journal. Start with disposable files and keep independent backups.

<a id="shortcuts"></a>

### ⌨️ Shortcuts

| Shortcut | Action |
| :--- | :--- |
| Ctrl+Down (at Bash prompt) | Launch the Dashboard after sourcing integration.sh |
| Arrow keys / Enter | Navigate / open |
| Ctrl+1 / 2 / 3 | Grid / List / Tree |
| Ctrl+L / Ctrl+F | Location / filter |
| Ctrl+T / Ctrl+W | New / close tab |
| F8 / Tab | Dual panes / switch focus |
| Ctrl+C / X / V | Copy / cut / paste in writable mode |
| F9 | Toggle preview panel |
| Alt+P | Switch Auto / Info / Hex preview |
| Ctrl+Y | Request an external tab or window in the current directory |
| Alt+V | Open expanded visual preview |
| F10 / Shift+F10 | Menu / context menu |
| Ctrl+O / Ctrl+R | Focus panel / resize panels |
| Alt+= / Alt+- | Zoom in / out in single-pane views |
| Alt+G / Ctrl+P | Git manager / companion tools |
| Alt+Z | Inspect selected archive (read-only) |
| F11 / Shift+F11 | Icon style / Add-ons |
| Ctrl+K / Ctrl+, | Command palette / settings |
| F1 / q | Help / exit |

These shortcuts describe the Dashboard (`--app` and writable Dashboard modes), not the classic `--browse` or separate `--panes` interface. In Browse and Panes, F8 opens hex preview; Dashboard uses Shift+F8 for hex and F8 for dual panes. F10 is reserved for menus, including when configuring `--panes --keys SPEC`. An older custom pane map assigning F10 must be corrected before use. Terminal shortcuts may take priority over application shortcuts. Use the on-screen menus when this occurs. At the first row, Up opens or focuses the menu; use arrows and Enter to choose actions. Text prompts offer [Keys] or Up to open the on-screen keyboard.

See [release acceptance checks](tests/P0-ACCEPTANCE.md) for remaining validation gates.

## 🔤 Fonts and file icons

Terminal Tree renders its own icons and colors. Use any monospace terminal font for normal browsing; no external listing utility is needed.

For richer file-type glyphs, install a **Nerd Font Mono** from [Nerd Fonts](https://www.nerdfonts.com/font-downloads), for example JetBrainsMono Nerd Font Mono, CaskaydiaCove Nerd Font Mono or Hack Nerd Font Mono. Select that font in your terminal emulator settings, then press **F11** in Terminal Tree and select **Seti**. You can also start the source-installed preview with:

~~~bash
TT_ICON_STYLE=nerd "$HOME/terminal-tree-preview/terminal-tree" --app "$HOME"
~~~

| Profile | Recommended use |
| :--- | :--- |
| Unicode (default) | Normal monospace fonts with standard Unicode coverage |
| Seti / Nerd Font | Patched monospace fonts with file-type glyphs |
| ASCII | Maximum compatibility when glyphs are unavailable |

Unicode is the default; ASCII is the fallback for missing glyphs or limited terminals. Fonts are optional, user-installed and not bundled. Font family and point size are controlled by the emulator, not Terminal Tree. See [icon notices](ICON-NOTICES.md) for licensing.

<a id="add-ons"></a>

## 🧩 Add-ons

Add-ons are optional. Terminal Tree works without them and does not install external software automatically.

| Add-on | What it does |
| :--- | :--- |
| 7-Zip | Inspect archive contents |
| Git | Status, diffs, history, staging, local commits and branches |
| Visual Preview | Display PNG, JPEG, WebP, GIF, BMP and PDF |
| X11 Overlay | High-resolution visual previews in GNOME Terminal on X11 |

Install the external companion packages on Ubuntu or Linux Mint:

~~~bash
sudo apt install 7zip git
~~~

Older distributions may provide `p7zip-full` instead of `7zip`. Package availability varies.

Open **Add-ons**, enable the integrations you want, then use **Tools** or Ctrl+P. Use Alt+Z to inspect the selected archive without extracting it. For Git, open **Git** or press Alt+G in a trusted repository. The local Git manager does not provide remote push/pull or branch switching.

### Image and PDF previews (experimental)

Install the distribution `bubblewrap` package and the [Visual Preview helper](visual-preview/README.md) from source into your own home directory (no sudo for the helper), then enable **Visual Preview** in Add-ons. The decoder requires a functioning sandbox and refuses rendering if isolation fails. Select an image or PDF; scroll to turn PDF pages and use Alt+V to expand.

For GNOME Terminal on X11, the optional [X11 Overlay helper](x11-overlay/README.md) provides higher-resolution previews.

Both helpers have separate install, update and uninstall instructions. They are experimental, source-only and not bundled with either download. Existing system-wide installations remain supported.

See [companion tools](OPTIONAL-TOOLS.md) for external program setup.

<a id="help-and-troubleshooting"></a>

## 🛠️ Help and troubleshooting

| Problem | What to try |
| :--- | :--- |
| Image shows as text or blocks | Install and enable Visual Preview; check graphics backend |
| Icons are missing | Select a Nerd Font Mono in your terminal and Seti in Settings → Icons, or switch to Unicode / ASCII |
| Panels are hidden | Enlarge the terminal, or check Settings → Display |
| Copy or rename is unavailable | Open an explicitly scoped workspace |
| Settings are not saved | Settings → Save application preferences |
| A file operation was interrupted | Preserve the journal and all copies; inspect before recovery |

Run the executable with `--help` to see the commands available in your build. Terminal Tree never promises universal filesystem compatibility or substitutes for backups.

---

<div align="center">

[Releases](https://github.com/lipinle/Terminal-Tree/releases) · [License](LICENSE) · [Icon notices](ICON-NOTICES.md) · [Optional tool licenses](OPTIONAL-TOOLS.md)

MIT-licensed Terminal Tree. Optional external programs retain their own licenses.

</div>
