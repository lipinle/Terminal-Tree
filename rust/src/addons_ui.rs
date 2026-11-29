//! Native companion settings; no installation or execution on selection.
use std::io;
use terminal_tree::external_tools::Tool;
const NAMES: [&str; 4] = ["eza", "7-Zip", "Git", "Visual Preview"];
const DESCRIPTIONS: [&str; 4] = [
    "Detailed directory listing",
    "Inspect archive contents",
    "Repository status and local Git manager",
    "Render image thumbnails and PDF pages",
];
const DETAILS: [&str; 4] = [
    "Alt+E: colored listing; Seti font enables eza icons; native view unchanged.",
    "Alt+Z: inspect selected archive in a table; no extraction.",
    "Explicit trust required. Local editing is separate from the file journal.",
    "Runs on selection when enabled. Separate Rust helper.",
];
pub fn show(prefs: &mut super::app_settings::Preferences, last: Option<&str>) -> io::Result<()> {
    let mut selected = 0;
    loop {
        let installed = [
            Tool::Eza.installed(),
            Tool::SevenZip.installed(),
            Tool::Git.installed(),
            terminal_tree::visual_preview::installed(),
        ];
        let enabled = [
            prefs.companions[0],
            prefs.companions[1],
            prefs.companions[2],
            prefs.visual_preview,
        ];
        let mut labels: Vec<_> = (0..4)
            .map(|i| {
                format!(
                    "{:<16} | {:<13} | {}",
                    NAMES[i],
                    if installed[i] {
                        "Installed"
                    } else {
                        "Not installed"
                    },
                    crate::settings_ui::status(enabled[i])
                )
            })
            .collect();
        labels.push("Installation help (H)".into());
        let descriptions: Vec<_> = (0..4)
            .map(|i| format!("{} — {}", DESCRIPTIONS[i], DETAILS[i]))
            .chain(std::iter::once(
                "Install optional tools separately. Nothing is installed automatically.".into(),
            ))
            .collect();
        let descriptions: Vec<_> = descriptions.iter().map(String::as_str).collect();
        let x11 = if !super::x11_overlay::installed() {
            "Not installed"
        } else if !super::x11_overlay::requested() {
            "Installed / start with TT_GRAPHICS=x11"
        } else if super::x11_overlay::supported() {
            "Installed / calibrated"
        } else {
            "Calibration unavailable / Unicode fallback"
        };
        let extra = [
            "Name | Installation | State".into(),
            format!("X11 Overlay: {x11}"),
            format!("Graphics: {}", super::native_graphics::backend().label()),
            format!("Last run: {}", last.unwrap_or("None")),
        ];
        let action = crate::settings_ui::choose_with_details(
            "Add-ons / Integrations",
            &labels,
            &descriptions,
            &mut selected,
            &extra,
            Some(4),
        )?;
        match action {
            None => return Ok(()),
            Some(i @ 0..=2) => prefs.companions[i] = !prefs.companions[i],
            Some(3) => prefs.visual_preview = !prefs.visual_preview,
            Some(4) => super::page("Add-on installation help", &[
                "eza / 7-Zip / Git: distribution packages.".into(),
                "sudo apt install eza 7zip git".into(),
                "Visual Preview: build separately; requires bubblewrap.".into(),
                "Linux Mint / Ubuntu: sudo apt install bubblewrap".into(),
                "cargo +stable build --release --manifest-path visual-preview/Cargo.toml".into(),
                "mkdir -p ~/.local/bin; install -m 700 visual-preview/target/release/tt-visual-preview ~/.local/bin/tt-visual-preview".into(),
                "Enable Visual Preview and select an image/PDF.".into(),
                "X11: cargo +stable build --release --manifest-path x11-overlay/Cargo.toml".into(),
                "install -m 700 x11-overlay/target/release/tt-x11-overlay ~/.local/bin/tt-x11-overlay".into(),
                "Open a dedicated GNOME Terminal on X11; start with TT_GRAPHICS=x11.".into(),
                "Graphics: auto (Kitty/Ghostty/WezTerm RGB), unicode, kitty, ghostty, wezterm, sixel, x11.".into(),
                "Sixel: expanded preview only. Use only on a compatible terminal.".into(),
                "No add-on is installed or updated automatically.".into(),
            ])?,
            _ => (),
        }
    }
}
