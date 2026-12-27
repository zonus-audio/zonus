//! Numbers read out of typed text, leniently: a number at the start, the rest ignored, and nothing
//! readable is 0. The parsers built on it rely on that.

pub fn contains_only(s: &str, chars: &str) -> bool {
    s.chars().all(|c| chars.contains(c))
}

pub fn contains_any_of(s: &str, chars: &str) -> bool {
    s.chars().any(|c| chars.contains(c))
}

/// Leading whitespace, an optional sign, then digits up to the first
/// non-digit; nothing readable is 0.
pub fn int_value(s: &str) -> i64 {
    let s = s.trim_start();
    let (neg, rest) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let mut v: i64 = 0;
    for c in rest.chars() {
        let Some(d) = c.to_digit(10) else { break };
        v = v.wrapping_mul(10).wrapping_add(i64::from(d));
    }
    if neg { -v } else { v }
}

/// The longest number at the start (after whitespace), the rest ignored;
/// nothing readable is 0.
pub fn double_value(s: &str) -> f64 {
    let b = s.trim_start().as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let digits = |i: &mut usize| {
        let from = *i;
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        *i - from
    };
    let mut n = digits(&mut i);
    if i < b.len() && b[i] == b'.' {
        i += 1;
        n += digits(&mut i);
    }
    if n == 0 {
        return 0.0;
    }
    let mantissa_end = i;
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        if digits(&mut j) > 0 {
            i = j;
        }
    }
    let text = std::str::from_utf8(&b[..i]).unwrap_or("0");
    text.parse()
        .or_else(|_| {
            std::str::from_utf8(&b[..mantissa_end])
                .unwrap_or("0")
                .parse()
        })
        .unwrap_or(0.0)
}

/// The nearest integer, ties to even.
pub fn round_to_int(v: f64) -> i32 {
    v.round_ties_even() as i32
}
