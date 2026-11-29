//! Optional pixel-only subprocess protocol. No shell or ANSI input.
use crate::readonly_file::ReadSession;
use std::os::unix::fs::PermissionsExt;
use std::{
    fs,
    io::{self, Read},
    path::Path,
    process::{Command, Stdio},
};
const LIMIT: usize = 20 + 1024 * 1024 * 3;
const HELPER: &str = "tt-visual-preview";
const SANDBOX: &str = "/usr/bin/bwrap";

#[derive(Debug)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub pages: u32,
    pixels: Vec<u8>,
}
impl Frame {
    pub fn rgb(&self) -> &[u8] {
        &self.pixels
    }
    pub fn pixel(&self, x: usize, y: usize) -> [u8; 3] {
        let Some(max_x) = self.width.checked_sub(1) else {
            return [0; 3];
        };
        let Some(max_y) = self.height.checked_sub(1) else {
            return [0; 3];
        };
        let Some(i) = y
            .min(max_y)
            .checked_mul(self.width)
            .and_then(|v| v.checked_add(x.min(max_x)))
            .and_then(|v| v.checked_mul(3))
        else {
            return [0; 3];
        };
        let Some(end) = i.checked_add(3) else {
            return [0; 3];
        };
        self.pixels
            .get(i..end)
            .and_then(|p| p.try_into().ok())
            .unwrap_or([0; 3])
    }
}
fn executable(path: &str) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}
pub fn installed() -> bool {
    crate::helper_paths::find(HELPER).is_some()
        && executable("/usr/bin/timeout")
        && executable("/usr/bin/prlimit")
        && executable(SANDBOX)
}
pub fn format(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" => Some("image"),
        "pdf" => Some("pdf"),
        _ => None,
    }
}
fn parse(bytes: &[u8], w: u32, h: u32, page: u32) -> io::Result<Frame> {
    let invalid = || io::Error::other("invalid visual preview response");
    if bytes.len() < 20 || &bytes[..8] != b"TTVRGB01" {
        return Err(invalid());
    }
    let n = |i: usize| -> io::Result<u32> {
        let raw = bytes
            .get(i..i + 4)
            .and_then(|p| p.try_into().ok())
            .ok_or_else(invalid)?;
        Ok(u32::from_le_bytes(raw))
    };
    let (width, height, pages) = (n(8)?, n(12)?, n(16)?);
    if width == 0
        || height == 0
        || width > 1024
        || height > 1024
        || width > w
        || height > h
        || page == 0
        || pages < page
        || pages > 10000
        || bytes.len() != 20 + width as usize * height as usize * 3
    {
        return Err(invalid());
    }
    Ok(Frame {
        width: width as usize,
        height: height as usize,
        pages,
        pixels: bytes[20..].to_vec(),
    })
}
pub fn render(path: &Path, page: u32, w: u32, h: u32) -> io::Result<Frame> {
    render_version(path, page, w, h, "rgb-v1", 160)
}
pub fn render_hd(path: &Path, page: u32, w: u32, h: u32) -> io::Result<Frame> {
    render_version(path, page, w, h, "rgb-v2", 1024)
}
// No home, current directory, host /tmp, display socket, or network is
// mounted. Only the helper and runtime libraries are exposed read-only.
// Never retry a failed sandbox with an unrestricted helper invocation.
fn sandbox_command(helper: &Path) -> Command {
    let mut command = Command::new("/usr/bin/timeout");
    command.args([
        "--kill-after=1s",
        "3s",
        "/usr/bin/prlimit",
        "--as=805306368",
        "--cpu=3",
        "--",
        SANDBOX,
        "--unshare-all",
        "--unshare-user",
        "--die-with-parent",
        "--new-session",
        "--cap-drop",
        "ALL",
        "--clearenv",
        "--setenv",
        "LC_ALL",
        "C",
        "--dev",
        "/dev",
    ]);
    // Support merged and unmerged /usr layouts without exposing /usr/local
    // or executable directories. Dynamic loaders search these standard paths.
    for dir in ["/usr/lib", "/usr/lib64", "/lib", "/lib64"] {
        if Path::new(dir).is_dir() {
            command.args(["--ro-bind", dir, dir]);
        }
    }
    command
        .arg("--ro-bind")
        .arg(helper)
        .args([
            "/tt-helper",
            "--chdir",
            "/",
            "--remount-ro",
            "/",
            "--",
            "/tt-helper",
        ])
        .env_clear()
        .env("LC_ALL", "C")
        .current_dir("/");
    command
}
fn render_version(
    path: &Path,
    page: u32,
    w: u32,
    h: u32,
    version: &str,
    max: u32,
) -> io::Result<Frame> {
    if !(1..=max).contains(&w) || !(1..=max).contains(&h) || page == 0 || page > 10000 {
        return Err(io::Error::other("invalid preview bounds"));
    }
    if !installed() {
        return Err(io::Error::other(
            "Visual Preview requires the helper, timeout, prlimit and bubblewrap",
        ));
    }
    let helper = crate::helper_paths::find(HELPER)
        .ok_or_else(|| io::Error::other("Visual Preview helper unavailable"))?;
    let kind = format(path).ok_or_else(|| io::Error::other("unsupported visual format"))?;
    let limit = 20 + w as usize * h as usize * 3;
    let session = ReadSession::open(path)?;
    if session.len() > 16 * 1024 * 1024 {
        return Err(io::Error::other("Visual Preview input exceeds 16 MiB"));
    }
    let mut child = sandbox_command(&helper)
        .args([version, kind])
        .args([page.to_string(), w.to_string(), h.to_string()])
        .stdin(Stdio::from(session.file().try_clone()?))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut bytes = Vec::new();
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        child.wait()?;
        return Err(io::Error::other("visual preview output pipe unavailable"));
    };
    let result = stdout
        .take((limit.min(LIMIT) + 1) as u64)
        .read_to_end(&mut bytes);
    let status = child.wait()?;
    result?;
    session.verify()?;
    if !status.success() || bytes.len() > limit.min(LIMIT) {
        return Err(io::Error::other(
            "Visual Preview sandbox failed or exceeded resource limits",
        ));
    }
    parse(&bytes, w, h, page)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_frame_coordinates_and_headers_are_bounded() {
        let mut data = b"TTVRGB01".to_vec();
        for n in [u32::MAX, u32::MAX, 1] {
            data.extend(n.to_le_bytes());
        }
        assert!(parse(&data, u32::MAX, u32::MAX, 1).is_err());
        for len in 0..20 {
            assert!(parse(&data[..len], 1024, 1024, 1).is_err());
        }
        let mut frame = Frame {
            width: 1,
            height: 1,
            pages: 1,
            pixels: vec![1, 2, 3],
        };
        assert_eq!(frame.pixel(usize::MAX, usize::MAX), [1, 2, 3]);
        frame.width = 0;
        assert_eq!(frame.pixel(0, 0), [0; 3]);
        frame.width = usize::MAX;
        frame.height = usize::MAX;
        assert_eq!(frame.pixel(usize::MAX, usize::MAX), [0; 3]);
    }
    #[test]
    #[ignore = "requires a functioning Linux bubblewrap user namespace"]
    fn sandbox_isolates_host_files_environment_and_network() {
        let sentinel = std::env::temp_dir().join(format!("tt-sandbox-{}", std::process::id()));
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&sentinel)
            .unwrap();
        let code = r#"
