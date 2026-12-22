//! Gives the program its icon, version and manifest on Windows.

use std::env::var;

fn main() {
    println!("cargo:rerun-if-changed=windows");
    if var("CARGO_CFG_WINDOWS").is_err() {
        return;
    }
    let part = |name| var(format!("CARGO_PKG_VERSION_{name}")).expect("set by cargo");
    let (major, minor, patch) = (part("MAJOR"), part("MINOR"), part("PATCH"));
    let macros = [
        format!("VERSION_NUMBERS={major},{minor},{patch},0"),
        format!("VERSION_TEXT=\\\"{major}.{minor}.{patch}\\\""),
    ];
    embed_resource::compile_for("windows/strata.rc", ["strata"], macros)
        .manifest_required()
        .expect("windres makes the resources");
}
