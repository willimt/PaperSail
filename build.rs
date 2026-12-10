fn main() {
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/icons/PaperSail.ico");
        println!("cargo:rerun-if-changed=assets/windows.manifest");
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon("assets/icons/PaperSail.ico")
            .set_manifest_file("assets/windows.manifest")
            .set("ProductName", "PaperSail")
            .set("FileDescription", "PaperSail PDF Reader")
            .set("OriginalFilename", "PaperSail.exe");
        resource
            .compile()
            .expect("Failed to embed Windows icon and version information");
    }

    #[cfg(target_os = "macos")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/platform/macos_native.m");
        cc::Build::new()
            .file("src/platform/macos_native.m")
            .flag("-fobjc-arc")
            .compile("papersail_macos");
        for fw in [
            "Foundation",
            "AppKit",
            "Vision",
            "PDFKit",
            "CoreGraphics",
            "Security",
        ] {
            println!("cargo:rustc-link-lib=framework={fw}");
        }
    }
}
