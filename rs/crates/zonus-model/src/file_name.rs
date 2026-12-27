//! A name a person typed, made usable as a file name on every system.

const MAX_CHARS: usize = 120;
const MAX_BYTES: usize = 240;
const FALLBACK: &str = "Untitled";

/// `name`, without extension, as a file name for macOS, Linux and Windows. Characters that are not
/// allowed become `_`.
pub fn for_file(name: &str) -> String {
    let clean: String = name
        .trim()
        .chars()
        .map(|c| if is_forbidden(c) { '_' } else { c })
        .collect();
    let mut fitted = fit(&clean).to_string();
    // Checked after the cut, which can leave a device name behind.
    if let Some(end) = device_name_end(&fitted) {
        fitted.insert(end, '_');
        fitted = fit(&fitted).to_string();
    }
    if fitted.is_empty() {
        FALLBACK.to_string()
    } else {
        fitted
    }
}

fn is_forbidden(c: char) -> bool {
    c.is_control() || r#"/\:*?"<>|"#.contains(c)
}

/// Cuts to both limits, then drops the spaces and dots left at the end.
fn fit(name: &str) -> &str {
    let end = name
        .char_indices()
        .map(|(start, c)| start + c.len_utf8())
        .take(MAX_CHARS)
        .take_while(|end| *end <= MAX_BYTES)
        .last()
        .unwrap_or(0);
    name[..end].trim_end_matches(|c: char| c == '.' || c.is_whitespace())
}

/// Where a reserved Windows device name at the start ends. Windows reserves it with any extension too,
/// so the part before the first dot decides.
fn device_name_end(name: &str) -> Option<usize> {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let is_named = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"]
        .iter()
        .any(|device| stem.eq_ignore_ascii_case(device));
    let is_port = || {
        let mut chars = stem.chars();
        let port = chars.next_back();
        let kind = chars.as_str();
        (kind.eq_ignore_ascii_case("COM") || kind.eq_ignore_ascii_case("LPT"))
            && port.is_some_and(|c| c.is_ascii_digit() || "¹²³".contains(c))
    };
    (is_named || is_port()).then_some(stem.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_names_stay() {
        for name in [
            "My Song",
            "v1.2 (final)",
            "Příliš žluťoučký kůň",
            "音楽 🎹",
            ".hidden",
            "Console",
        ] {
            assert_eq!(for_file(name), name);
        }
    }

    #[test]
    fn forbidden_characters_are_replaced() {
        assert_eq!(for_file("AC/DC"), "AC_DC");
        assert_eq!(for_file(r#"a/b\c:d*e?f"g<h>i|j"#), "a_b_c_d_e_f_g_h_i_j");
        assert_eq!(for_file("a\nb\0c\u{7f}d\u{85}e"), "a_b_c_d_e");
    }

    #[test]
    fn ends_are_trimmed() {
        assert_eq!(for_file("  Song  "), "Song");
        assert_eq!(for_file("Song. . ."), "Song");
        assert_eq!(for_file("\tSong\n"), "Song");
    }

    #[test]
    fn never_empty() {
        for name in ["", "   ", ".", "..", " . . ", "\n"] {
            assert_eq!(for_file(name), "Untitled", "{name:?}");
        }
    }

    #[test]
    fn device_names_are_avoided() {
        for (name, expected) in [
            ("CON", "CON_"),
            ("nul", "nul_"),
            ("Aux.mix", "Aux_.mix"),
            ("prn .x", "prn_ .x"),
            ("com1", "com1_"),
            ("LPT9", "LPT9_"),
            ("COM²", "COM²_"),
            ("conin$", "conin$_"),
            ("COM10", "COM10"),
            ("COM", "COM"),
            ("Aux 1", "Aux 1"),
        ] {
            assert_eq!(for_file(name), expected);
        }
    }

    #[test]
    fn length_is_limited() {
        assert_eq!(for_file(&"a".repeat(500)), "a".repeat(120));
        assert_eq!(for_file(&"é".repeat(500)), "é".repeat(120));
        assert_eq!(for_file(&"漢".repeat(500)), "漢".repeat(80));
        assert_eq!(for_file(&format!("a{}", "🎹".repeat(99))).len(), 237);
        assert_eq!(
            for_file(&format!("{} . b", "a".repeat(118))),
            "a".repeat(118)
        );
    }

    #[test]
    fn device_names_and_the_limit_together() {
        assert_eq!(for_file(&format!("CON{}x", " ".repeat(200))), "CON_");
        let long = for_file(&format!("CON.{}", "x".repeat(200)));
        assert_eq!(long, format!("CON_.{}", "x".repeat(115)));
    }

    #[test]
    fn a_result_is_its_own_result() {
        for name in ["a/b", " CON ", "x. ", "", "nul.txt"] {
            let once = for_file(name);
            assert_eq!(for_file(&once), once);
        }
    }
}
