# Independent UI integration work

This branch contains font-independent presentation improvements. It preserves file-operation authorization, navigation events, renderer protocols and stored preference formats. No external font or new runtime dependencies are required.

Implemented: contrast-aware RGB ink, shared dialog palette, adaptive toolbar with matching hit bounds, explicit active tabs and close targets, bounded sidebar heading and location marker, preview focus marker, safety-first status, dual-pane active header and full selection background, settings/help chrome, shared menu and context-menu rows, command palette, generic read-only pages, text prompts and review confirmation chrome, item-count progress bar and live modal palette synchronization.

Integration gates still open: actual Fluent font, local Mint Paged Grid, screenshot/PTY review at narrow and wide sizes, per-emulator validation, font-aware regular icon mapping, remaining body/theme consistency, dedicated context-menu layout and error-specific dialogs, accessibility and performance checks. Do not treat this branch as release-ready solely from compilation.
