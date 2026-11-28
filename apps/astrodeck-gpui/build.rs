fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            // GPUI builds a large retained-mode view on the main thread. The
            // unoptimized development build needs more headroom than MSVC's
            // 1 MiB default stack; the reserved address space is not committed
            // working memory.
            println!("cargo:rustc-link-arg=/STACK:16777216");
        }
        println!("cargo:rerun-if-changed=../../src-tauri/icons/icon.ico");
        winresource::WindowsResource::new()
            .set_icon("../../src-tauri/icons/icon.ico")
            .compile()
            .expect("embed AstroDeck icon");
    }
}
