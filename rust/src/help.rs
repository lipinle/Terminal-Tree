//! In-app command reference. Keep this in sync with the actual event handlers.
use crate::ui_components::{dialog_palette, readable_ink, CellBand};
use crossterm::{
    cursor::MoveTo,
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind},
    queue,
    style::{Print, ResetColor},
    terminal::{self, Clear, ClearType},
};
use std::io::{self, Write};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

type Row = (&'static str, &'static str);
struct Topic {
    title: &'static str,
    rows: &'static [Row],
    requires_workspace: bool,
}
const TOPICS: &[Topic] = &[
    Topic {
        title: "Navigation",
        requires_workspace: false,
        rows: &[
            ("Up / Down", "Select the previous / next entry."),
            ("PgUp / PgDn", "Move by one visible page."),
            ("Home / End", "Select the first / last entry."),
            ("Left / Right", "Browse: parent / enter folder. Dashboard Tree: collapse / expand; Grid: move horizontally."),
            ("Enter", "Enter a folder or open a regular file where a desktop opener is supported. Linux uses xdg-open / gio; macOS uses open. An external application may edit the file."),
            ("[ / ]", "Go backward / forward in navigation history."),
            ("g", "Go to a path. Relative paths, absolute paths and ~/ are supported. Enter accepts; Esc cancels."),
            ("m / F4", "m opens My Computer in Browse or Dashboard. F4 also opens it except in a writable Dashboard, where F4 opens file actions. Discovery grants no write access."),
            ("q / Esc / Ctrl+C", "q exits; Esc first closes active modes. Ctrl+C exits Browse or read-only Dashboard, but copies in a writable Dashboard outside prompts."),
            ("F1 / ?", "Open this guide."),
            ("Ctrl+P", "Native Linux companion tools: 7-Zip archive inspection and explicitly trusted Git status. Install the corresponding system packages first."),
            ("Ctrl+Y / Terminal", "Dashboard (native Linux): open a tab in Kitty, Ghostty 1.4+, WezTerm, Ptyxis, Konsole or GNOME Terminal, or a window in Alacritty/COSMIC. Set TT_TERMINAL if detection is ambiguous. Kitty requires permitted local remote control."),
            ("Ctrl+Down (Bash)", "Source the installed integration.sh to bind Ctrl+Down to tt, opening the Dashboard in the current directory from Bash. Exit returns to the same shell; terminal shortcuts may intercept the key."),
            ("Shell navigation", "In tt_rust_nav, Enter on a folder exits to Bash in that folder. Right continues browsing. Esc, q or Ctrl+C cancels the selection."),
        ],
    },
    Topic {
        title: "View and search",
        requires_workspace: false,
        rows: &[
            ("h", "Toggle hidden entries."),
            ("s", "Cycle sort: Name, Size, Date, Type. Directories remain first."),
            ("f / F5", "Refresh from disk."),
            ("/", "Filter the current directory by name; type to update results. Backspace removes text, Enter accepts, Esc restores the previous filter. Not recursive."),
            ("F7", "Filter by entry type: All, Directories, non-directory non-links, or symbolic links."),
            ("i", "Properties: path, mode, size, owner, modification time, inode and links."),
            ("p / F3", "Preview a regular non-link file (native build); up to 64 KiB. NUL bytes in the first 64 KiB trigger hexadecimal preview."),
            ("F8 / Shift+F8", "Force hex preview: F8 in Browse; Shift+F8 in Dashboard (native Linux). Plain F8 in Dashboard toggles dual panes."),
            ("Menus", "Up at the first file row or F10 opens/focuses the menu. Up / Down and Enter select; Esc returns. Mouse users can click the Menu and visible rows."),
            ("App zoom", "Dashboard single-pane only: Alt+= / Alt+- or View menu Zoom in/out; Ctrl+wheel also works."),
            ("Read-only pages", "Up / Down, PgUp / PgDn, Home / End; Enter, q or Esc closes properties, preview and recovery."),
        ],
    },
    Topic {
        title: "Mouse navigation",
        requires_workspace: false,
        rows: &[
            ("Wheel up / down", "Move selection up / down."),
            ("Left click", "Select an entry; enter it if it is a folder."),
            ("Right click", "Select an entry without entering (Browse); open context menu (App)."),
            ("[Keys]", "Open the shared mouse keyboard in supported text fields. Apply edits the text; use the parent dialog to submit. Cancel preserves the original."),
        ],
    },
    Topic {
        title: "Marks, actions and saved settings",
        requires_workspace: true,
        rows: &[
            ("S", "Save hidden, sort and type preferences for the current Rust workspace/personal journal. The name query is not saved."),
            ("Ctrl + left click", "Toggle a mark on the clicked item (workspace/personal)."),
            ("Shift + right click", "Open actions for the clicked selection (workspace/personal). Some terminals intercept modifier clicks; use F6 or Space instead."),
            ("Space", "Toggle a mark on the selected item."),
            ("a / A", "Mark all visible entries / clear all marks."),
            ("F6", "Open the actions menu (workspace/personal); selecting an action still uses the normal safety checks."),
            ("Marks", "Up to 1,000 items. Marked items take precedence over the cursor for batch actions. Directory changes clear marks; hidden, missing or changed marks are refused. Use A to clear them before renaming."),
        ],
    },
    Topic {
        title: "Copy, move and create",
        requires_workspace: true,
        rows: &[
            ("c", "Copy selection or marks into the reviewed clipboard. Ctrl+C is a Dashboard alias."),
            ("x", "Cut selection or marks into the reviewed clipboard. Ctrl+X is a Dashboard alias. No move happens yet."),
            ("v", "Paste into the current directory. Ctrl+V is a Dashboard alias. Review paths and type yes."),
            ("r / F2", "Rename one item; clear marks first. Enter a new name, review and type yes."),
            ("N / Actions: Bulk rename", "Mark items, choose Bulk rename in F6, enter literal search and replacement, review every pair and type yes. Stops on first failure."),
            ("V / Actions: Keep both", "For one clipboard item, choose Paste one item (keep both) in F6. Review the suggested unoccupied name and type yes. Never overwrites."),
            ("n", "Create a directory: enter one name, review and type yes."),
            ("t", "Create an empty file: enter one name, review and type yes."),
            ("E / Actions: Extract archive", "Select one supported USTAR or gzip-compressed USTAR archive, review the layout, enter a new directory name and type yes. No overwrite or metadata restoration."),
            ("u", "Undo the most recent eligible move/rename in this session. Ctrl+Z is a Dashboard alias. Review and type yes; changed results or occupied destinations are refused."),
            ("Example: copy", "Select a file (or mark several), press c, navigate to the target, press v, review paths, then type yes."),
            ("Example: move", "Use x instead of c. Normal paste refuses cross-filesystem moves. Existing destinations are never overwritten."),
            ("M / Actions: cross-device move", "Cut one regular file, navigate to an approved target device, choose Move one file across devices in F6, choose strict or explicit time rounding, review and type the requested word. The verified copy is published first; the original is retained privately, not deleted. Record the displayed retention path. No automatic cleanup."),
            ("Clipboard", "Copy/cut replaces the old clipboard and clears marks after successful review. A successful move or failed transfer clears the clipboard."),
            ("Batch", "Each item commits separately. A failure stops the batch; already committed items remain. No automatic rollback."),
        ],
    },
    Topic {
        title: "Trash and permanent deletion",
        requires_workspace: true,
        rows: &[
            ("d / Delete", "Move selected or marked items to Trash. Review and type yes."),
            ("R", "Restore selected or marked top-level Trash items to their original locations. Review and type yes."),
            ("D", "Permanently delete selected or marked top-level Trash items. Review and type DELETE exactly. Irreversible."),
            ("Example: restore", "Trash an item with d. Open the appropriate Trash/files directory using g (m / F4 may show home Trash). Select the item, press R, review and confirm."),
            ("Workspace Trash", "Native same-filesystem Trash under the workspace's supplied data directory. Private Trash/files and Trash/info are created on first use; never uses real home Trash."),
            ("Personal Trash", "Native home Trash must already exist with private permissions. Same-filesystem only."),
            ("Safety", "No fallback to permanent deletion if Trash fails. Restore refuses occupied destinations. A failed permanent deletion can be partial."),
        ],
    },
    Topic {
        title: "Review, recovery and safety",
        requires_workspace: true,
        rows: &[
            ("j", "Open the read-only pending journal. Inspect source, destination and staging/metadata; pending does not mean failed."),
            #[cfg(feature = "paranoid-preview")]
            ("O", "Select the existing published copy, enter the original absolute path and retained-move transaction ID from inspected evidence, then a new filename. Review and type recover. Requires matching current manifests; preserves both copies and original journal."),
            ("Review paths", "Up / Down scroll one line; PgUp / PgDn scroll a page. Enter advances to the end, then opens the confirmation prompt."),
            ("Confirmation", "Type yes (or round-time for opt-in timestamp rounding, DELETE for permanent deletion). Enter submits, Backspace edits, Esc / Ctrl+C cancels. Anything other than the required word declines the operation."),
            ("During worker", "Esc / Ctrl+C requests cancellation. It may wait for a safe checkpoint. Once commit begins, the current item must finish safely."),
            ("After interruption", "On opening a writable workspace, pending journal entries are displayed. Inspect j and actual paths before retrying. No automatic replay, deletion or rollback."),
            ("Undo limits", "Undo is session-local and only for eligible moves/renames, not permanent deletion."),
            ("Write scope", "Writes require an explicit workspace or personal mode and approval by the safety policy. Root, protected paths and unapproved mounts are refused."),
            ("Backups", "A journal is not a backup. Keep independent copies of important files; never run as root."),
        ],
    },
    Topic {
        title: "Modes and shell commands",
        requires_workspace: false,
        rows: &[
            ("Read-only", "--browse PATH; navigator writes and settings save are disabled. External file opening can still modify files."),
            ("Workspace", "--workspace ROOT JOURNAL DATA; private owned workspace, separate private journal and private data directory inside the workspace."),
            ("Personal", "--personal JOURNAL [EXTRA_MOUNT ...]; explicit approved roots, existing private journal, real account HOME."),
            ("Fonts / F11", "Use a monospace terminal font. Nerd Font Mono (for example JetBrainsMono Nerd Font Mono) enables Seti icons; Unicode and ASCII are fallbacks."),
            ("tt_rust_list", "List a directory from Bash after sourcing preview integration.sh."),
            ("tt_rust_ls", "Compact system ls grid with color. For file-type icons, use the native navigator and a compatible Nerd Font Mono."),
            ("tt_rust_nav", "Browse from the current directory, then select a directory to return to Bash."),
            ("tt_rust_workspace", "Launch the scoped workspace with ROOT JOURNAL DATA."),
            ("tt_rust_personal", "Launch personal mode with JOURNAL and optional approved mount roots."),
            ("Preview install", "Rust preview is separate from Python; it does not replace existing Bash integration."),
        ],
    },
];

