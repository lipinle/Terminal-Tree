# File icon interoperability

Terminal Tree's independently authored file classification, colors and icon selection are MIT-licensed. Unicode mode uses standard text characters, not extracted glyph images. ASCII mode uses ordinary text.

Seti mode emits font code points for compatibility with a user-installed Nerd Font. Download fonts from https://www.nerdfonts.com/font-downloads and configure them in your terminal emulator. References:
- Seti UI, Jesse Weed, MIT: https://github.com/jesseweed/seti-ui/blob/master/LICENSE.md
- Nerd Fonts glyph names/code points: https://github.com/ryanoasis/nerd-fonts/blob/master/glyphnames.json
- Nerd Fonts licensing audit: https://github.com/ryanoasis/nerd-fonts/blob/master/license-audit.md

No Seti SVGs, font files, or other third-party icon artwork are copied into or distributed with Terminal Tree. The user's installed font supplies the shapes and retains its own license. Font and trademark rights are not granted by Terminal Tree. The built-in mapping functions without any external executable. A Nerd Font Mono such as JetBrainsMono Nerd Font Mono is recommended for Seti mode; Unicode and ASCII do not require a patched font.

## Fluent icon mode

The optional Terminal Tree Icons font is generated locally by tools/fluent-icons/build.py from Microsoft Fluent UI System Icons (MIT), pinned to commit a3de63245b4fa49c30e20d9838593a105affe774. The catalog maps selected 24px Filled and Regular outlines to U+E100–U+E136. See tools/fluent-icons/README.md for generation, installation, terminal mapping, and removal. No font binary is embedded in the Rust executable. The Nerd mode is retained for programming-language logos; Fluent uses generic code glyphs where Fluent does not provide logos.
