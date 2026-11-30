//! Desktop integration without a shell or a mandatory desktop environment.
use std::{
    io,
    path::Path,
    process::{Child, Command, Stdio},
};
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn spawn(program: &str, args: &[&str], path: &Path) -> io::Result<Child> {
    // Desktop open needs the session environment, unlike scoped GIO Trash.
    Command::new(program)
        .env("PATH", "/usr/bin:/bin")
        .args(args)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}
pub fn open_file(path: &Path) -> io::Result<Child> {
    if !path.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "absolute file path required",
        ));
    }
    #[cfg(target_os = "linux")]
    return match spawn("/usr/bin/xdg-open", &[], path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            match spawn("/usr/bin/gio", &["open", "--"], path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    "No desktop opener: install xdg-utils or GLib/GIO, or use file preview",
                )),
                other => other,
            }
        }
        other => other,
    };
    #[cfg(target_os = "macos")]
    return spawn("/usr/bin/open", &["--"], path);
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "External file opening is not implemented for this platform preview",
    ))
}
/// Terminal identity is not authorization. Never send control commands to a
/// multiplexer or remote SSH session, or enable emulator remote control.
#[cfg(feature = "native-ops")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DesktopTerminal {
    Kitty,
    Ghostty,
    WezTerm,
    Alacritty,
    Ptyxis,
    Cosmic,
    Konsole,
    Gnome,
}

#[cfg(feature = "native-ops")]
fn terminal_kind(term: &str, program: &str, kitty: bool) -> DesktopTerminal {
    if matches!(program, "cosmic-term" | "COSMIC Term") || term == "cosmic-term" {
        DesktopTerminal::Cosmic
    } else if program == "ptyxis" || program == "Ptyxis" {
        DesktopTerminal::Ptyxis
    } else if program == "konsole" || term == "konsole" {
        DesktopTerminal::Konsole
    } else if program == "Alacritty" || program == "alacritty" || term.starts_with("alacritty") {
        DesktopTerminal::Alacritty
    } else if term == "xterm-ghostty" || program == "ghostty" {
        DesktopTerminal::Ghostty
    } else if program == "WezTerm" || program == "wezterm" || term == "wezterm" {
        DesktopTerminal::WezTerm
    } else if term == "xterm-kitty" && kitty {
        DesktopTerminal::Kitty
    } else {
        DesktopTerminal::Gnome
    }
}

#[cfg(feature = "native-ops")]
fn terminal_program(kind: DesktopTerminal) -> io::Result<std::path::PathBuf> {
    let name = match kind {
        DesktopTerminal::Kitty => "kitty",
        DesktopTerminal::Ghostty => "ghostty",
        DesktopTerminal::WezTerm => "wezterm",
        DesktopTerminal::Alacritty => "alacritty",
        DesktopTerminal::Ptyxis => "ptyxis",
        DesktopTerminal::Cosmic => "cosmic-term",
        DesktopTerminal::Konsole => "konsole",
        DesktopTerminal::Gnome => "gnome-terminal",
    };
    let mut candidates = vec![
        std::path::PathBuf::from("/usr/bin").join(name),
        std::path::PathBuf::from("/usr/local/bin").join(name),
    ];
    if kind == DesktopTerminal::Kitty {
        if let Some(home) = home_dir() {
            candidates.push(home.join(".local/kitty.app/bin/kitty"));
        }
    }
    if kind == DesktopTerminal::Ghostty {
        if let Some(path) = std::env::var_os("TT_GHOSTTY_BIN") {
            let path = std::path::PathBuf::from(path);
            return trusted_ghostty_executable(&path).ok_or_else(|| {
                io::Error::other("TT_GHOSTTY_BIN must name a trusted absolute executable")
            });
        }
        if let Some(home) = home_dir() {
            candidates.push(home.join(".local/bin/ghostty"));
        }
        return candidates
            .iter()
            .find_map(|path| trusted_ghostty_executable(path))
            .ok_or_else(|| io::Error::other(
                "Ghostty executable not found; set TT_GHOSTTY_BIN to its absolute path, or use Ctrl+Shift+T",
            ));
    }
    candidates
        .into_iter()
        .find(|p| p.is_file())
        .ok_or_else(|| io::Error::other(format!("{name} executable not found")))
}

