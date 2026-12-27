//! The JSON text of `docs/project-format.md`: what is written, what is read back and what is refused.

use zonus_box::json::{self, MAX_DEPTH, ParseError, Spacing};
use zonus_box::{Object, Value};

fn compact(v: &Value) -> String {
    json::to_string(v, Spacing::Compact)
}

fn refused(text: &str) -> ParseError {
    match json::parse(text) {
        Ok(v) => panic!("{text:?} was read as {v:?}"),
        Err(e) => e,
    }
}

/// Written both ways and read back, the value is the same to the bit.
fn round_trips(v: &Value) {
    for spacing in [Spacing::Compact, Spacing::Pretty] {
        let text = json::to_string(v, spacing);
        assert_eq!(&json::parse(&text).unwrap(), v, "{text}");
    }
}

/// xorshift64*: the same patterns in every run.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
}

#[test]
fn doubles_survive_to_the_bit() {
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    let patterns = (0..200_000).map(|_| f64::from_bits(random.next()));
    let edges = [
        0.0,
        -0.0,
        1.0,
        0.1,
        1e-7,
        48000.0,
        1e15,
        1e16,
        1e17,
        1e21,
        1e23,
        9007199254740993.0,
        9223372036854775808.0,
        18446744073709551616.0,
        f64::MAX,
        f64::MIN,
        f64::MIN_POSITIVE,
        f64::MIN_POSITIVE.next_down(),
        f64::from_bits(1),
        f64::EPSILON,
        std::f64::consts::PI,
    ];
    let all: Vec<f64> = patterns
        .filter(|d| d.is_finite())
        .chain(edges)
        .chain(edges.map(|d| -d))
        .collect();
    for d in &all {
        let text = compact(&Value::Double(*d));
        assert!(
            text.contains(['.', 'e']),
            "a double has a point or an exponent: {text}"
        );
        let Value::Double(back) = json::parse(&text).unwrap() else {
            panic!("{text} did not come back as a double");
        };
        assert_eq!(back.to_bits(), d.to_bits(), "{text}");
        // The shortest text that identifies the number: the standard library's has as many digits.
        let digits = |s: &str| {
            let s = s.split('e').next().unwrap().replace(['.', '-'], "");
            s.trim_matches('0').len()
        };
        assert_eq!(digits(&text), digits(&format!("{d:e}")), "{text}");
    }
    round_trips(&all.into_iter().map(Value::from).collect());
}

/// Text with more digits than a double has, close to halfway between two of them.
#[test]
fn a_long_number_is_rounded_to_the_nearest_double() {
    for text in [
        "2.2250738585072011e-308",
        "2.4703282292062328e-324",
        "7.2057594037927933e16",
        "9007199254740993.0",
        "1.00000000000000011102230246251565404236316680908203125",
        "1.00000000000000011102230246251565404236316680908203124",
        "0.500000000000000166533453693773481063544750213623046875",
    ] {
        let nearest: f64 = text.parse().unwrap();
        assert_eq!(json::parse(text), Ok(Value::Double(nearest)), "{text}");
    }
}

#[test]
fn doubles_are_written_as_the_format_shows() {
    let texts = [48000.0, 0.1, 1e-7, 0.0, -0.0, 1.0].map(|d: f64| compact(&d.into()));
    assert_eq!(texts, ["48000.0", "0.1", "1e-7", "0.0", "-0.0", "1.0"]);
}

