//! Lexical handling of `/` paths found in a project of another program. Never touches the file system.

use std::path::{Component, Path, PathBuf};

pub fn is_absolute(path: &str) -> bool {
    path.starts_with('/') || path == "~" || path.starts_with("~/")
}

/// An absolute path with `~` expanded, `.` and `..` resolved and needless `/` dropped. A relative path
/// stays relative and keeps the `..` it cannot resolve.
pub fn normalise(path: &str) -> String {
    normalise_with(path, std::env::var("HOME").ok().as_deref())
}

/// `path` alone when it is absolute, else inside `folder`; normalised.
pub fn resolve(folder: &str, path: &str) -> String {
    if is_absolute(path) {
        normalise(path)
    } else {
        normalise(&text(&Path::new(folder).join(path)))
    }
}

/// The folder that holds `path`. The root is its own parent.
pub fn parent(path: &str) -> String {
    let path = Path::new(path);
    text(path.parent().unwrap_or(path))
}

/// The file name without its last extension; empty when the path names no file.
pub fn stem(path: &str) -> String {
    let stem = Path::new(path).file_stem().unwrap_or_default();
    text(Path::new(stem))
}

fn normalise_with(path: &str, home: Option<&str>) -> String {
    if path.is_empty() {
        return String::new();
    }
    let mut result = PathBuf::new();
    let expanded = expand_home(path, home);
    for component in expanded.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => match result.components().next_back() {
                Some(Component::Normal(_)) => {
                    result.pop();
                }
                Some(Component::RootDir) => {}
                _ => result.push(component),
            },
            other => result.push(other),
        }
    }
    if result.as_os_str().is_empty() {
        return ".".to_string();
    }
    text(&result)
}

/// Without a usable home folder the `~` stays, so that the path is still recognisable.
fn expand_home(path: &str, home: Option<&str>) -> PathBuf {
    let inside = if path == "~" {
        Some("")
    } else {
        path.strip_prefix("~/")
    };
    match (inside, home.filter(|home| home.starts_with('/'))) {
        // Joined as text: `Path::join` would let the second `/` of `~//a` replace the home folder.
        (Some(inside), Some(home)) => PathBuf::from(format!("{home}/{inside}")),
        _ => PathBuf::from(path),
    }
}

/// Lossless here, as every path comes from a string.
fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at_home(path: &str) -> String {
        normalise_with(path, Some("/home/me/"))
    }

    /// `path` with the separator the results have here.
    fn native(path: &str) -> String {
        path.replace('/', std::path::MAIN_SEPARATOR_STR)
    }

    #[test]
    fn absolute() {
        for path in ["/", "/a", "~", "~/", "~/a"] {
            assert!(is_absolute(path), "{path}");
        }
        for path in ["", "a", "./a", "../a", "~me/a", "a/~", " /a"] {
            assert!(!is_absolute(path), "{path}");
        }
    }

    #[test]
    fn normalises() {
        for (path, expected) in [
            ("", ""),
            ("/", "/"),
            ("///", "/"),
            ("/a/", "/a"),
            ("/a/./b/.", "/a/b"),
            ("/a/b/../c", "/a/c"),
            ("/a/..", "/"),
            ("/../../a", "/a"),
            ("/a/../../../b", "/b"),
            ("/a/.../b..", "/a/.../b.."),
            ("/a/~/b", "/a/~/b"),
            ("/Žluť/音 楽/🎹.wav", "/Žluť/音 楽/🎹.wav"),
            ("/a\\b", "/a\\b"),
        ] {
            assert_eq!(normalise(path), native(expected), "{path}");
        }
        // Two leading separators name a network share on Windows.
        #[cfg(not(windows))]
        assert_eq!(normalise("//a///b//"), "/a/b");
    }

    #[test]
    fn relative_stays_relative() {
        for (path, expected) in [
            ("a/./b/../c/", "a/c"),
            ("../a", "../a"),
            ("a/../../b", "../b"),
            ("../../a", "../../a"),
            ("a/..", "."),
            (".", "."),
        ] {
            assert_eq!(normalise(path), native(expected), "{path}");
        }
    }

    #[test]
    fn expands_home() {
        for (path, expected) in [
            ("~", "/home/me"),
            ("~/", "/home/me"),
            ("~/a/b", "/home/me/a/b"),
            ("~//a", "/home/me/a"),
            ("~/../a", "/home/a"),
            ("~me/a", "~me/a"),
        ] {
            assert_eq!(at_home(path), native(expected), "{path}");
        }
        assert_eq!(normalise_with("~", Some("/")), native("/"));
        for home in [None, Some(""), Some("relative")] {
            assert_eq!(normalise_with("~/a", home), native("~/a"));
        }
    }

    #[test]
    fn reads_the_home_variable() {
        if let Ok(home) = std::env::var("HOME")
            && home.starts_with('/')
        {
            assert_eq!(normalise("~/a"), normalise(&format!("{home}/a")));
            assert_eq!(resolve("/p", "~/a"), normalise("~/a"));
            assert_eq!(resolve("~/p", "a"), normalise("~/p/a"));
        }
    }

    #[test]
    fn resolves() {
        for (folder, path, expected) in [
            ("/p", "a.wav", "/p/a.wav"),
            ("/p/", "./media//a.wav", "/p/media/a.wav"),
            ("/p/q", "../a.wav", "/p/a.wav"),
            ("/p", "/other/../a.wav", "/a.wav"),
            ("/p", "~me", "/p/~me"),
            ("/p", "", "/p"),
            ("/", "a", "/a"),
            ("", "a", "a"),
            ("", "", ""),
        ] {
            assert_eq!(resolve(folder, path), native(expected), "{folder} {path}");
        }
    }

    #[test]
    fn parents() {
        for (path, expected) in [
            ("/p/a", "/p"),
            ("/a", "/"),
            ("/", "/"),
            ("/p/a/", "/p"),
            ("/p/á b/音", "/p/á b"),
            ("a", ""),
            ("", ""),
        ] {
            assert_eq!(parent(path), expected, "{path}");
        }
    }

    #[test]
    fn stems() {
        for (path, expected) in [
            ("/p/my.song.rpp", "my.song"),
            ("/p.d/song", "song"),
            ("/p/.hidden", ".hidden"),
            ("/p/.hidden.txt", ".hidden"),
            ("píseň.音", "píseň"),
            ("/", ""),
            ("", ""),
        ] {
            assert_eq!(stem(path), expected, "{path}");
        }
    }
}