// Explicit user configuration, or fixed system/user install locations only.
// Never resolve an executable from the currently browsed directory or PATH.
#[cfg(feature = "native-ops")]
fn trusted_ghostty_executable(path: &Path) -> Option<std::path::PathBuf> {
    use std::os::unix::fs::MetadataExt;
    if !path.is_absolute() {
        return None;
    }
    let path = path.canonicalize().ok()?;
    let uid = rustix::process::geteuid().as_raw();
    let metadata = std::fs::metadata(&path).ok()?;
    if !metadata.is_file()
        || (metadata.uid() != 0 && metadata.uid() != uid)
        || metadata.mode() & 0o111 == 0
        || metadata.mode() & 0o6022 != 0
    {
        return None;
    }
    for parent in path.ancestors().skip(1) {
        let metadata = std::fs::metadata(parent).ok()?;
        if !metadata.is_dir()
            || (metadata.uid() != 0 && metadata.uid() != uid)
            || metadata.mode() & 0o022 != 0
        {
            return None;
        }
    }
    Some(path)
}

/// Open a tab in the active supported desktop emulator. No embedded shell.
#[cfg(feature = "native-ops")]
pub fn open_terminal_tab(path: &Path) -> io::Result<()> {
    use std::env;
    if !path.is_absolute() || !path.is_dir() {
        return Err(io::Error::other("Select an existing absolute directory"));
    }
    if ["TMUX", "STY", "SSH_CONNECTION", "SSH_TTY"]
        .iter()
        .any(|name| env::var_os(name).is_some())
    {
        return Err(io::Error::other(
            "Open a tab using your terminal's native shortcut in multiplexed or SSH sessions",
        ));
    }
    let id = env::var("KITTY_WINDOW_ID").unwrap_or_default();
    let program_hint = env::var("TERM_PROGRAM").unwrap_or_default();
    let hint = if program_hint.is_empty() && env::var_os("KONSOLE_VERSION").is_some() {
        "konsole"
    } else if program_hint.is_empty() && env::var_os("ALACRITTY_SOCKET").is_some() {
        "alacritty"
    } else {
        &program_hint
    };
    let kind = match env::var("TT_TERMINAL").unwrap_or_default().as_str() {
        "" | "auto" => terminal_kind(&env::var("TERM").unwrap_or_default(), hint, !id.is_empty()),
        "kitty" => DesktopTerminal::Kitty,
        "ghostty" => DesktopTerminal::Ghostty,
        "wezterm" => DesktopTerminal::WezTerm,
        "alacritty" => DesktopTerminal::Alacritty,
        "ptyxis" => DesktopTerminal::Ptyxis,
        "cosmic-term" => DesktopTerminal::Cosmic,
        "konsole" => DesktopTerminal::Konsole,
        "gnome-terminal" => DesktopTerminal::Gnome,
        _ => return Err(io::Error::other("Unknown TT_TERMINAL value")),
    };
    let program = terminal_program(kind)?;
    let socket = env::var("KITTY_LISTEN_ON").unwrap_or_default();
    if kind == DesktopTerminal::Kitty && !local_kitty_socket(&socket, &id) {
        return Err(io::Error::other(
            "Kitty: use Ctrl+Shift+T, or configure a permitted local remote-control socket",
        ));
    }
    let (socket, id) = if kind == DesktopTerminal::WezTerm {
        let socket = env::var("WEZTERM_UNIX_SOCKET").unwrap_or_default();
        let pane = env::var("WEZTERM_PANE").unwrap_or_default();
        if pane.parse::<u32>().is_err() || !owned_unix_socket(Path::new(&socket)) {
            return Err(io::Error::other(
                "WezTerm: local socket or pane unavailable; use Ctrl+Shift+T",
            ));
        }
        (socket, pane)
    } else {
        (socket, id)
    };
    let socket = if kind == DesktopTerminal::Alacritty {
        let socket = env::var("ALACRITTY_SOCKET").unwrap_or_default();
        if !owned_unix_socket(Path::new(&socket)) {
            return Err(io::Error::other(
                "Alacritty: local IPC unavailable; use its native new-window action",
            ));
        }
        socket
    } else {
        socket
    };
    // COSMIC has a documented new-window command, not a certified tab IPC.
    // Do not put the long-lived desktop process under the command timeout.
    if kind == DesktopTerminal::Cosmic {
        let mut child = spawn(
            program
                .to_str()
                .ok_or_else(|| io::Error::other("invalid executable path"))?,
            &["--working-directory"],
            path,
        )?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        return Ok(());
    }
    let status = terminal_tab_command(kind, &program, path, &socket, &id).status()?;
    if !status.success() {
        let hint = match kind {
            DesktopTerminal::Kitty => {
                "Kitty refused the tab request; check local remote-control permission"
            }
            DesktopTerminal::Ghostty => {
                "Ghostty tab request failed; +new-tab requires Ghostty 1.4 or later"
            }
            DesktopTerminal::WezTerm => "WezTerm refused the local tab request",
            DesktopTerminal::Alacritty => "Alacritty refused the local window request",
            DesktopTerminal::Ptyxis => "Ptyxis tab request failed",
            DesktopTerminal::Cosmic => "COSMIC Terminal window request failed",
            DesktopTerminal::Konsole => "Konsole tab request failed",
            DesktopTerminal::Gnome => "GNOME Terminal tab request failed",
        };
        return Err(io::Error::other(format!("{hint} ({status})")));
    }
    Ok(())
}

