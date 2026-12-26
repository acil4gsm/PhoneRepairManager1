fn main() {
    let attributes = if std::env::var_os("CARGO_FEATURE_WDIO").is_some() {
        tauri_build::Attributes::new()
            .config_path("tauri.e2e.conf.json")
            .plugin("wdio", tauri_build::InlinedPlugin::new())
    } else {
        tauri_build::Attributes::new()
    };

    tauri_build::try_build(attributes).expect("failed to build Tauri application context");
}
