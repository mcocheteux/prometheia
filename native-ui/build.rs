fn main() {
    println!("cargo:rerun-if-changed=windows.rc");
    println!("cargo:rerun-if-changed=../src-tauri/icons/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = env!("CARGO_PKG_VERSION");
    let prerelease = env!("CARGO_PKG_VERSION_PRE")
        .strip_prefix("rc.")
        .unwrap_or("0");
    let numeric = format!("{},{},{},{}", env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"), env!("CARGO_PKG_VERSION_PATCH"), prerelease);
    let icon = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../src-tauri/icons/icon.ico")
        .canonicalize()
        .expect("Prometheia icon");
    // Resource compiler accepts forward slashes; strip the Windows verbatim prefix.
    let icon = icon.to_string_lossy().replace(r"\\?\", "").replace('\\', "/");
    let resource = include_str!("windows.rc")
        .replace("@ICON@", &icon)
        .replace("@NUMERIC_VERSION@", &numeric)
        .replace("@DISPLAY_VERSION@", version);
    let path = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("prometheia.rc");
    std::fs::write(&path, resource).expect("Write Windows resource");
    embed_resource::compile(&path, embed_resource::NONE)
        .manifest_optional()
        .expect("Embed the Prometheia Windows icon");
}
