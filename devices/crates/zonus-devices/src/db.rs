//! Gains as decibels, in the words the C++ devices use (`sdk/ui/MixerStripMath.h`): the read-out of
//! a linear gain and its inverse for a typed one.

/// A linear gain as a read-out without a unit: "+3.0", "0.0", "-12.4", "-inf".
pub fn gain_db_label(linear: f64) -> String {
    let linear = linear as f32;
    if linear <= 1.0e-5 {
        return "-inf".into();
    }
    let db = 20.0 * linear.log10();
    if db.abs() < 0.05 {
        return "0.0".into();
    }
    format!("{}{db:.1}", if db > 0.0 { "+" } else { "" })
}

/// A typed read-out ("-6", "+2.9", "0.0 dB", "-inf") as a linear gain; `None` when it carries no
/// number, so the caller keeps the current value.
pub fn parse_db_to_gain(text: &str) -> Option<f64> {
    let s = text.trim().to_lowercase();
    if s.starts_with("-inf") {
        return Some(0.0);
    }
    let s = s.strip_suffix("db").unwrap_or(&s).trim();
    // The leading number, as the C++ `getDoubleValue` reads it: digits, a sign and a point.
    let end = s
        .char_indices()
        .take_while(|(i, c)| {
            c.is_ascii_digit() || *c == '.' || (*i == 0 && (*c == '-' || *c == '+'))
        })
        .last()
        .map_or(0, |(i, c)| i + c.len_utf8());
    if !s.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let db: f64 = s[..end].trim_start_matches('+').parse().unwrap_or(0.0);
    Some(10f64.powf(db / 20.0))
}

/// Decibels as a gain, in `f32`: silence at -100 dB and below.
pub fn db_to_gain(db: f32) -> f32 {
    if db > -100.0 {
        10.0f32.powf(db * 0.05)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_labels_are_the_cpp_ones() {
        assert_eq!(gain_db_label(1.0), "0.0");
        assert_eq!(gain_db_label(2.0), "+6.0");
        assert_eq!(gain_db_label(0.5), "-6.0");
        assert_eq!(gain_db_label(15.8489), "+24.0");
        assert_eq!(gain_db_label(0.0), "-inf");
        assert_eq!(
            gain_db_label(0.999),
            "-0.0".replace("-0.0", "0.0"),
            "a hair under unity reads 0.0, never -0.0"
        );
    }

    #[test]
    fn typed_read_outs_come_back_as_gains() {
        assert!((parse_db_to_gain("-6").unwrap() - 0.501_187).abs() < 1e-5);
        assert!((parse_db_to_gain("+2.9 dB").unwrap() - 1.396_368).abs() < 1e-5);
        assert_eq!(parse_db_to_gain("-inf"), Some(0.0));
        assert_eq!(parse_db_to_gain("loud"), None);
    }
}
