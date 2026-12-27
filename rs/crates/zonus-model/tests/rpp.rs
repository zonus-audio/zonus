//! RPP syntax (`Tests_RppFile.cpp`): text into a node tree, on real REAPER output.

use zonus_model::import::rpp::{self, MAX_NESTING_DEPTH, Node};

fn parse(text: &str) -> Node {
    rpp::parse(text).expect("parses")
}

#[test]
fn a_real_project_header_nests_three_deep() {
    let doc = parse(
        r#"<REAPER_PROJECT 0.1 "7.61/macOS-arm64" 2147483647 0
  SAMPLERATE 48000 0 0
  TEMPO 120.00000000000000 4 4
  <TRACK {010F6508-D16E-4DA0-BE44-E8F3C39D6314}
    NAME "Drum bus"
    VOLPAN 0.5 -0.25 -1 -1 1
    <ITEM
      POSITION 2.5
      LENGTH 10.25
      <SOURCE WAVE
        FILE "audio/kick.wav"
      >
    >
  >
>
"#,
    );
    assert_eq!(doc.children.len(), 1);
    let project = doc.child("REAPER_PROJECT").unwrap();
    assert!(project.is_chunk);
    assert_eq!(project.values.len(), 4);
    assert_eq!(project.text(1), Some("7.61/macOS-arm64"));
    assert_eq!(project.integer_of("SAMPLERATE", 0, 0), 48000);
    assert_eq!(project.number_of("TEMPO", 0, 0.0), 120.0);
    assert_eq!(
        (
            project.integer_of("TEMPO", 1, 0),
            project.integer_of("TEMPO", 2, 0)
        ),
        (4, 4)
    );
    let track = project.child("TRACK").unwrap();
    assert_eq!(
        track.text(0),
        Some("{010F6508-D16E-4DA0-BE44-E8F3C39D6314}")
    );
    assert_eq!(track.text_of("NAME", 0, ""), "Drum bus");
    assert_eq!(track.number_of("VOLPAN", 0, 0.0), 0.5);
    assert_eq!(track.number_of("VOLPAN", 1, 0.0), -0.25);
    let item = track.child("ITEM").unwrap();
    assert_eq!(item.number_of("POSITION", 0, 0.0), 2.5);
    let source = item.child("SOURCE").unwrap();
    assert_eq!(source.text(0), Some("WAVE"));
    assert_eq!(source.text_of("FILE", 0, ""), "audio/kick.wav");
    assert_eq!(source.line, 10);
}

#[test]
fn quoting_has_three_quotes_and_no_escapes() {
    let doc = parse(
        "<X\n  A \"double quoted\"\n  B 'has a \" inside'\n  C `has a \" and a ' inside`\n  D unquoted\n  E \"\"\n  F 5.50\n>\n",
    );
    let x = doc.child("X").unwrap();
    assert_eq!(x.text_of("A", 0, ""), "double quoted");
    assert_eq!(x.text_of("B", 0, ""), "has a \" inside");
    assert_eq!(x.text_of("C", 0, ""), "has a \" and a ' inside");
    assert_eq!(x.text_of("D", 0, ""), "unquoted");
    let e = x.child("E").unwrap();
    assert_eq!(e.values, [""], "an empty \"\" is a positional value");
    assert_eq!(x.text_of("F", 0, ""), "5.50");
}

#[test]
fn surplus_and_missing_fields_default() {
    let doc = parse("<T\n  VOLPAN 1 0 -1 -1 1\n>\n");
    let t = doc.child("T").unwrap();
    assert_eq!(t.number_of("VOLPAN", 4, -99.0), 1.0);
    assert_eq!(t.number_of("VOLPAN", 7, -99.0), -99.0);
    assert_eq!(t.number_of("NOSUCHKEY", 0, 42.0), 42.0);
    assert!(t.flag_of("VOLPAN", 0, false));
}

#[test]
fn order_is_data() {
    let doc = parse(
        "<ITEM\n  NAME \"take one\"\n  <SOURCE WAVE\n    FILE \"one.wav\"\n  >\n  NAME \"take two\"\n  <SOURCE WAVE\n    FILE \"two.wav\"\n  >\n>\n",
    );
    let item = doc.child("ITEM").unwrap();
    assert_eq!(item.children.len(), 4);
    assert!(item.children[0].name == "NAME" && item.children[1].is_chunk);
    assert_eq!(item.children[2].text(0), Some("take two"));
    assert_eq!(item.all_children("NAME").count(), 2);
    assert_eq!(
        item.text_of("NAME", 0, ""),
        "take one",
        "child() is the first match"
    );
    assert_eq!(item.children[3].text_of("FILE", 0, ""), "two.wav");
}

