fn main() {
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    println!("cargo:rerun-if-changed=native/hardware.cpp");
    if matches!(os.as_str(), "linux" | "windows") {
        cc::Build::new()
            .cpp(true)
            .std("c++17")
            .file("native/hardware.cpp")
            .compile("avacadooh_hardware");
    }
    if os == "windows" {
        println!("cargo:rustc-link-lib=dxgi");
        println!("cargo:rerun-if-changed=native/avacadooh.rc");
        println!("cargo:rerun-if-changed=static/favicon.ico");
        embed_resource::compile("native/avacadooh.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("failed to embed the Windows app icon");
    }
}
