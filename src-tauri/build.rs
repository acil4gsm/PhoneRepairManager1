fn main() {
    println!("cargo:rerun-if-changed=permissions/wdio");

    let attributes =
        tauri_build::Attributes::new().plugin("wdio", tauri_build::InlinedPlugin::new());

    tauri_build::try_build(attributes).expect("failed to build Tauri application context");
}
