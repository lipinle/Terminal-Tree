//! Built-in file-type classification and color palette.
//! Unicode, Nerd Font and Terminal Tree Fluent font interoperability.
//! No third-party font, vector artwork or executable is embedded.
use crossterm::style::Color;
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    #[default]
    Unicode,
    Fluent,
    Seti,
    Ascii,
}

impl Style {
    pub fn from_environment() -> Self {
        match std::env::var("TT_ICON_STYLE").as_deref() {
            Ok("seti" | "nerd") => Self::Seti,
            Ok("ascii") => Self::Ascii,
            Ok("unicode") => Self::Unicode,
            Ok("fluent") | Err(_) => Self::Fluent.available(),
            _ => Self::Unicode,
        }
    }

    /// Only the terminal profile can confirm its PUA font mapping.
    pub fn available(self) -> Self {
        if self == Self::Fluent && std::env::var("TT_FLUENT_FONT_READY").as_deref() != Ok("1") {
            Self::Unicode
        } else {
            self
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Unicode => "Unicode",
            Self::Fluent => "Fluent",
            Self::Seti => "Seti",
            Self::Ascii => "ASCII",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Link,
    Folder,
    File,
    Text,
    Image,
    Audio,
    Video,
    Archive,
    Pdf,
    Document,
    Table,
    Presentation,
    Rust,
    Python,
    Javascript,
    Typescript,
    Json,
    Html,
    Css,
    Markdown,
    Shell,
    Config,
    Git,
    License,
    Xml,
    Go,
    Java,
    Kotlin,
    Ruby,
    Swift,
    Php,
    Database,
    C,
    Cpp,
    Lua,
    Docker,
    Font,
    Binary,
    Yaml,
}

fn classify(path: &Path, directory: bool, symlink: bool) -> Kind {
    use Kind::*;
    if symlink {
        return Link;
    }
    if directory {
        return Folder;
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match name.as_str() {
        "dockerfile" | "containerfile" | ".dockerignore" => return Docker,
        "license" | "license.md" | "license.txt" | "copying" | "notice" => return License,
        ".gitignore" | ".gitattributes" | ".gitmodules" => return Git,
        "makefile" | "cmakelists.txt" | ".bashrc" | ".zshrc" => return Config,
        "readme" | "changelog" => return Markdown,
        _ => (),
    }
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "rs" => Rust,
        "py" | "pyw" | "pyi" => Python,
        "js" | "jsx" | "mjs" | "cjs" => Javascript,
        "ts" | "tsx" | "mts" | "cts" => Typescript,
        "json" | "jsonc" | "jsonl" => Json,
        "html" | "htm" => Html,
        "css" | "scss" | "sass" | "less" => Css,
        "md" | "markdown" | "rst" => Markdown,
        "sh" | "bash" | "zsh" | "fish" | "ps1" => Shell,
        "toml" | "ini" | "conf" | "cfg" | "env" => Config,
        "yaml" | "yml" => Yaml,
        "xml" | "xsl" | "xsd" => Xml,
        "go" => Go,
        "java" => Java,
        "kt" | "kts" => Kotlin,
        "rb" | "rake" => Ruby,
        "swift" => Swift,
        "php" | "phtml" => Php,
        "sql" | "db" | "sqlite" | "sqlite3" => Database,
        "c" | "h" => C,
        "cpp" | "cc" | "cxx" | "hpp" => Cpp,
        "lua" => Lua,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "ico" | "avif" | "heic"
        | "ppm" => Image,
        "mp3" | "flac" | "wav" | "ogg" | "m4a" | "opus" => Audio,
        "mp4" | "mkv" | "webm" | "avi" | "mov" | "mpeg" => Video,
        "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "bz2" | "zst" | "tgz" | "jar" => Archive,
        "pdf" => Pdf,
        "doc" | "docx" | "odt" | "rtf" => Document,
        "xls" | "xlsx" | "ods" | "csv" | "tsv" => Table,
        "ppt" | "pptx" | "odp" => Presentation,
        "ttf" | "otf" | "woff" | "woff2" => Font,
        "exe" | "dll" | "so" | "bin" | "elf" | "appimage" | "deb" | "rpm" => Binary,
        "txt" | "log" => Text,
        _ => File,
    }
}

/// Original multi-cell artwork, with no bundled theme or font assets.
pub fn grid_folder_art(path: &Path) -> ([&'static str; 2], [Color; 2]) {
    let (body, palette) = match path.file_name().and_then(|n| n.to_str()) {
        Some("Downloads") => ("██↓███", [Color::DarkCyan, Color::Cyan]),
        Some("Documents") => ("██≡███", [Color::DarkBlue, Color::Blue]),
        Some("Desktop") => ("██▣███", [Color::DarkBlue, Color::Blue]),
        Some("Pictures") => ("██▧███", [Color::DarkBlue, Color::Cyan]),
        Some("Music") => ("██♫███", [Color::DarkMagenta, Color::Magenta]),
        Some("Videos") => ("██▶███", [Color::DarkMagenta, Color::Magenta]),
        _ => ("██████", [Color::DarkYellow, Color::Yellow]),
    };
    (["▆▆▁▁▁▁", body], palette)
}

/// Nerd Font interoperability identifiers, with no bundled glyph artwork.
pub fn nerd_place_icon(label: &str) -> Option<(&'static str, Color)> {
    let icon = match label {
        "Home" => ("\u{f015}", Color::Blue),
        "Desktop" => ("\u{f108}", Color::Blue),
        "Documents" => ("\u{f1c2}", Color::Cyan),
        "Downloads" => ("\u{f019}", Color::Cyan),
        "Pictures" | "Wallpapers" => ("\u{f03e}", Color::Magenta),
        "Music" => ("\u{f001}", Color::Magenta),
        "Videos" => ("\u{f008}", Color::Red),
        "Trash" => ("\u{f1f8}", Color::Grey),
        "File System" => ("\u{f0a0}", Color::Grey),
        "Public" => ("\u{f0ac}", Color::Blue),
        "Templates" => ("\u{f0f6}", Color::Cyan),
        ".git" => ("\u{f1d3}", Color::DarkYellow),
        "src" => ("\u{f1c9}", Color::Cyan),
        "tests" => ("\u{f085}", Color::Green),
        "target" | "node_modules" | "build" | "dist" => ("\u{f1b2}", Color::DarkYellow),
        _ => return None,
    };
    Some(icon)
}

/// Code points match tools/fluent-icons/catalog.json.
fn fluent_icon(kind: Kind) -> &'static str {
    match kind {
        Kind::Link => "\u{e100}",
        Kind::Folder => "\u{e101}",
        Kind::File => "\u{e102}",
        Kind::Text => "\u{e103}",
        Kind::Image => "\u{e104}",
        Kind::Audio => "\u{e105}",
        Kind::Video => "\u{e106}",
        Kind::Archive => "\u{e107}",
        Kind::Pdf => "\u{e108}",
        Kind::Document => "\u{e109}",
        Kind::Table => "\u{e10a}",
        Kind::Presentation => "\u{e10b}",
        Kind::Rust => "\u{e10c}",
        Kind::Python => "\u{e10d}",
        Kind::Javascript => "\u{e10e}",
        Kind::Typescript => "\u{e10f}",
        Kind::Json => "\u{e110}",
        Kind::Html => "\u{e111}",
        Kind::Css => "\u{e112}",
        Kind::Markdown => "\u{e113}",
        Kind::Shell => "\u{e114}",
        Kind::Config => "\u{e115}",
        Kind::Git => "\u{e116}",
        Kind::License => "\u{e117}",
        Kind::Xml => "\u{e118}",
        Kind::Go => "\u{e119}",
        Kind::Java => "\u{e11a}",
        Kind::Kotlin => "\u{e11b}",
        Kind::Ruby => "\u{e11c}",
        Kind::Swift => "\u{e11d}",
        Kind::Php => "\u{e11e}",
        Kind::Database => "\u{e11f}",
        Kind::C => "\u{e120}",
        Kind::Cpp => "\u{e121}",
        Kind::Lua => "\u{e122}",
        Kind::Docker => "\u{e123}",
        Kind::Font => "\u{e124}",
        Kind::Binary => "\u{e125}",
        Kind::Yaml => "\u{e126}",
    }
}

pub fn fluent_place_icon(label: &str) -> Option<(&'static str, Color)> {
    Some(match label {
        "Home" => ("\u{e127}", Color::Blue),
        "Desktop" => ("\u{e128}", Color::Blue),
        "Documents" => ("\u{e129}", Color::Cyan),
        "Downloads" => ("\u{e12a}", Color::Cyan),
        "Pictures" | "Wallpapers" => ("\u{e12b}", Color::Magenta),
        "Music" => ("\u{e12c}", Color::Magenta),
        "Videos" => ("\u{e12d}", Color::Red),
        "Trash" => ("\u{e12e}", Color::Grey),
        "File System" => ("\u{e12f}", Color::Grey),
        "Public" => ("\u{e130}", Color::Blue),
        "Templates" => ("\u{e131}", Color::Cyan),
        ".git" => ("\u{e132}", Color::DarkYellow),
        "src" => ("\u{e133}", Color::Cyan),
        "tests" => ("\u{e134}", Color::Green),
        "target" | "node_modules" | "build" | "dist" => ("\u{e135}", Color::DarkYellow),
        _ => return None,
    })
}

pub const FLUENT_FOCUS: &str = "\u{e136}";

pub fn icon(path: &Path, directory: bool, symlink: bool, style: Style) -> (&'static str, Color) {
    use Kind::*;
    if style == Style::Fluent && directory && !symlink {
        if let Some(icon) = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(fluent_place_icon)
        {
            return icon;
        }
    }
    if let Some(icon) = path
        .file_name()
        .filter(|_| style == Style::Seti && directory && !symlink)
        .and_then(|name| name.to_str())
        .and_then(nerd_place_icon)
    {
        return icon;
    }
    let kind = classify(path, directory, symlink);
    // Each row is independently chosen. Seti code points are public font
    // interoperability identifiers, not copied glyph outlines.
    let (unicode, seti, ascii, color) = match kind {
        Link => ("↗", "\u{f0c1}", "L", Color::Cyan),
        Folder => ("📁", "\u{e613}", "D", Color::Blue),
        File => ("📄", "\u{f016}", "F", Color::White),
        Text => ("≡", "\u{f0f6}", "T", Color::Grey),
        Image => ("🖼", "\u{e60d}", "I", Color::Magenta),
        Audio => ("♫", "\u{e638}", "A", Color::Magenta),
        Video => ("▶", "\u{e69f}", "V", Color::Red),
        Archive => ("📦", "\u{e6aa}", "Z", Color::Yellow),
        Pdf => ("▤", "\u{f1c1}", "P", Color::Red),
        Document => ("▤", "\u{f1c2}", "W", Color::Blue),
        Table => ("▦", "\u{f1c3}", "X", Color::Green),
        Presentation => ("▣", "\u{f1c4}", "P", Color::DarkYellow),
        Rust => ("⚙", "\u{e68b}", "R", Color::DarkYellow),
        Python => ("Py", "\u{e606}", "Py", Color::Yellow),
        Javascript => ("JS", "\u{e60c}", "JS", Color::Yellow),
        Typescript => ("TS", "\u{e628}", "TS", Color::Cyan),
        Json => ("{}", "\u{e60b}", "{}", Color::Yellow),
        Html => ("<>", "\u{e60e}", "<>", Color::DarkYellow),
        Css => ("#", "\u{e614}", "#", Color::Blue),
        Markdown => ("M↓", "\u{e609}", "MD", Color::Cyan),
        Shell => ("$>", "\u{e691}", "$>", Color::Green),
        Config => ("⚙", "\u{e615}", "*", Color::Grey),
        Git => ("◆", "\u{e65d}", "G", Color::DarkYellow),
        License => ("§", "\u{e60a}", "L", Color::Yellow),
        Xml => ("<>", "\u{e619}", "<>", Color::DarkYellow),
        Go => ("Go", "\u{e627}", "Go", Color::Cyan),
        Java => ("J", "\u{e66d}", "J", Color::Red),
        Kotlin => ("Kt", "\u{e634}", "Kt", Color::Magenta),
        Ruby => ("Rb", "\u{e605}", "Rb", Color::Red),
        Swift => ("Sw", "\u{e699}", "Sw", Color::DarkYellow),
        Php => ("Ph", "\u{e608}", "Ph", Color::Magenta),
        Database => ("DB", "\u{e64d}", "DB", Color::Cyan),
        C => ("C", "\u{e649}", "C", Color::Blue),
        Cpp => ("C+", "\u{e646}", "C+", Color::Blue),
        Lua => ("◐", "\u{e620}", "Lu", Color::Blue),
        Docker => ("▦", "\u{e650}", "Dk", Color::Cyan),
        Font => ("Aa", "\u{e659}", "Aa", Color::Magenta),
        Binary => ("▣", "\u{f1b2}", "B", Color::Green),
        Yaml => ("Y", "\u{e6a8}", "Y", Color::Red),
    };
    (
        match style {
            Style::Unicode => unicode,
            Style::Fluent => fluent_icon(kind),
            Style::Seti => seti,
            Style::Ascii => ascii,
        },
        color,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use unicode_width::UnicodeWidthStr;

    #[test]
    fn fluent_catalog_uses_single_cell_private_codepoints() {
        for name in ["main.rs", "main.kt", "report.pdf", "data.sqlite", "unknown"] {
            let glyph = icon(Path::new(name), false, false, Style::Fluent).0;
            assert_eq!(glyph.width(), 1);
            assert!(glyph
                .chars()
                .all(|c| ('\u{e100}'..='\u{e15f}').contains(&c)));
        }
        assert_eq!(
            icon(Path::new("Downloads"), true, false, Style::Fluent).0,
            "\u{e12a}"
        );
        assert_eq!(
            icon(Path::new("Downloads"), true, true, Style::Fluent).0,
            "\u{e100}"
        );
    }

    #[test]
    fn nerd_catalog_distinguishes_types_and_special_folders() {
        let glyph = |path: &str, directory, symlink| {
            icon(Path::new(path), directory, symlink, Style::Seti).0
        };
        for (name, expected) in [
            ("photo.png", "\u{e60d}"),
            ("main.kt", "\u{e634}"),
            ("main.rs", "\u{e68b}"),
            ("report.docx", "\u{f1c2}"),
            ("table.xlsx", "\u{f1c3}"),
            ("slides.pptx", "\u{f1c4}"),
            ("data.sqlite", "\u{e64d}"),
            ("file.pdf", "\u{f1c1}"),
        ] {
            assert_eq!(glyph(name, false, false), expected);
            assert_eq!(expected.width(), 1);
        }
        assert_eq!(glyph("Downloads", true, false), "\u{f019}");
        assert_eq!(glyph("src", true, false), "\u{f1c9}");
        assert_eq!(glyph("src", true, true), "\u{f0c1}");
        assert_eq!(icon(Path::new("src"), true, false, Style::Ascii).0, "D");
        assert_eq!(nerd_place_icon("unknown"), None);
    }

    #[test]
    fn names_extensions_and_links_are_classified_without_io() {
        for (name, kind) in [
            ("main.RS", Kind::Rust),
            ("script.py", Kind::Python),
            ("Dockerfile", Kind::Docker),
            (".gitignore", Kind::Git),
            ("LICENSE.md", Kind::License),
            ("archive.tar.gz", Kind::Archive),
            ("photo.PNG", Kind::Image),
            ("report.xlsx", Kind::Table),
            ("unknown", Kind::File),
        ] {
            assert_eq!(classify(Path::new(name), false, false), kind);
            for style in [Style::Unicode, Style::Fluent, Style::Seti, Style::Ascii] {
                let (glyph, _) = icon(Path::new(name), false, false, style);
                assert!((1..=2).contains(&glyph.width()));
                assert!(!glyph.chars().any(char::is_control));
                if style == Style::Ascii {
                    assert!(glyph.is_ascii());
                }
            }
        }
        assert_eq!(classify(Path::new("main.rs"), true, false), Kind::Folder);
        assert_eq!(classify(Path::new("main.rs"), true, true), Kind::Link);
        assert_eq!(
            icon(Path::new("main.rs"), false, false, Style::Seti).0,
            "\u{e68b}"
        );
    }
}
