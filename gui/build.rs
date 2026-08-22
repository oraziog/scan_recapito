fn main() {
    let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
    let mut ico = format!("{}/../Ico/Scan_Recapito_gui.ico", manifest);
    ico = ico.replace(char::from(92), "/");
    let out = std::env::var("OUT_DIR").expect("OUT_DIR");
    std::fs::write(format!("{}/app.rc", out), format!("1 ICON \"{}\"\n", ico))
        .expect("scrivi app.rc");
    println!("cargo:rerun-if-changed=../Ico/Scan_Recapito_gui.ico");
    embed_resource::compile(format!("{}/app.rc", out), embed_resource::NONE);
}
