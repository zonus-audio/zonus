//! Finding and installing JSFX effects from the REAPER community's repositories (C++
//! `plugins::jsfxrepo`). The format is ReaPack's, which every JSFX author already publishes: an
//! `index.xml` listing packages by category, each with versions, each version with its files.
//! `type="effect"` marks a JSFX; a `<source>` with no `file` is the effect itself, one with a
//! `file` is a dependency that has to land at that relative path or the effect will not compile --
//! which is why installing is a package rather than a download.
//!
//! Parsing is pure and takes a string; fetching is the caller's (`install` is given a `fetch`), so
//! all of it is tested without the network.

use std::path::{Path, PathBuf};

use crate::xml;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Source {
    pub url: String,
    /// The path inside the package; empty: the effect's own file.
    pub file: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Package {
    /// The file name ReaPack gives it ("foo.jsfx").
    pub name: String,
    pub category: String,
    pub description: String,
    pub author: String,
    pub version: String,
    pub sources: Vec<Source>,
}

impl Package {
    /// Where its files go under the effects folder: its category's folder, as REAPER's own tree.
    pub fn folder_under(&self, effects: &Path) -> PathBuf {
        if self.category.is_empty() {
            effects.to_path_buf()
        } else {
            effects.join(legal_name(&self.category))
        }
    }

    /// What the list shows: the description, which says what it is, else the file name.
    pub fn title(&self) -> &str {
        if self.description.is_empty() {
            &self.name
        } else {
            &self.description
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Index {
    pub name: String,
    /// Effects only.
    pub packages: Vec<Package>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repository {
    pub name: String,
    pub url: String,
    pub built_in: bool,
}

/// A ReaPack index; None when the text is not one. A package with no version or no sources is
/// skipped, not the index: one malformed entry in a repository of 143 costs that entry.
pub fn parse_index(text: &str) -> Option<Index> {
    let root = xml::elements(text)
        .into_iter()
        .find(|e| e.name == "index")?;
    let mut out = Index {
        name: root.attr("name").unwrap_or_default().to_string(),
        packages: Vec::new(),
    };
    for category in root.children.iter().filter(|c| c.name == "category") {
        let cat = category.attr("name").unwrap_or_default();
        for pkg in category.children.iter().filter(|p| p.name == "reapack") {
            if pkg.attr("type") != Some("effect") {
                continue;
            }
            let Some(newest) = pkg.children.iter().rfind(|v| v.name == "version") else {
                continue;
            };
            let sources: Vec<Source> = newest
                .children
                .iter()
                .filter(|s| s.name == "source")
                .map(|s| Source {
                    url: s.text.trim().to_string(),
                    file: s.attr("file").unwrap_or_default().to_string(),
                })
                .filter(|s| !s.url.is_empty())
                .collect();
            let name = pkg.attr("name").unwrap_or_default().to_string();
            if sources.is_empty() || name.is_empty() {
                continue;
            }
            out.packages.push(Package {
                name,
                category: cat.to_string(),
                description: pkg.attr("desc").unwrap_or_default().to_string(),
                author: newest.attr("author").unwrap_or_default().to_string(),
                version: newest.attr("name").unwrap_or_default().to_string(),
                sources,
            });
        }
    }
    Some(out)
}

/// The repositories offered out of the box (verified reachable on 2026-09-02, with the effect
/// counts their indexes then declared, so a stale one shows as a number that stopped matching).
pub fn built_in_repositories() -> Vec<Repository> {
    [
        (
            "ReaTeam JSFX (143 effects)",
            "https://github.com/ReaTeam/JSFX/raw/master/index.xml",
        ),
        (
            "MPL Scripts (209 effects)",
            "https://github.com/MichaelPilyavskiy/ReaScripts/raw/master/index.xml",
        ),
        (
            "ReaTeam Scripts (42 effects)",
            "https://github.com/ReaTeam/ReaScripts/raw/master/index.xml",
        ),
        (
            "X-Raym Scripts (20 effects)",
            "https://github.com/X-Raym/REAPER-ReaScripts/raw/master/index.xml",
        ),
        (
            "ReaTeam Extensions (15 effects)",
            "https://github.com/ReaTeam/Extensions/raw/master/index.xml",
        ),
        (
            "Saike Tools (47 effects)",
            "https://raw.githubusercontent.com/JoepVanlier/JSFX/master/index.xml",
        ),
        (
            "chokehold JSFX (39 effects)",
            "https://raw.githubusercontent.com/chkhld/jsfx/main/index.xml",
        ),
        (
            "Geraint's JSFX (26 effects)",
            "https://geraintluff.github.io/jsfx/index.xml",
        ),
        (
            "Sonic Anomaly JSFX (15 effects)",
            "https://raw.githubusercontent.com/Sonic-Anomaly/Sonic-Anomaly-JSFX/master/index.xml",
        ),
    ]
    .into_iter()
    .map(|(name, url)| Repository {
        name: name.into(),
        url: url.into(),
        built_in: true,
    })
    .collect()
}

/// A user's repository as `ui.json` keeps it: `name|url`, or a bare URL.
pub fn from_setting(entry: &str) -> Repository {
    let (name, url) = match entry.split_once('|') {
        Some((n, u)) => (n.trim(), u.trim()),
        None => ("", entry.trim()),
    };
    Repository {
        name: if name.is_empty() { url } else { name }.to_string(),
        url: url.to_string(),
        built_in: false,
    }
}

/// The built-in repositories, then the user's.
pub fn repositories(user: &[String]) -> Vec<Repository> {
    let mut out = built_in_repositories();
    out.extend(
        user.iter()
            .filter(|e| !e.trim().is_empty())
            .map(|e| from_setting(e)),
    );
    out
}

/// The settings' entries with `url` added under `name` (the URL when no name), once.
pub fn add_repository(user: &[String], name: &str, url: &str) -> Vec<String> {
    let url = url.trim();
    let mut out = user.to_vec();
    if url.is_empty() || out.iter().any(|e| from_setting(e).url == url) {
        return out;
    }
    let name = if name.trim().is_empty() {
        url
    } else {
        name.trim()
    };
    out.push(format!("{name}|{url}"));
    out
}

/// The settings' entries without the one at `url` (a built-in is code, not a setting).
pub fn remove_repository(user: &[String], url: &str) -> Vec<String> {
    user.iter()
        .filter(|e| from_setting(e).url != url)
        .cloned()
        .collect()
}

/// The packages `needle` matches by name, category, author or description, ignoring case.
pub fn filter(index: &Index, needle: &str) -> Vec<usize> {
    let n = needle.trim().to_lowercase();
    index
        .packages
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            n.is_empty()
                || [&p.name, &p.category, &p.author, &p.description]
                    .iter()
                    .any(|f| f.to_lowercase().contains(&n))
        })
        .map(|(i, _)| i)
        .collect()
}

/// A name from a stranger's index made safe for a file name.
fn legal_name(s: &str) -> String {
    s.chars()
        .map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c })
        .collect::<String>()
        .trim()
        .to_string()
}

/// A path from the index kept inside the folder: `..` and `.` dropped, every part made legal --
/// a package named `../x` would otherwise write outside the effects folder.
pub fn safe_relative_path(raw: &str) -> PathBuf {
    raw.replace('\\', "/")
        .split('/')
        .map(str::trim)
        .filter(|p| !p.is_empty() && *p != "." && *p != "..")
        .map(legal_name)
        .collect()
}

/// Every file of `package` fetched under `effects`; the first failure, or None. A half-installed
/// package stays: its folder is what an uninstall removes, and a silent partial is worse.
pub fn install(
    package: &Package,
    effects: &Path,
    fetch: &dyn Fn(&str, &Path) -> Result<(), String>,
) -> Option<String> {
    let folder = package.folder_under(effects);
    for src in &package.sources {
        let rel = safe_relative_path(if src.file.is_empty() {
            &package.name
        } else {
            &src.file
        });
        if rel.as_os_str().is_empty() {
            return Some(format!("no usable file name for {}", src.url));
        }
        if let Err(e) = fetch(&src.url, &folder.join(rel)) {
            return Some(e);
        }
    }
    None
}

/// What installing several packages gave: how many landed, and one line per failure.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BatchResult {
    pub installed: usize,
    pub failures: Vec<String>,
}

/// Every package installed; a batch does not stop at a failure (nineteen of twenty is the answer,
/// with the twentieth named), and `stop` is asked between packages, never inside one; `progress`
/// hears how far the batch is, 0 to 1, after each package.
pub fn install_all(
    packages: &[Package],
    effects: &Path,
    fetch: &dyn Fn(&str, &Path) -> Result<(), String>,
    stop: &dyn Fn() -> bool,
    progress: &dyn Fn(f64),
) -> BatchResult {
    let mut out = BatchResult::default();
    let n = packages.len().max(1) as f64;
    for (i, p) in packages.iter().enumerate() {
        if stop() {
            break;
        }
        match install(p, effects, fetch) {
            Some(e) => out.failures.push(format!("{}: {e}", p.name)),
            None => out.installed += 1,
        }
        progress((i + 1) as f64 / n);
    }
    out
}

/// What the status line says after a batch.
pub fn batch_text(result: &BatchResult, asked: usize, dest: &Path) -> String {
    let mut text = format!(
        "{} of {asked} installed into {}",
        result.installed,
        dest.display()
    );
    if !result.failures.is_empty() {
        text += &format!("  |  failed: {}", result.failures.join("; "));
    }
    text
}