import os, socket, sys
assert not os.path.exists(sys.argv[1])
assert not os.path.exists('/home')
assert not os.path.exists('/run/user')
assert not os.path.exists('/proc')
assert 'HOME' not in os.environ and 'DISPLAY' not in os.environ
assert all(name == 'lo' for _, name in socket.if_nameindex())
try:
    open('/escape', 'w')
except OSError:
    pass
else:
    raise AssertionError('sandbox root writable')
print('TT_VISUAL_SANDBOX_OK')
"#;
        let output = sandbox_command(Path::new("/usr/bin/python3"))
            .args(["-I", "-S", "-c", code])
            .arg(&sentinel)
            .stdin(Stdio::null())
            .output();
        drop(file);
        fs::remove_file(&sentinel).unwrap();
        let output = output.unwrap();
        // Only the specific observed namespace denial is accepted on the
        // restricted 24.04 runner. A separate runner requires real isolation.
        let stderr = String::from_utf8_lossy(&output.stderr);
        if std::env::var_os("TT_TEST_EXPECT_NAMESPACE_POLICY").is_some()
            && !output.status.success()
            && stderr.contains("loopback: Failed RTM_NEWADDR: Operation not permitted")
        {
            assert!(output.stdout.is_empty());
            println!("TT_VISUAL_SANDBOX_POLICY_BLOCKED");
            return;
        }
        assert!(output.status.success(), "{stderr}");
        assert_eq!(output.stdout, b"TT_VISUAL_SANDBOX_OK\n");
        println!("TT_VISUAL_SANDBOX_OK");
    }
    #[test]
    fn strict_pixel_protocol() {
        let mut data = b"TTVRGB01".to_vec();
        for n in [2u32, 1, 3] {
            data.extend(n.to_le_bytes());
        }
        data.extend([255, 0, 0, 0, 255, 0]);
        let f = parse(&data, 2, 2, 1).unwrap();
        assert_eq!(f.pixel(1, 0), [0, 255, 0]);
        assert_eq!(f.pages, 3);
        assert!(parse(&data, 1, 2, 1).is_err());
        assert!(parse(&data, 2, 2, 4).is_err());
        data.push(27);
        assert!(parse(&data, 2, 2, 1).is_err());
    }
}
