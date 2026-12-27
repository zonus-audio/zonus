//! What a `Value` converts to and what it equals.

use zonus_box::{Object, Uuid, Value, uuid_from_str, uuid_to_string};

#[test]
fn numbers_and_bools_convert_among_themselves() {
    let read = |v: Value| (v.to_double(), v.to_int(), v.to_int64(), v.to_bool());
    assert_eq!(read(3.into()), (3.0, 3, 3, true));
    assert_eq!(read(0.into()), (0.0, 0, 0, false));
    assert_eq!(read(2.9.into()), (2.9, 2, 2, true));
    assert_eq!(read((-2.9).into()), (-2.9, -2, -2, true));
    assert_eq!(read(0.25.into()), (0.25, 0, 0, true));
    assert_eq!(read(true.into()), (1.0, 1, 1, true));
    assert_eq!(read(false.into()), (0.0, 0, 0, false));

    let far = 5_000_000_000_i64;
    assert_eq!(read(far.into()), (5e9, i32::MAX, far, true));
    assert_eq!(read((-far).into()), (-5e9, i32::MIN, -far, true));
    assert_eq!(read(1e300.into()), (1e300, i32::MAX, i64::MAX, true));
    assert_eq!(read((-1e300).into()), (-1e300, i32::MIN, i64::MIN, true));
    assert_eq!(Value::from(f64::NAN).to_int64(), 0);
}

#[test]
fn text_is_no_number_and_a_number_no_text() {
    for v in [
        Value::Void,
        "12".into(),
        "true".into(),
        vec![Value::from(1)].into(),
        Object::new().with("a", 1).into(),
    ] {
        let read = (v.to_double(), v.to_int(), v.to_int64(), v.to_bool());
        assert_eq!(read, (0.0, 0, 0, false), "{v:?}");
    }
    assert_eq!(Value::from("12").to_text(), "12");
    for v in [Value::Void, 12.into(), 1.5.into(), true.into()] {
        assert_eq!(v.to_text(), "", "{v:?}");
    }
}

#[test]
fn both_integers_are_one_type() {
    assert_eq!(Value::from(7_i32), Value::from(7_i64));
}

#[test]
fn equality_is_exact_at_every_depth() {
    let wrap = |v: Value| Value::from(vec![Object::new().with("a", v).into()]);
    let differ = [
        Value::Void,
        false.into(),
        0.into(),
        0.0.into(),
        (-0.0).into(),
        "".into(),
        "0".into(),
        Vec::<Value>::new().into(),
        Object::new().into(),
        Object::new().with("a", 1).with("b", 2).into(),
        Object::new().with("b", 2).with("a", 1).into(),
    ];
    for (i, a) in differ.iter().enumerate() {
        for (j, b) in differ.iter().enumerate() {
            assert_eq!(a == b, i == j, "{a:?} and {b:?}");
            assert_eq!(wrap(a.clone()) == wrap(b.clone()), i == j);
        }
    }
    assert_eq!(Value::from(f64::NAN), Value::from(f64::NAN));
}

#[test]
fn an_id_is_32_hex_digits_with_or_without_dashes() {
    let id = Uuid::new_v4();
    assert_eq!(uuid_from_str(&uuid_to_string(id)), id);
    assert_eq!(uuid_from_str(&id.to_string()), id);
    assert_eq!(uuid_from_str(&id.to_string().to_uppercase()), id);
    let plain = uuid_to_string(id);
    for text in [
        "",
        "01",
        &plain[1..],
        &format!("{plain}0"),
        &format!(" {plain}"),
        &format!("{{{id}}}"),
        &format!("urn:uuid:{id}"),
        &format!("g{}", &plain[1..]),
        &format!("{plain}----"),
        "čččččččččččččččč",
    ] {
        assert_eq!(uuid_from_str(text), Uuid::nil(), "{text:?}");
    }
}
