//! Graph comparison: equal JSON, **key order and number types included** (both are part of
//! the document). Read with `zonus_box::json`: `1` and `1.0` are different.

use zonus_box::{Value, json};

/// The first place two JSON values differ, as a path like `graph.boxes[3].props.gain`, with both
/// sides; `None` when they are equal including key order.
pub fn first_difference(a: &Value, b: &Value) -> Option<String> {
    diff(a, b, "")
}

fn diff(a: &Value, b: &Value, path: &str) -> Option<String> {
    let here = if path.is_empty() {
        "<root>".to_string()
    } else {
        path.to_string()
    };
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let kx: Vec<&str> = x.keys().collect();
            let ky: Vec<&str> = y.keys().collect();
            if kx != ky {
                return Some(format!(
                    "{here}: keys differ\n    first:  {kx:?}\n    second: {ky:?}"
                ));
            }
            x.iter()
                .zip(y.iter())
                .find_map(|((k, v), (_, w))| diff(v, w, &join(path, k)))
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                return Some(format!("{here}: array length {} and {}", x.len(), y.len()));
            }
            x.iter()
                .zip(y.iter())
                .enumerate()
                .find_map(|(i, (p, q))| diff(p, q, &format!("{path}[{i}]")))
        }
        // Doubles bit for bit; every other scalar by type and value, so an Int against a Double is
        // a difference even when the numbers agree.
        (Value::Double(x), Value::Double(y)) => {
            (x.to_bits() != y.to_bits()).then(|| format!("{here}: {a} and {b}"))
        }
        _ => (a != b).then(|| {
            format!(
                "{here}: {a} ({:?}) and {b} ({:?})",
                a.value_type(),
                b.value_type()
            )
        }),
    }
}

fn join(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_string()
    } else {
        format!("{path}.{key}")
    }
}

pub fn compare_files(first: &str, second: &str) -> Result<bool, String> {
    let read = |p: &str| -> Result<Value, String> {
        let text = std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"))?;
        json::parse(&text).map_err(|e| format!("{p}: {e}"))
    };
    let (a, b) = (read(first)?, read(second)?);
    match first_difference(&a, &b) {
        None => {
            println!("graph EQUAL  {first}  {second}");
            Ok(true)
        }
        Some(d) => {
            println!("graph DIFFERENT  {first}  {second}\n  first difference at {d}");
            Ok(false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Value {
        json::parse(s).unwrap()
    }

    #[test]
    fn equal_documents_have_no_difference() {
        let a = v(r#"{"graph":{"boxes":[{"id":"a","x":1.5}]},"n":2}"#);
        assert_eq!(first_difference(&a, &a.clone()), None);
    }

    #[test]
    fn key_order_is_a_difference() {
        let d = first_difference(&v(r#"{"a":1,"b":2}"#), &v(r#"{"b":2,"a":1}"#)).unwrap();
        assert!(d.starts_with("<root>: keys differ"), "{d}");
    }

    #[test]
    fn the_path_names_the_first_differing_leaf() {
        let d = first_difference(
            &v(r#"{"boxes":[{"g":0.5},{"g":1.0}]}"#),
            &v(r#"{"boxes":[{"g":0.5},{"g":1.25}]}"#),
        )
        .unwrap();
        assert_eq!(d, "boxes[1].g: 1.0 and 1.25");
    }

    #[test]
    fn integer_and_float_forms_are_compared_by_value_bits() {
        assert!(first_difference(&v("[1.0]"), &v("[1.0000000000000002]")).is_some());
        assert_eq!(first_difference(&v("[3]"), &v("[3]")), None);
    }

    #[test]
    fn an_int_against_a_double_is_a_difference() {
        let d = first_difference(&v("[1]"), &v("[1.0]")).unwrap();
        assert_eq!(d, "[0]: 1 (Int) and 1.0 (Double)");
    }
}
