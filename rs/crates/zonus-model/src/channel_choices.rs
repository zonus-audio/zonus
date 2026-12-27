//! How channels are named to a person (the labels of the C++ `ChannelChoices.h`; its menus come
//! with the app).

/// "3/4": the pair from `first` (0-based).
pub fn channel_pair_label(first: i32) -> String {
    format!("{}/{}", first + 1, first + 2)
}

/// "3", "3/4", "3-6": `count` channels from `first` (0-based), as a person numbers them.
pub fn channel_range_label(first: i32, count: i32) -> String {
    match count {
        ..=1 => (first + 1).to_string(),
        2 => channel_pair_label(first),
        _ => format!("{}-{}", first + 1, first + count),
    }
}

/// A channel count typed by a person: a whole number from `lowest` to `highest`, or 0 when the text
/// is not one. "6" is six; "6.5", "six" and anything out of range are refused rather than rounded
/// or clamped into a width nobody asked for.
pub fn channel_count_from_text(text: &str, lowest: i32, highest: i32) -> i32 {
    let t = text.trim();
    if t.is_empty() || !t.chars().all(|c| c.is_ascii_digit()) {
        return 0;
    }
    let digits = t.trim_start_matches('0');
    if digits.len() > 4 {
        return 0; // no count is that long
    }
    let n: i32 = digits.parse().unwrap_or(0);
    if (lowest..=highest).contains(&n) {
        n
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn labels_count_from_one() {
        assert_eq!(super::channel_range_label(2, 1), "3");
        assert_eq!(super::channel_range_label(2, 2), "3/4");
        assert_eq!(super::channel_range_label(2, 4), "3-6");
        assert_eq!(super::channel_range_label(0, 0), "1");
    }
}
