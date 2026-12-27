//! JSFX from the community's ReaPack repositories (C++ `plugins::jsfxrepo`): the index read, the
//! repositories kept, the filter, and installing a package with its dependencies -- no network.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use crate::fx_fixture::TempDir;
use zonus_app_core::jsfx_repository::{
    Package, add_repository, filter, from_setting, install, install_all, parse_index,
    remove_repository, repositories, safe_relative_path,
};

const INDEX: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<index version="1" name="ReaTeam JSFX">
  <category name="Guitar">
    <reapack name="tube.jsfx" type="effect" desc="Tube Amp &amp; Cab">
      <version name="1.0" author="old"><source>https://x/tube-1.jsfx</source></version>
      <version name="1.2" author="Saike" time="2025-03-06T18:12:36Z">
        <source>https://x/tube.jsfx</source>
        <source file="tube/table.jsfx-inc">https://x/table.jsfx-inc</source>
      </version>
    </reapack>
    <reapack name="script.lua" type="script" desc="Not an effect">
      <version name="1"><source>https://x/s.lua</source></version>
    </reapack>
    <reapack name="broken.jsfx" type="effect" desc="No sources"><version name="1"/></reapack>
  </category>
  <category name="Dynamics">
    <reapack name="comp.jsfx" type="effect" desc="Compressor">
      <version name="2" author="chokehold"><source>https://x/comp.jsfx</source></version>
    </reapack>
  </category>
</index>"#;

#[test]
fn an_index_lists_its_effects_newest_version_with_their_files() {
    let index = parse_index(INDEX).expect("a ReaPack index");
    assert_eq!(index.name, "ReaTeam JSFX");
    let names: Vec<_> = index.packages.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        names,
        ["tube.jsfx", "comp.jsfx"],
        "effects only, broken ones skipped"
    );
    let tube = &index.packages[0];
    assert_eq!(
        (tube.version.as_str(), tube.author.as_str(), tube.title()),
        ("1.2", "Saike", "Tube Amp & Cab"),
        "the newest version; the description unescaped"
    );
    assert_eq!(tube.sources.len(), 2);
    assert_eq!(tube.sources[1].file, "tube/table.jsfx-inc");
    assert!(parse_index("<html>nope</html>").is_none());
    assert_eq!(filter(&index, "CHOKE"), [1], "by author, ignoring case");
    assert_eq!(filter(&index, ""), [0, 1]);
}

#[test]
fn a_package_installs_every_file_in_its_category_and_never_outside() {
    let dir = TempDir::new("jsfx-install");
    let got = RefCell::new(Vec::<(String, PathBuf)>::new());
    let fetch = |url: &str, dest: &Path| -> Result<(), String> {
        if url.contains("down") {
            return Err("server down".into());
        }
        got.borrow_mut().push((url.into(), dest.to_path_buf()));
        Ok(())
    };
    let index = parse_index(INDEX).unwrap();
    assert_eq!(install(&index.packages[0], dir.path(), &fetch), None);
    assert_eq!(
        got.borrow()
            .iter()
            .map(|(_, d)| d.clone())
            .collect::<Vec<_>>(),
        [
            dir.path().join("Guitar/tube.jsfx"),
            dir.path().join("Guitar/tube/table.jsfx-inc")
        ]
    );
    assert_eq!(
        safe_relative_path("../../etc/x.jsfx"),
        PathBuf::from("etc/x.jsfx"),
        "a stranger's path stays inside"
    );
    let bad = Package {
        name: "down.jsfx".into(),
        sources: vec![zonus_app_core::jsfx_repository::Source {
            url: "https://down/x".into(),
            file: String::new(),
        }],
        ..Package::default()
    };
    let r = install_all(
        &[bad, index.packages[1].clone()],
        dir.path(),
        &fetch,
        &|| false,
        &|_| {},
    );
    assert_eq!(r.installed, 1, "the batch goes on past a failure");
    assert_eq!(r.failures, ["down.jsfx: server down"]);
}

/// A cancel is heard between packages, never inside one: the batch stops before the next, and
/// the progress says how far it got.
#[test]
fn a_batch_stops_between_packages_and_says_how_far_it_is() {
    let dir = TempDir::new("jsfx-stop");
    let pkg = |name: &str| Package {
        name: name.into(),
        category: "Utility".into(),
        sources: vec![zonus_app_core::jsfx_repository::Source {
            url: format!("https://x/{name}"),
            file: String::new(),
        }],
        ..Package::default()
    };
    let fetch = |_: &str, dest: &std::path::Path| -> Result<(), String> {
        std::fs::create_dir_all(dest.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(dest, "desc:x").map_err(|e| e.to_string())
    };
    let seen = RefCell::new(Vec::new());
    let r = install_all(
        &[pkg("a.jsfx"), pkg("b.jsfx"), pkg("c.jsfx")],
        dir.path(),
        &fetch,
        &|| !seen.borrow().is_empty(),
        &|f| seen.borrow_mut().push(f),
    );
    assert_eq!(r.installed, 1, "stopped before the second");
    assert_eq!(*seen.borrow(), [1.0 / 3.0]);
}

#[test]
fn a_users_repository_is_kept_by_its_url_and_a_built_in_is_not_a_setting() {
    let user = add_repository(&[], "Mine", "https://me/index.xml");
    assert_eq!(user, ["Mine|https://me/index.xml"]);
    assert_eq!(
        add_repository(&user, "Again", "https://me/index.xml"),
        user,
        "once"
    );
    let all = repositories(&user);
    let mine = all.last().unwrap();
    assert!(!mine.built_in && mine.name == "Mine");
    assert!(all[0].built_in);
    assert_eq!(
        from_setting("https://bare/index.xml").name,
        "https://bare/index.xml"
    );
    assert!(remove_repository(&user, "https://me/index.xml").is_empty());
}
