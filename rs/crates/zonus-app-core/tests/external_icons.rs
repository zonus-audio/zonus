//! The icons the user imports (C++ `ExternalIconStore`): copied into the settings folder's
//! `icons/`, the same file not copied twice, a namesake numbered, listed sorted, only SVG and PNG.

use zonus_app_core::external_icons::*;

#[test]
fn an_icon_is_imported_once_a_namesake_is_numbered_and_they_are_listed() {
    let root = std::env::temp_dir().join(format!("zonus-icons-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let picked = root.join("picked");
    std::fs::create_dir_all(&picked).unwrap();
    let svg = picked.join("Star.svg");
    std::fs::write(&svg, "<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();
    let store = folder(&root.join("Zonus"));
    assert_eq!(import_icon(&store, &svg).as_deref(), Ok("ext:Star.svg"));
    assert_eq!(
        import_icon(&store, &svg).as_deref(),
        Ok("ext:Star.svg"),
        "the same file reused"
    );
    let other = root.join("other");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(
        other.join("Star.svg"),
        "<svg xmlns='http://www.w3.org/2000/svg' width='2'/>",
    )
    .unwrap();
    assert_eq!(
        import_icon(&store, &other.join("Star.svg")).as_deref(),
        Ok("ext:Star (2).svg")
    );
    std::fs::write(picked.join("a.png"), [0u8; 4]).unwrap();
    import_icon(&store, &picked.join("a.png")).unwrap();
    std::fs::write(picked.join("b.jpg"), [0u8; 4]).unwrap();
    assert!(
        import_icon(&store, &picked.join("b.jpg")).is_err(),
        "not drawn by the toolkit"
    );
    let keys = imported_keys(&store);
    println!("{keys:?}");
    assert_eq!(keys, ["ext:a.png", "ext:Star (2).svg", "ext:Star.svg"]);
    assert_eq!(file_for_key(&store, "ext:a.png"), Some(store.join("a.png")));
    assert!(is_external("ext:a.png") && !is_external("svg:play"));
    let _ = std::fs::remove_dir_all(&root);
}
