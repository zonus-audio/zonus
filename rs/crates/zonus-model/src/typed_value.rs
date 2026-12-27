//! A number or a time signature somebody typed, or nothing when it is not one (the C++
//! `TypedValue.h`): a typo that moves something somewhere real is worse than one that does nothing.

use crate::import::rpp::double_value;
use crate::timeline::TimeSignature;

fn is_white(c: char) -> bool {
    c == ' ' || ('\t'..='\r').contains(&c)
}

/// A sign, digits, one decimal point (a comma serving as one) and anything after: "120 bpm",
/// "-6 dB", "12,5". Nothing for no digits, or text not beginning with a number.
pub fn number(text: &str) -> Option<f64> {
    let t: String = text.trim_matches(is_white).replace(',', ".");
    let chars: Vec<char> = t.chars().collect();
    let mut i = 0;
    if matches!(chars.first(), Some('+' | '-')) {
        i += 1;
    }
    let (mut digits, mut point) = (0, false);
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            digits += 1;
        } else if chars[i] == '.' && !point {
            point = true;
        } else {
            break;
        }
        i += 1;
    }
    (digits > 0).then(|| double_value(&chars[..i].iter().collect::<String>()))
}

/// "7/8", or "7 8" or "7:8": two whole numbers of at least one. A number too large for the
/// model is no signature (C++ wrapped it, so "4294967300/4" became 4/4).
pub fn time_signature(text: &str) -> Option<TimeSignature> {
    let numbers: Vec<&str> = text
        .trim_matches(is_white)
        .split(['/', ':', ' '])
        .filter(|p| !p.is_empty())
        .collect();
    let [n, d] = numbers[..] else {
        return None;
    };
    let whole = |n: &str| {
        n.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| n.parse::<i32>().ok())
            .flatten()
            .filter(|n| *n >= 1)
    };
    Some(TimeSignature {
        numerator: whole(n)?,
        denominator: whole(d)?,
    })
}

/// A number as a field shows it: up to `decimals` places, without the zeros nobody typed.
pub fn shown(value: f64, decimals: usize) -> String {
    let mut s = format!("{value:.decimals$}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_numbers_and_signatures() {
        assert_eq!(number(" 120 bpm"), Some(120.0));
        assert_eq!(number("-6 dB"), Some(-6.0));
        assert_eq!(number("12,5"), Some(12.5));
        assert_eq!(number("abc"), None);
        assert_eq!(number("-"), None);
        assert_eq!(
            time_signature("7/8").map(|s| (s.numerator, s.denominator)),
            Some((7, 8))
        );
        assert!(time_signature("7 8").is_some() && time_signature("7:8").is_some());
        assert!(time_signature("0/4").is_none() && time_signature("7/8/2").is_none());
        assert!(time_signature("4294967300/4").is_none() && time_signature("4/+4").is_none());
        assert_eq!(shown(120.0, 2), "120");
        assert_eq!(shown(97.75, 2), "97.75");
        assert_eq!(shown(120.5, 3), "120.5");
    }
}
