//! Command registry and searchable command palette.
use super::{menus::MENUS, State};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use std::io;

impl State {
    pub(super) fn commands(
        &self,
        category: usize,
        writable: bool,
    ) -> Vec<(&'static str, KeyCode, KeyModifiers)> {
        let plain = KeyModifiers::NONE;
        let mut commands = match category {
            0 => vec![
                (
                    "New tab (Ctrl+T)",
                    KeyCode::Char('t'),
                    KeyModifiers::CONTROL,
                ),
                (
                    "Close tab (Ctrl+W)",
                    KeyCode::Char('w'),
                    KeyModifiers::CONTROL,
                ),
                ("Next tab (Ctrl+Tab)", KeyCode::Tab, KeyModifiers::CONTROL),
                (
                    "Previous tab (Ctrl+Shift+Tab)",
                    KeyCode::BackTab,
                    KeyModifiers::CONTROL | KeyModifiers::SHIFT,
                ),
                ("Open", KeyCode::Enter, plain),
                ("Close application (q)", KeyCode::Char('q'), plain),
                ("Properties", KeyCode::Char('i'), plain),
                (
                    "Context menu (Shift+F10)",
                    KeyCode::F(10),
                    KeyModifiers::SHIFT,
                ),
            ],
            1 if writable => vec![
                ("Copy (Ctrl+C)", KeyCode::Char('c'), plain),
                ("Cut (Ctrl+X)", KeyCode::Char('x'), plain),
                ("Paste (Ctrl+V)", KeyCode::Char('v'), plain),
                ("View clipboard", KeyCode::F(12), plain),
                ("Rename", KeyCode::F(2), plain),
                ("New folder", KeyCode::Char('n'), plain),
                ("New file", KeyCode::Char('t'), plain),
                ("Trash", KeyCode::Delete, plain),
                ("Undo (u)", KeyCode::Char('u'), plain),
                ("Restore from Trash (R)", KeyCode::Char('R'), plain),
                ("Select / deselect (Space)", KeyCode::Char(' '), plain),
                ("Select all (a)", KeyCode::Char('a'), plain),
                ("Clear marks (A)", KeyCode::Char('A'), plain),
                ("Permanent delete (D)", KeyCode::Char('D'), plain),
                ("Save workspace view (S)", KeyCode::Char('S'), plain),
                ("Extract archive (E)", KeyCode::Char('E'), plain),
                ("Retained cross-device move (M)", KeyCode::Char('M'), plain),
                ("Bulk rename (N)", KeyCode::Char('N'), plain),
                ("Paste one item, keep both (V)", KeyCode::Char('V'), plain),
            ],
            1 => vec![(
                "Select a scoped workspace to enable file operations",
                KeyCode::Null,
                plain,
            )],
            2 => vec![
                (
                    "Cycle preview mode (Alt+P)",
                    KeyCode::Char('p'),
                    KeyModifiers::ALT,
                ),
                ("Tree view (3)", KeyCode::Char('3'), plain),
                ("Grid view (1)", KeyCode::Char('1'), plain),
                ("List view (2)", KeyCode::Char('2'), plain),
                ("Reset layout (0)", KeyCode::Char('0'), plain),
                ("Toggle dual pane (F8)", KeyCode::F(8), plain),
                ("Toggle live preview", KeyCode::F(9), plain),
                ("Open preview", KeyCode::F(3), plain),
                ("Hidden files", KeyCode::Char('h'), plain),
                ("Sort", KeyCode::Char('s'), plain),
                ("Refresh", KeyCode::F(5), plain),
                ("Filter by name (/)", KeyCode::Char('/'), plain),
                ("Filter entry type (F7)", KeyCode::F(7), plain),
                ("Icon style (F11)", KeyCode::F(11), plain),
                (
                    "Resize panels (Ctrl+R)",
                    KeyCode::Char('r'),
                    KeyModifiers::CONTROL,
                ),
            ],
            3 => vec![
                ("Parent (Backspace)", KeyCode::Backspace, plain),
                ("Back", KeyCode::Char('['), plain),
                ("Forward", KeyCode::Char(']'), plain),
                ("Locations (m)", KeyCode::Char('m'), plain),
                ("Switch pane / sidebar (Tab)", KeyCode::Tab, plain),
                (
                    "Focus panel (Ctrl+O)",
                    KeyCode::Char('o'),
                    KeyModifiers::CONTROL,
                ),
                ("Bookmark current directory", KeyCode::Char('b'), plain),
                ("Bookmarks", KeyCode::Char('B'), plain),
            ],
            4 => vec![
                ("Companion tools", KeyCode::Char('p'), KeyModifiers::CONTROL),
                ("Git Manager (Alt+G)", KeyCode::Char('g'), KeyModifiers::ALT),
                ("Help", KeyCode::F(1), plain),
                (
                    "Command Palette (Ctrl+K)",
                    KeyCode::Char('k'),
                    KeyModifiers::CONTROL,
                ),
            ],
            5 => vec![("Settings Center", KeyCode::Char(','), KeyModifiers::CONTROL)],
            _ => vec![("Manage integrations", KeyCode::F(11), KeyModifiers::SHIFT)],
        };
        if category == 2 && cfg!(feature = "native-ops") {
            commands.push((
                "Toggle terminal panel (Alt+H)",
                KeyCode::Char('h'),
                KeyModifiers::ALT,
            ));
            commands.push((
                "Terminal controls (Alt+M)",
                KeyCode::Char('m'),
                KeyModifiers::ALT,
            ));
            commands.push((
                "Focus terminal (Alt+T)",
                KeyCode::Char('t'),
                KeyModifiers::ALT,
            ));
            commands.push((
                "Expand visual preview (Alt+V)",
                KeyCode::Char('v'),
                KeyModifiers::ALT,
            ));
            commands.push((
                "Start or close interactive shell (Alt+S)",
                KeyCode::Char('s'),
                KeyModifiers::ALT,
            ));
            commands.push(("Hex preview (Shift+F8)", KeyCode::F(8), KeyModifiers::SHIFT));
        }
        if category == 2 && !self.dual {
            commands.extend([
                ("Zoom in (Alt+=)", KeyCode::Char('='), KeyModifiers::ALT),
                ("Zoom out (Alt+-)", KeyCode::Char('-'), KeyModifiers::ALT),
            ]);
        }
        if category == 3 {
            commands.insert(
                0,
                (
                    "Go to path (Ctrl+L)",
                    KeyCode::Char('l'),
                    KeyModifiers::CONTROL,
                ),
            );
        }
        if cfg!(feature = "paranoid-preview") && category == 1 && writable {
            commands.push(("Recover retained copy (O)", KeyCode::Char('O'), plain));
        }
        if category == 4 && cfg!(feature = "native-ops") {
            commands.extend([
                (
                    "eza: detailed listing (Alt+E)",
                    KeyCode::Char('e'),
                    KeyModifiers::ALT,
                ),
                (
                    "7-Zip: inspect archive (Alt+Z)",
                    KeyCode::Char('z'),
                    KeyModifiers::ALT,
                ),
            ]);
        }
        if category == 4 && writable {
            commands.push(("File actions (F6)", KeyCode::F(6), plain));
            commands.push(("Recovery", KeyCode::Char('j'), plain));
        }

        if !cfg!(feature = "native-ops") {
            commands.retain(|(_, key, mods)| {
                *key != KeyCode::F(3)
                    && !(*mods == KeyModifiers::CONTROL && *key == KeyCode::Char('p'))
                    && !(*mods == KeyModifiers::ALT && *key == KeyCode::Char('g'))
            });
        }
        commands.retain(|(_, key, _)| *key != KeyCode::Null);
        // Keep a readable explanation in the Edit menu when writes are disabled.
        if commands.is_empty() {
            commands.push((
                "Select a scoped workspace to enable file operations",
                KeyCode::Null,
                plain,
            ));
        }
        commands
    }

