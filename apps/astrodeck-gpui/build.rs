fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=../../src-tauri/icons/icon.ico");
        winresource::WindowsResource::new()
            .set_icon("../../src-tauri/icons/icon.ico")
            .compile()
            .expect("embed AstroDeck icon");
    }
}
