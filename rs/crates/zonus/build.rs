//! The Windows executable's resources: the app icon (`zonus.rc`), so Explorer, the Start menu and
//! a shortcut show Zonus's icon and not a blank program's (the user, 2026-12-20).

fn main() {
    println!("cargo:rerun-if-changed=zonus.rc");
    println!("cargo:rerun-if-changed=zonus.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("zonus.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("the icon resource compiles (rc.exe of the Windows SDK)");
    }
}
