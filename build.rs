fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/document/print.m");
        println!("cargo:rerun-if-changed=src/sheet/pinch.m");
        cc::Build::new()
            .file("src/document/print.m")
            .file("src/sheet/pinch.m")
            .flag("-fobjc-arc")
            .compile("appkit");
        println!("cargo:rustc-link-lib=framework=PDFKit");
    }
}