const DASHBOARD_TOPIC: Topic = Topic {
    title: "Dashboard shortcuts",
    requires_workspace: false,
    rows: &[
        ("1 / 2 / 3", "Grid / List / Tree. Ctrl+1 / Ctrl+2 / Ctrl+3 also work if delivered by the terminal."),
        ("0", "Reset application layout."),
        ("Ctrl+T / Ctrl+W", "Open / close a file manager tab."),
        ("Ctrl+Tab / Ctrl+Shift+Tab", "Next / previous file manager tab."),
        ("Ctrl+L / Ctrl+F", "Go to path / filter current directory."),
        ("Alt+Left / Alt+Right", "Back / forward in navigation history."),
        ("F8 / Tab", "Toggle dual panes / switch pane or sidebar."),
        ("F9", "Toggle live preview; exits dual-pane mode to show preview."),
        ("Alt+P", "Cycle Auto / Info / Hex when the live preview panel is visible."),
        ("Shift+F10", "Context menu."),
        ("Ctrl+O / Ctrl+R", "Choose focus panel / resize panels."),
        ("Ctrl+K / Ctrl+,", "Command palette / Settings Center."),
        ("F11 / Shift+F11", "Icon style / Add-ons."),
        ("b / B", "Bookmark current directory / open bookmarks."),
        #[cfg(feature = "native-ops")]
        ("Alt+G / Alt+Z", "Git manager / read-only 7-Zip archive inspection."),
        #[cfg(feature = "native-ops")]
        ("Alt+V", "Expand supported image/PDF with Visual Preview enabled."),
        ("Terminal shortcuts", "Your emulator may intercept keys. Use the on-screen menus instead. Ctrl+Down launches from Bash, not inside the Dashboard."),
        ("Navigation settings", "Swap the nine navigation keys in Settings. This guide lists defaults."),
    ],
};

