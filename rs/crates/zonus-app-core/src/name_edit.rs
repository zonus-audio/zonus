//! What a typed name becomes (the C++ `model/NameEdit`). The
//! project's setters apply it, not the fields that collect the text, so every way in obeys it.

/// Trimmed (whitespace at the ends only ever gets there by accident); None when nothing is left,
/// because an object nobody can read the name of cannot be found again -- and refused rather than
/// replaced, so the caller keeps the old name.
pub fn accepted(typed: &str) -> Option<String> {
    let t = typed.trim();
    (!t.is_empty()).then(|| t.to_string())
}

/// The same for a name whose EMPTY value means something (a comp chip shows its letter, a marker
/// is a bare flag): only the trim applies.
pub fn trimmed_allowing_empty(typed: &str) -> String {
    typed.trim().to_string()
}

/// A name to offer for something about to be made: `base`, else `base 2`, `base 3`... the first
/// none of `taken` is. Only a suggestion.
pub fn first_free(base: &str, taken: &[String]) -> String {
    if !taken.iter().any(|t| t == base) {
        return base.to_string();
    }
    (2..)
        .map(|n| format!("{base} {n}"))
        .find(|c| !taken.contains(c))
        .unwrap()
}
