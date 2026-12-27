//! The state of a built-in device (`docs/project-format.md`): a JSON object with the device's
//! parameters and, under `extra`, what it keeps beyond them.

use zonus_box::{Value, json};

/// The object in `state`; `None` when the bytes are not a built-in device's state.
fn parse(state: &[u8]) -> Option<Value> {
    let doc = json::parse(std::str::from_utf8(state).ok()?).ok()?;
    (doc.get("format").to_text() == "zonus-device-state").then_some(doc)
}

/// Whether `state` holds parameters and nothing beyond them. A project keeps the parameters one by
/// one, so such a state need not be kept. False for bytes that are not a built-in device's state.
pub fn only_params(state: &[u8]) -> bool {
    parse(state).is_some_and(|doc| {
        doc.get("extra")
            .as_object()
            .is_none_or(|extra| extra.is_empty())
    })
}

/// What `state` holds under `extra`, by name; null when it has nothing there.
pub fn extra(state: &[u8], name: &str) -> Value {
    parse(state).map_or(Value::Void, |doc| doc.get("extra").get(name).clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_with_something_beyond_its_parameters_is_told_apart() {
        let state = |extra: &str| {
            format!(
                r#"{{"format":"zonus-device-state","version":1,"device":"irplayer","parameters":{{"mix":0.5}}{extra}}}"#
            )
        };
        let with = state(r#","extra":{"model":"plexi"}"#);
        assert!(only_params(state("").as_bytes()));
        assert!(only_params(state(r#","extra":{}"#).as_bytes()));
        assert!(!only_params(with.as_bytes()));
        assert_eq!(extra(with.as_bytes(), "model").to_text(), "plexi");
        assert!(extra(with.as_bytes(), "impulse").is_void());
        for other in [&b""[..], b"{}", b"gain=1", b"\xff\x00"] {
            assert!(!only_params(other), "not a device state");
        }
    }
}