#[cfg(feature = "native-ops")]
fn local_kitty_socket(socket: &str, id: &str) -> bool {
    if id.parse::<u32>().is_err() {
        return false;
    }
    let Some(path) = socket.strip_prefix("unix:") else {
        return false;
    };
    owned_unix_socket(Path::new(path))
}

#[cfg(feature = "native-ops")]
fn owned_unix_socket(path: &Path) -> bool {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    path.is_absolute()
        && std::fs::symlink_metadata(path).is_ok_and(|m| {
            m.file_type().is_socket() && m.uid() == rustix::process::getuid().as_raw()
        })
}

#[cfg(feature = "native-ops")]
fn terminal_tab_command(
    kind: DesktopTerminal,
    program: &Path,
    path: &Path,
    socket: &str,
    id: &str,
) -> Command {
    let mut command = Command::new("/usr/bin/timeout");
    command.args(["--kill-after=1s", "5s"]).arg(program);
    match kind {
        DesktopTerminal::Kitty => {
            command
                .args(["@", "--to", socket, "launch", "--type=tab"])
                .arg(format!("--match=window_id:{id}"))
                .arg("--cwd")
                .arg(path);
        }
        DesktopTerminal::Ghostty => {
            let mut working_directory = std::ffi::OsString::from("--working-directory=");
            working_directory.push(path);
            command.arg("+new-tab").arg(working_directory);
        }
        DesktopTerminal::WezTerm => {
            command
                .env("WEZTERM_UNIX_SOCKET", socket)
                .args([
                    "cli",
                    "spawn",
                    "--pane-id",
                    id,
                    "--domain-name",
                    "local",
                    "--cwd",
                ])
                .arg(path);
        }
        DesktopTerminal::Alacritty => {
            command
                .env("ALACRITTY_SOCKET", socket)
                .args(["msg", "create-window", "--working-directory"])
                .arg(path);
        }
        DesktopTerminal::Ptyxis | DesktopTerminal::Gnome => {
            command.args(["--tab", "--working-directory"]).arg(path);
        }
        DesktopTerminal::Konsole => {
            command.args(["--new-tab", "--workdir"]).arg(path);
        }
        DesktopTerminal::Cosmic => {
            command.arg("--working-directory").arg(path);
        }
    }
    command
        .current_dir("/")
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

pub fn home_dir() -> Option<std::path::PathBuf> {
    let key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(key)
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
}
pub fn filesystem_root() -> io::Result<std::path::PathBuf> {
    let current = std::env::current_dir()?;
    current
        .ancestors()
        .filter(|p| p.is_absolute())
        .last()
        .map(Path::to_path_buf)
        .ok_or_else(|| io::Error::other("filesystem root unavailable"))
}
pub fn properties(path: &Path) -> io::Result<Vec<String>> {
    let m = std::fs::symlink_metadata(path)?;
    let mut lines = vec![terminal_tree::display_name(path.as_os_str())];
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        lines.extend([
            format!("Mode: {:o}", m.mode()),
            format!("Size: {} bytes", m.len()),
            format!("UID/GID: {}/{}", m.uid(), m.gid()),
            format!("Modified (Unix): {}.{:09}", m.mtime(), m.mtime_nsec()),
            format!("Device/inode: {}/{}", m.dev(), m.ino()),
            format!("Hard links: {}", m.nlink()),
        ]);
    }
    #[cfg(not(unix))]
    {
        lines.extend([
            format!("Size: {} bytes", m.len()),
            format!("Read-only attribute: {}", m.permissions().readonly()),
            format!("Modified: {:?}", m.modified().ok()),
            format!("Directory: {}", m.is_dir()),
        ]);
    }
    if m.file_type().is_symlink() {
        lines.push(format!(
            "Link: {}",
            terminal_tree::display_name(std::fs::read_link(path)?.as_os_str())
        ));
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "native-ops")]
    #[test]
    fn terminal_tab_path_is_one_argument() {
        let path = std::path::Path::new("/tmp/a folder; not a command");
        use super::DesktopTerminal::*;
        for kind in [
            Kitty, Ghostty, WezTerm, Alacritty, Ptyxis, Cosmic, Konsole, Gnome,
        ] {
            let command = super::terminal_tab_command(
                kind,
                std::path::Path::new("/usr/bin/test-terminal"),
                path,
                "unix:/tmp/test-socket",
                "42",
            );
            let args: Vec<_> = command.get_args().collect();
            if kind == Ghostty {
                let mut expected = std::ffi::OsString::from("--working-directory=");
                expected.push(path);
                assert_eq!(args.last().copied(), Some(expected.as_os_str()));
            } else {
                assert_eq!(args.last().copied(), Some(path.as_os_str()));
            }
            if kind == Kitty {
                assert!(args.contains(&std::ffi::OsStr::new("--match=window_id:42")));
            }
            if kind == WezTerm {
                assert!(args.contains(&std::ffi::OsStr::new("--pane-id")));
                assert!(args.contains(&std::ffi::OsStr::new("local")));
            }
            assert_eq!(command.get_program(), "/usr/bin/timeout");
            assert_eq!(command.get_current_dir(), Some(std::path::Path::new("/")));
        }
        assert!(!super::local_kitty_socket("tcp:localhost:1234", "42"));
        assert!(!super::local_kitty_socket("unix:/tmp/nonexistent", "42"));
        assert!(!super::local_kitty_socket(
            "unix:/tmp/nonexistent",
            "id:all"
        ));
        assert_eq!(super::terminal_kind("xterm-kitty", "", true), Kitty);
        assert_eq!(super::terminal_kind("xterm-ghostty", "", false), Ghostty);
        assert_eq!(
            super::terminal_kind("xterm-256color", "ghostty", false),
            Ghostty
        );
        assert_eq!(
            super::terminal_kind("xterm-256color", "WezTerm", false),
            WezTerm
        );
        assert_eq!(super::terminal_kind("wezterm", "", false), WezTerm);
        assert!(!super::owned_unix_socket(std::path::Path::new("/dev/null")));
        assert_eq!(super::terminal_kind("alacritty", "", false), Alacritty);
        assert_eq!(
            super::terminal_kind("xterm-256color", "ptyxis", false),
            Ptyxis
        );
        assert_eq!(
            super::terminal_kind("xterm-256color", "cosmic-term", false),
            Cosmic
        );
        assert_eq!(
            super::terminal_kind("xterm-256color", "konsole", false),
            Konsole
        );
        assert_eq!(super::terminal_kind("xterm-256color", "", false), Gnome);
    }

    #[test]
    fn relative_path_is_not_passed_to_opener() {
        assert_eq!(
            super::open_file(std::path::Path::new("-option"))
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::InvalidInput
        );
    }
}
