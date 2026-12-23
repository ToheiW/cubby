fn main() {
    #[cfg(target_os = "macos")]
    compile_macos_native_bridge();

    tauri_build::build()
}

#[cfg(target_os = "macos")]
fn compile_macos_native_bridge() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }

    println!("cargo:rerun-if-changed=src/tauri_cmd/quicklook_macos.m");
    println!("cargo:rerun-if-changed=src/tauri_cmd/share_macos.m");
    println!("cargo:rerun-if-changed=native/webkit_pdf_macos.m");
    cc::Build::new()
        .file("src/tauri_cmd/quicklook_macos.m")
        .file("src/tauri_cmd/share_macos.m")
        .file("native/webkit_pdf_macos.m")
        .flag("-fobjc-arc")
        .compile("lesson_vault_macos");

    for framework in [
        "Foundation",
        "AppKit",
        "CoreGraphics",
        "CoreText",
        "ImageIO",
        "QuickLookThumbnailing",
        "Quartz",
        "WebKit",
    ] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}
