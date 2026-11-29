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
/// Explicit desktop action: open a separate GNOME Terminal tab, not a PTY.
/// The desktop session chooses the target window; never invoke a shell here.
#[cfg(feature = "native-ops")]
pub fn open_terminal_tab(path: &Path) -> io::Result<()> {
    if !path.is_absolute() || !path.is_dir() {
        return Err(io::Error::other("Select an existing absolute directory"));
    }
    if !Path::new("/usr/bin/gnome-terminal").is_file() {
        return Err(io::Error::other("GNOME Terminal is not installed"));
    }
    let status = terminal_tab_command(path).status()?;
    if !status.success() {
        return Err(io::Error::other(format!(
            "GNOME Terminal tab request failed ({status})"
        )));
    }
    Ok(())
}

#[cfg(feature = "native-ops")]
fn terminal_tab_command(path: &Path) -> Command {
    let mut command = Command::new("/usr/bin/timeout");
    command
        .args([
            "--kill-after=1s",
            "5s",
            "/usr/bin/gnome-terminal",
            "--tab",
            "--working-directory",
        ])
        .arg(path)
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
        let command = super::terminal_tab_command(path);
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args.last().copied(), Some(path.as_os_str()));
        assert_eq!(args.len(), 6);
        assert!(args.contains(&std::ffi::OsStr::new("--tab")));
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
