//! The order in which a person expects a list of names.

use std::cmp::Ordering;

/// What two names are compared by, piece by piece. The order of the variants is their sort order.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Token<'a> {
    Space,
    Symbol(char),
    /// Digits without leading zeros. The count comes first: more digits are a larger number.
    Number(usize, &'a str),
    Letter(char),
}

/// Compares names without regard to case and runs of ASCII digits by value. Names that differ only in
/// case or leading zeros are ordered by their code points, so only identical strings are equal.
pub fn compare(a: &str, b: &str) -> Ordering {
    tokens(a).cmp(tokens(b)).then_with(|| a.cmp(b))
}

fn tokens(text: &str) -> impl Iterator<Item = Token<'_>> {
    runs(text).flat_map(|run| {
        let (number, letters) = if run.starts_with(|c: char| c.is_ascii_digit()) {
            let digits = run.trim_start_matches('0');
            (Some(Token::Number(digits.len(), digits)), "")
        } else {
            (None, run)
        };
        let letters = letters.chars().flat_map(fold_case).map(|c| match c {
            ' ' => Token::Space,
            c if c.is_alphanumeric() => Token::Letter(c),
            c => Token::Symbol(c),
        });
        number.into_iter().chain(letters)
    })
}

/// Splits text into runs that are all ASCII digits or hold none.
fn runs(mut rest: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        let digits = rest.chars().next()?.is_ascii_digit();
        let end = rest
            .find(|c: char| c.is_ascii_digit() != digits)
            .unwrap_or(rest.len());
        let (run, tail) = rest.split_at(end);
        rest = tail;
        Some(run)
    })
}

/// Through upper case first, which joins letters with two lower-case forms (`σ`, `ς`).
fn fold_case(c: char) -> impl Iterator<Item = char> {
    c.to_uppercase().flat_map(char::to_lowercase)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_sorted(names: &[&str]) {
        for (i, a) in names.iter().enumerate() {
            for (j, b) in names.iter().enumerate() {
                assert_eq!(compare(a, b), i.cmp(&j), "{a:?} and {b:?}");
            }
        }
    }

    #[test]
    fn numbers_by_value() {
        assert_sorted(&["Bank 1", "Bank 2", "Bank 10", "Bank 10a", "Bank 11"]);
        assert_sorted(&["v1.2", "v1.10", "v2.0"]);
        assert_sorted(&[
            "99999999999999999999999999999999999998",
            "99999999999999999999999999999999999999",
            "100000000000000000000000000000000000000",
        ]);
    }

    #[test]
    fn leading_zeros_do_not_count() {
        assert_sorted(&["6", "007", "07", "7", "08", "8"]);
        assert_sorted(&["a07a", "a7b", "a07c"]);
        assert_sorted(&["a", "a0", "a00", "a1"]);
    }

    #[test]
    fn case_does_not_count() {
        assert_sorted(&["Alpha", "alpha", "BETA", "beta", "Gamma"]);
        assert_sorted(&["Éa", "éb", "Éc"]);
        assert_sorted(&["ΟΔΟΣ 1", "οδος 2", "ΟΔΟΣ 3"]);
    }

    #[test]
    fn spaces_then_punctuation_then_digits_then_letters() {
        assert_sorted(&["", "a", "a b", "a-b", "a_b", "a1", "ab"]);
        assert_sorted(&[" x", "\tx", "!x", "~x", "0x", "x"]);
    }

    #[test]
    fn is_a_total_order() {
        let parts = ["", "0", "00", "1", "a", "A", " ", "-", "ß", "ss", "İ", "٣"];
        let mut names: Vec<String> = Vec::new();
        for a in parts {
            for b in parts {
                names.push(format!("{a}{b}"));
            }
        }
        names.sort();
        names.dedup();
        for a in &names {
            for b in &names {
                let ab = compare(a, b);
                assert_eq!(ab, compare(b, a).reverse());
                assert_eq!(ab == Ordering::Equal, a == b);
                if ab == Ordering::Less {
                    for c in names.iter().filter(|c| compare(b, c) == Ordering::Less) {
                        assert_eq!(compare(a, c), Ordering::Less, "{a:?} {b:?} {c:?}");
                    }
                }
            }
        }
    }
}
