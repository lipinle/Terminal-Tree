# Terminal Tree Icons (experimental)

Builds a small local icon font from selected Fluent UI System Icons outlines. Microsoft MIT license. Pinned upstream commit: a3de63245b4fa49c30e20d9838593a105affe774. No runtime Rust dependency or renderer protocol changes.

On Linux Mint install prerequisites with `sudo apt install python3-fonttools fontconfig curl`, then run `bash tools/fluent-icons/install.sh --download`. For offline builds, pass a directory containing both upstream TTF and JSON pairs and LICENSE from the pinned commit instead. The script creates a dedicated user font directory, does not edit terminal profiles, and refuses overwrites. It is not run automatically by the preview installer.

Ghostty config: `font-codepoint-map = U+E100-U+E136=Terminal Tree Icons`. Kitty config: `symbol_map U+E100-U+E136 Terminal Tree Icons`. Restart the terminal. Check `printf '\uE101 \uE108 \uE12A \uE136\n'` then launch with `TT_FLUENT_FONT_READY=1 TT_ICON_STYLE=fluent terminal-tree`. After confirming the terminal mapping, users may export TT_FLUENT_FONT_READY=1 in the relevant terminal profile to select Fluent by default for new settings. Existing saved explicit styles are preserved; TT_ICON_STYLE=fluent overrides them. Without readiness, the program uses Unicode. Unicode mode retains RGB grid support; Nerd and Fluent use text glyphs. Font mapping does not guarantee that another terminal supports this font.

To remove, run `bash tools/fluent-icons/install.sh --uninstall` and remove the mapping and readiness variable you added. The script removes only the verified owned font files.

The catalog uses Filled file icons and a Regular navigation focus chevron. Fluent does not supply Rust/Kotlin/Python brand logos; those file types use code glyphs and colors. Select Nerd mode for language-specific logos. Paged Grid from Mint's local patch is not part of this branch yet.
