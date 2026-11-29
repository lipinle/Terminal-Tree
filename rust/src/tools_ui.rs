//! Companion tools menu shared by the single and dual navigators.
use crossterm::style::Color;
use std::{fs, io, path::Path};
use terminal_tree::external_tools::{self, Tool};

pub fn show(directory: &Path, selected: Option<&Path>) -> io::Result<()> {
    show_filtered(directory, selected, [true; 3], &mut None, false)
}

pub fn show_filtered(
    directory: &Path,
    selected: Option<&Path>,
    enabled: [bool; 3],
    last: &mut Option<String>,
    eza_icons: bool,
) -> io::Result<()> {
    let entries = [
        (Tool::Eza, "detailed directory listing"),
        (Tool::SevenZip, "inspect selected archive (read-only)"),
        (Tool::Git, "status of trusted repository"),
    ];
    let mut labels: Vec<_> = entries
        .iter()
        .enumerate()
        .map(|(i, (tool, description))| {
            let status = if !enabled[i] {
                "disabled in application settings"
            } else if tool.installed() {
                "available"
            } else {
                "optional; not installed"
            };
            format!("{}: {description} [{status}]", tool.label())
        })
        .collect();
    labels.push("Check installed tools / installation help".into());
    if selected.is_none() {
        labels[1].push_str(" — select an archive first");
    }
    let Some(choice) = super::choose_menu("Tools | Esc cancel", &labels)? else {
        return Ok(());
    };
    let Some((tool, _)) = entries.get(choice) else {
        return installation_help();
    };
    show_tool(*tool, directory, selected, enabled, last, eza_icons)
}

/// Direct actions and the companion chooser share exactly the same policy.
pub fn show_tool(
    tool: Tool,
    directory: &Path,
    selected: Option<&Path>,
    enabled: [bool; 3],
    last: &mut Option<String>,
    eza_icons: bool,
) -> io::Result<()> {
    let choice = match tool {
        Tool::Eza => 0,
        Tool::SevenZip => 1,
        Tool::Git => 2,
    };
    if !enabled[choice] {
        return super::page(
            "Companion disabled",
            &[format!(
                "{} is disabled. Enable it in Add-ons.",
                tool.label()
            )],
        );
    }
    if !tool.installed() {
        return installation_help();
    }
    if matches!(tool, Tool::SevenZip)
        && !selected.is_some_and(|path| fs::symlink_metadata(path).is_ok_and(|m| m.is_file()))
    {
        return super::page(
            "7-Zip: select an archive",
            &["Select a regular, non-link archive file, then use Tools / 7-Zip.".into()],
        );
    }
    if matches!(tool, Tool::Git) {
        let labels = vec![
            "Cancel".into(),
            "I trust this repository; run Git status".into(),
        ];
        if super::choose(
            "Git local configuration may run helpers; trusted projects only",
            &labels,
        )? != Some(1)
        {
            return Ok(());
        }
    }
    use crossterm::{
        cursor::MoveTo,
        execute,
        style::Print,
        terminal::{Clear, ClearType},
    };
    let name = tool.label();
    execute!(
        std::io::stdout(),
        MoveTo(0, 0),
        Clear(ClearType::All),
        Print(format!("Running {name} (foreground)"))
    )?;
    let result = match tool {
        Tool::Eza => external_tools::eza_listing(directory, eza_icons)
            .map(|lines| ("eza directory listing", lines)),
        Tool::SevenZip => selected
            .ok_or_else(|| io::Error::other("select an archive"))
            .and_then(|path| external_tools::archive_listing(path, false))
            .map(|lines| ("7-Zip archive information (read-only)", lines)),
        Tool::Git => external_tools::git_status(directory).map(|lines| ("Git status", lines)),
    };
    match result {
        Ok((title, lines)) => {
            *last = Some(format!("{name}: completed"));
            if matches!(tool, Tool::Eza) {
                super::page_with_style(title, &lines, false, eza_row_color).map(|_| ())
            } else {
                super::page(title, &lines)
            }
        }
        Err(error) => {
            *last = Some(format!("{name}: failed"));
            super::page(
                "Companion failed",
                &[
                    format!("{name}: {error}"),
                    "No file operation was requested.".into(),
                ],
            )
        }
    }
}

// Only native color constants are emitted. Companion data stays escaped text.
fn eza_row_color(line: &str) -> Option<Color> {
    match line.as_bytes().first() {
        Some(b'd') => Some(Color::Blue),
        Some(b'l') => Some(Color::Cyan),
        Some(b'-' | b'.')
            if line
                .as_bytes()
                .get(1..10)
                .is_some_and(|mode| mode.contains(&b'x')) =>
        {
            Some(Color::Green)
        }
        _ => None,
    }
}

fn installation_help() -> io::Result<()> {
    let mut lines = external_tools::availability();
    lines.extend([
        String::new(),
        "All companions are optional and independently installed.".into(),
        "Linux Mint / Ubuntu (package availability varies):".into(),
        "  sudo apt install eza 7zip git".into(),
        "  Older distributions may provide p7zip-full instead of 7zip.".into(),
        "Terminal Tree never installs or updates these programs automatically.".into(),
        "Native browsing and file operations work without them.".into(),
        "See OPTIONAL-TOOLS.md in the source repository for licenses.".into(),
    ]);
    super::page("Companion tools and installation", &lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_colors_use_only_native_palette() {
        assert_eq!(eza_row_color("drwxr-xr-x folder"), Some(Color::Blue));
        assert_eq!(eza_row_color("lrwxrwxrwx link"), Some(Color::Cyan));
        assert_eq!(eza_row_color("-rwxr-xr-x program"), Some(Color::Green));
        assert_eq!(eza_row_color(".rwxr-xr-x program"), Some(Color::Green));
        assert_eq!(eza_row_color("-rw-r--r-- text"), None);
        assert_eq!(eza_row_color("\x1b[31m"), None);
    }
}