#[test]
fn raw_lines_crlf_several_top_level_chunks_and_blobs() {
    let doc = parse("<NOTES\n  |a note with \"quotes\" and a > in it\n>\n");
    let notes = doc.child("NOTES").unwrap();
    assert_eq!(
        notes.children[0].name,
        "|a note with \"quotes\" and a > in it"
    );

    let doc = parse("<TRACK\r\n  NAME A\r\n>\r\n<TRACK\r\n  NAME B\r\n>\r\n");
    let tracks: Vec<_> = doc.all_children("TRACK").collect();
    assert_eq!(tracks.len(), 2);
    assert_eq!(tracks[1].text_of("NAME", 0, ""), "B");
    let doc = parse("<T\r  NAME C\r>");
    assert_eq!(
        doc.child("T").unwrap().text_of("NAME", 0, ""),
        "C",
        "a lone \\r ends a line too"
    );

    let doc = parse(
        "<VST \"VST: ReaComp (Cockos)\" reacomp.dll 0 \"\" 1919247213\n  bWNlcu9e7f4EAAAAAQAAAAAAAAACAAAAAAAAAAQ==\n>\n",
    );
    let vst = doc.child("VST").unwrap();
    assert_eq!(vst.text(0), Some("VST: ReaComp (Cockos)"));
    assert_eq!((vst.text(3), vst.text(4)), (Some(""), Some("1919247213")));
    assert_eq!(vst.children.len(), 1);
}

#[test]
fn failures_name_their_line() {
    let e = rpp::parse("<T\n  NAME \"never closed\n>\n").unwrap_err();
    assert!(e.contains("line 2"), "{e}");
    let e = rpp::parse("<T\n>\n>\n").unwrap_err();
    assert!(e.contains("line 3"), "{e}");
    let e = rpp::parse("<REAPER_PROJECT 0.1\n  <TRACK\n    NAME A\n").unwrap_err();
    assert!(e.contains("TRACK") && e.contains("line 2"), "{e}");
    let deep = "<C\n".repeat(MAX_NESTING_DEPTH + 2);
    assert!(rpp::parse(&deep).is_err());
    assert!(parse("").children.is_empty());
}

#[test]
fn numbers_read_from_the_start_of_a_text() {
    assert_eq!(rpp::int_value("  -42x"), -42);
    assert_eq!(rpp::int_value("+7"), 0, "no plus sign");
    assert_eq!(
        rpp::int_value("4294967297"),
        1,
        "wraps as C++'s unsigned arithmetic"
    );
    for (text, number) in [
        ("1.5e3junk", 1500.0),
        ("  -0.25 dB", -0.25),
        ("+2.5", 2.5),
        (".5", 0.5),
        ("5.", 5.0),
        ("1.2.3", 1.2),
        ("3e", 3.0),
        ("3e+", 3.0),
        ("3E-2x", 0.03),
        ("0.1", 0.1),
        ("12345678901234567890", 12345678901234567890.0),
        ("48000,5", 48000.0),
        ("1e999", 0.0),
        ("abc", 0.0),
        ("e5", 0.0),
        ("-.", 0.0),
        ("- 1", 0.0),
        ("inf", 0.0),
        ("nan", 0.0),
        ("", 0.0),
    ] {
        assert_eq!(rpp::double_value(text), number, "{text:?}");
    }
}

#[test]
fn a_file_is_named_in_its_error() {
    let dir = std::env::temp_dir().join(format!("zonus-rs-rpp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("broken.rpp");
    std::fs::write(&f, "\u{feff}<T\n").unwrap();
    let e = rpp::parse_file(&f).unwrap_err();
    assert!(
        e.starts_with("broken.rpp, line 1") || e.starts_with("broken.rpp, unexpected"),
        "{e}"
    );
    assert!(
        rpp::parse_file(&dir.join("none.rpp"))
            .unwrap_err()
            .contains("does not exist")
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