#[test]
fn integers_stay_integers_to_the_limits_of_64_bits() {
    let limits = [0, 1, -1, i64::from(i32::MAX) + 1, i64::MAX, i64::MIN];
    for i in limits {
        assert_eq!(compact(&i.into()), i.to_string());
        assert_eq!(json::parse(&i.to_string()), Ok(Value::Int(i)));
    }
    round_trips(&limits.into_iter().map(Value::from).collect());
    assert_eq!(json::parse("-0"), Ok(Value::Int(0)), "no point: an integer");
    assert_eq!(
        json::parse("[-0, -0.0,-0]").unwrap(),
        [0.into(), (-0.0).into(), 0.into()].into_iter().collect()
    );
    assert_eq!(json::parse("1e2"), Ok(Value::Double(100.0)));
    assert_eq!(
        json::parse(r#""-0""#),
        Ok("-0".into()),
        "text is left alone"
    );

    for text in [
        "9223372036854775808",
        "-9223372036854775809",
        "18446744073709551616",
        "123456789012345678901234567890",
        "-123456789012345678901234567890",
    ] {
        let e = refused(&format!("[1,\n  {text}]"));
        assert_eq!((e.line, e.column), (2, 3), "{e}");
        assert!(e.message.contains("64 signed bits"), "{e}");
        assert!(
            json::parse(&format!("{text}.0")).unwrap().is_double(),
            "the same number with a point is a double"
        );
    }
}

#[test]
fn a_number_outside_the_doubles_is_refused() {
    refused("1e999");
    refused("NaN");
    refused("Infinity");
}

#[test]
fn text_survives_with_its_escapes() {
    let hard = "quote \" slash \\ / tab \t line \n return \r nul \0 bell \u{7} del \u{7f} \
                čšž 日本 🎛️ \u{10ffff} \u{2028} \u{feff}";
    round_trips(&hard.into());
    round_trips(&Object::new().with(hard, hard).into());
    assert_eq!(
        json::parse(r#""\u0041\u010d\ud83c\udf9b\/\b\f""#),
        Ok("Ač🎛/\u{8}\u{c}".into())
    );
    refused(r#""\ud83c""#);
    refused("\"a\nb\"");
    refused(r#""\x""#);
}

#[test]
fn the_two_layouts() {
    let v = json::parse(r#" {"b": [1, 2.0, {}], "a": {"x": null, "y": []}, "c": true} "#).unwrap();
    assert_eq!(
        compact(&v),
        r#"{"b":[1,2.0,{}],"a":{"x":null,"y":[]},"c":true}"#
    );
    assert_eq!(
        json::to_string(&v, Spacing::Pretty),
        "{\n  \"b\": [\n    1,\n    2.0,\n    {}\n  ],\n  \"a\": {\n    \"x\": null,\n    \
         \"y\": []\n  },\n  \"c\": true\n}"
    );
    round_trips(&v);
}

#[test]
fn line_ends_of_any_system_are_read() {
    let v = json::parse("{\r\n  \"a\": 1,\r\n  \"b\": [\r\n    2\r\n  ]\r\n}\r\n").unwrap();
    assert_eq!(compact(&v), r#"{"a":1,"b":[2]}"#);
}

#[test]
fn a_repeated_name_is_refused() {
    let e = refused("{\"a\": 1,\n \"b\": 2,\n \"a\": 3}");
    assert!(e.message.contains("\"a\""), "{e}");
    assert_eq!(e.line, 3, "{e}");
    refused(r#"[{"x": {"a": 1, "\u0061": 1}}]"#);

    // The same in an object large enough to be looked up another way.
    let many = |last: &str| {
        let names: Vec<String> = (0..500).map(|i| format!("\"n{i}\": {i}")).collect();
        format!("{{{}, \"{last}\": 0}}", names.join(", "))
    };
    assert_eq!(
        json::parse(&many("other"))
            .unwrap()
            .as_object()
            .unwrap()
            .len(),
        501
    );
    for repeated in ["n0", "n23", "n24", "n25", "n499"] {
        refused(&many(repeated));
    }
    json::parse(r#"{"a": {"a": 1}, "b": {"a": 1}}"#).expect("each object has its own names");
}

#[test]
fn what_is_not_one_document_is_refused() {
    for text in [
        "",
        "  \n",
        "{",
        "[1,]",
        "[1 2]",
        "{\"a\"}",
        "{a: 1}",
        "'a'",
        "1 2",
        "{} x",
        "tru",
        "01",
        "-",
        "1.",
        ".5",
        "+1",
        "[}",
        "\"",
        "\"\\",
        "\u{feff}{}",
        "// c\n1",
    ] {
        refused(text);
        assert!(json::parse_or_void(text).is_void());
    }
    assert_eq!(json::parse_or_void("[1]"), json::parse("[1]").unwrap());
    assert_eq!(json::parse("null"), Ok(Value::Void));
}

#[test]
fn an_error_says_where() {
    let e = refused("{\n  \"a\": 1,\n  \"b\": x\n}");
    assert_eq!((e.line, e.column), (3, 8), "{e}");
    assert!(!e.message.contains("line"), "the place is not in it: {e:?}");
    assert_eq!(e.to_string(), format!("{} (line 3, column 8)", e.message));
    let _: &dyn std::error::Error = &e;
}

/// Arrays and objects in turn, `levels` of them.
fn nested(levels: usize) -> Value {
    (0..levels).fold(Value::Void, |v, i| {
        if i % 2 == 0 {
            vec![v].into()
        } else {
            Object::new().with("c", v).into()
        }
    })
}

/// The number of levels the limit allows is written and read on half the stack a thread gets, so
/// a caller some way down its own still fits.
#[test]
fn the_limit_fits_half_a_thread_stack() {
    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(|| {
            round_trips(&nested(MAX_DEPTH));
            let text = compact(&nested(MAX_DEPTH));
            assert_eq!(text, format!("{}", nested(MAX_DEPTH)));
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn deeper_nesting_is_refused_before_it_is_followed() {
    let e = refused(&format!(
        "{}{}",
        "[".repeat(MAX_DEPTH + 1),
        "]".repeat(MAX_DEPTH + 1)
    ));
    assert_eq!((e.line, e.column), (1, MAX_DEPTH + 1), "{e}");
    refused(&"[".repeat(5_000_000));
    refused(&"{\"a\":".repeat(1_000_000));
    // Brackets side by side or in text are not nesting.
    json::parse(&format!("[{}[]]", "[],".repeat(5000))).unwrap();
    json::parse(&format!("[\"\\\"{}\"]", "[".repeat(5000))).unwrap();
}

#[test]
#[cfg_attr(debug_assertions, should_panic(expected = "cannot be stored"))]
fn a_double_that_is_not_finite_is_never_stored() {
    let v: Value = [f64::NAN, f64::INFINITY]
        .map(Value::from)
        .into_iter()
        .collect();
    assert_eq!(compact(&v), "[null,null]");
}

#[test]
#[cfg_attr(debug_assertions, should_panic(expected = "nested deeper"))]
fn what_the_reader_would_refuse_is_not_written() {
    json::parse(&compact(&nested(MAX_DEPTH + 5))).unwrap();
}