    pub(super) fn palette(&self, writable: bool) -> io::Result<Option<Event>> {
        let mut actions = Vec::new();
        let mut labels = Vec::new();
        for (category, (name, _)) in MENUS.iter().enumerate() {
            for (label, key, mods) in self.commands(category, writable) {
                if key == KeyCode::Null
                    || (key == KeyCode::Char('k') && mods == KeyModifiers::CONTROL)
                {
                    continue;
                }
                labels.push(format!("{name} / {label}"));
                actions.push(Event::Key(KeyEvent::new(key, mods)));
            }
        }
        Ok(crate::command_palette::choose(&labels)?.map(|i| actions.remove(i)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_registry_has_unique_bindings_and_scoped_writes() {
        let state = State::new(None);
        for writable in [false, true] {
            let mut bindings = Vec::new();
            for category in 0..MENUS.len() {
                let commands = state.commands(category, writable);
                assert!(!commands.is_empty());
                for (label, key, mods) in commands {
                    assert!(!label.is_empty());
                    if key == KeyCode::Null {
                        assert!(!writable);
                        continue;
                    }
                    assert!(!bindings.contains(&(key, mods)), "duplicate: {label}");
                    bindings.push((key, mods));
                }
            }
            for key in [
                KeyCode::Delete,
                KeyCode::F(2),
                KeyCode::Char('R'),
                KeyCode::Char('D'),
                KeyCode::Char('S'),
                KeyCode::Char('E'),
                KeyCode::Char('M'),
                KeyCode::Char('N'),
                KeyCode::Char('V'),
            ] {
                assert_eq!(bindings.contains(&(key, KeyModifiers::NONE)), writable);
            }
            assert_eq!(
                bindings.contains(&(KeyCode::Char('O'), KeyModifiers::NONE)),
                writable && cfg!(feature = "paranoid-preview")
            );
            assert!(bindings.contains(&(KeyCode::Char('l'), KeyModifiers::CONTROL)));
            for key in ['e', 'z'] {
                assert_eq!(
                    bindings.contains(&(KeyCode::Char(key), KeyModifiers::ALT)),
                    cfg!(feature = "native-ops")
                );
            }
        }
    }
}