// Unicode-width wrapping with hard breaks for long words; never drop characters.
pub(crate) fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut out = Vec::new();
    let mut line = String::new();
    let mut used = 0;
    for word in text.split_whitespace() {
        let n = word.width();
        if !line.is_empty() && used + 1 + n > width {
            out.push(std::mem::take(&mut line));
            used = 0;
        }
        if !line.is_empty() {
            line.push(' ');
            used += 1;
        }
        for c in word.chars() {
            let n = c.width().unwrap_or(0);
            if used + n > width && !line.is_empty() {
                out.push(std::mem::take(&mut line));
                used = 0;
            }
            line.push(c);
            used += n;
        }
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}
fn layout(rows: &[Row], width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for &(key, description) in rows {
        if width >= 56 && key.width() <= 23 {
            let indent = 25;
            for (i, line) in wrap(description, width - indent).into_iter().enumerate() {
                if i == 0 {
                    lines.push(format!("{key:<23}  {line}"));
                } else {
                    lines.push(format!("{:indent$}{line}", ""));
                }
            }
        } else {
            lines.extend(wrap(key, width));
            let indent = if width >= 12 { 2 } else { 0 };
            lines.extend(
                wrap(description, width.saturating_sub(indent))
                    .into_iter()
                    .map(|s| format!("{:indent$}{s}", "")),
            );
            lines.push(String::new());
        }
    }
    lines
}
fn topic(t: &Topic) -> io::Result<()> {
    let mut top = 0usize;
    loop {
        let (w, h) = terminal::size()?;
        let width = usize::from(w).saturating_sub(1).max(1);
        let lines = layout(t.rows, width);
        let cap = usize::from(h).saturating_sub(3).max(1);
        top = top.min(lines.len().saturating_sub(cap));
        let mut out = io::stdout().lock();
        queue!(
            out,
            MoveTo(0, 0),
            Clear(ClearType::All),
            ResetColor
        )?;
        let (foreground, panel, selection, _) = dialog_palette();
        CellBand {
            x: 0,
            y: 0,
            width: w.saturating_sub(1),
        }
        .paint(
            &mut out,
            t.title,
            readable_ink(foreground, selection),
            selection,
        )?;
        queue!(out, ResetColor)?;
        if h >= 4 {
            for (i, line) in lines.iter().skip(top).take(cap).enumerate() {
                queue!(
                    out,
                    MoveTo(0, (i + 1) as u16),
                    Print(super::clip(line, width))
                )?;
            }
            CellBand {
                x: 0,
                y: h - 2,
                width: w.saturating_sub(1),
            }
            .paint(
                &mut out,
                &format!(
                    "Lines {}-{}/{}",
                    top + 1,
                    (top + cap).min(lines.len()),
                    lines.len()
                ),
                readable_ink(foreground, panel),
                panel,
            )?;
            CellBand {
                x: 0,
                y: h - 1,
                width: w.saturating_sub(1),
            }
            .paint(
                &mut out,
                "[Back] [Up] [Down] | Scroll / PgUp PgDn | Esc back",
                readable_ink(foreground, selection),
                selection,
            )?;
            queue!(out, ResetColor)?;
        } else if h >= 2 {
            queue!(
                out,
                MoveTo(0, h - 1),
                Print(super::clip("[Back] | Esc back", width))
            )?;
        }
        out.flush()?;
        drop(out);
        let event = event::read()?;
        if matches!(event, Event::Mouse(_)) && terminal::size()? != (w, h) {
            continue;
        }
        match event {
            Event::Key(k) if matches!(k.kind, KeyEventKind::Press | KeyEventKind::Repeat) => {
                if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') {
                    return Ok(());
                }
                match k.code {
                    KeyCode::Esc
                    | KeyCode::Char('q')
                    | KeyCode::Enter
                    | KeyCode::Left
                    | KeyCode::F(1) => return Ok(()),
                    KeyCode::Up => top = top.saturating_sub(1),
                    KeyCode::Down => top = top.saturating_add(1),
                    KeyCode::PageUp => top = top.saturating_sub(cap),
                    KeyCode::PageDown => top = top.saturating_add(cap),
                    KeyCode::Home => top = 0,
                    KeyCode::End => top = lines.len(),
                    _ => (),
                }
            }
            Event::Mouse(m) => match m.kind {
                MouseEventKind::ScrollUp => top = top.saturating_sub(1),
                MouseEventKind::ScrollDown => top = top.saturating_add(1),
                MouseEventKind::Down(MouseButton::Left)
                    if h >= 2 && m.row == h - 1 && crate::dialog_controls::plain_click(&m) =>
                {
                    let footer = if h >= 4 {
                        "[Back] [Up] [Down] | Scroll / PgUp PgDn | Esc back"
                    } else {
                        "[Back] | Esc back"
                    };
                    if crate::dialog_controls::hit(width, m.column, footer, "[Back]") {
                        return Ok(());
                    }
                    if crate::dialog_controls::hit(width, m.column, footer, "[Up]") {
                        top = top.saturating_sub(cap);
                    } else if crate::dialog_controls::hit(width, m.column, footer, "[Down]") {
                        top = top.saturating_add(cap);
                    }
                }
                _ => (),
            },
            _ => (),
        }
    }
}
pub fn show(
    writable: bool,
    personal: bool,
    return_on_enter: bool,
    application: bool,
) -> io::Result<()> {
    let mode = if personal {
        "personal"
    } else if writable {
        "workspace"
    } else if return_on_enter {
        "shell navigation"
    } else {
        "read-only"
    };
    let title = format!("Terminal Tree help | {mode}");
    let mut topics: Vec<_> = TOPICS
        .iter()
        .filter(|topic| writable || !topic.requires_workspace)
        .collect();
    if application {
        topics.push(&DASHBOARD_TOPIC);
    }
    let labels: Vec<_> = topics
        .iter()
        .enumerate()
        .map(|(i, t)| format!("{}. {}", i + 1, t.title))
        .collect();
    loop {
        let Some(i) = super::choose(&title, &labels)? else {
            return Ok(());
        };
        topic(topics[i])?;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layouts_keep_text_visible_at_small_and_large_widths() {
        for width in [16, 24, 40, 56, 80, 120] {
            for t in TOPICS.iter().chain(std::iter::once(&DASHBOARD_TOPIC)) {
                let lines = layout(t.rows, width);
                assert!(lines.iter().all(|l| l.width() <= width));
                assert!(!lines.is_empty());
                let actual = lines
                    .join(" ")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join("");
                let expected = t
                    .rows
                    .iter()
                    .flat_map(|(k, d)| [k, d])
                    .flat_map(|s| s.split_whitespace())
                    .collect::<Vec<_>>()
                    .join("");
                assert_eq!(actual, expected);
            }
        }
    }
    #[test]
    fn every_command_group_exists() {
        let keys: Vec<_> = TOPICS
            .iter()
            .flat_map(|t| t.rows.iter().map(|r| r.0))
            .collect();
        for key in [
            "F1 / ?",
            "m / F4",
            "F6",
            "F7",
            "Space",
            "a / A",
            "c",
            "x",
            "v",
            "r / F2",
            "n",
            "t",
            "u",
            "d / Delete",
            "R",
            "D",
            "j",
            "S",
            "Ctrl + left click",
            "Shift + right click",
        ] {
            assert!(keys.contains(&key), "missing {key}");
        }
    }
}
