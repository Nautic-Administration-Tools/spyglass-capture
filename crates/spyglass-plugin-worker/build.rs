fn main() {
    // The script runs on this computer, also when it builds for another system.
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=build.rs");
        let mut resource = winresource::WindowsResource::new();
        resource
            .set("ProductName", "Spyglass Capture")
            .set("FileDescription", "Spyglass Capture Plugin Worker")
            .set("LegalCopyright", "GPL-3.0");
        resource
            .compile()
            .expect("The program details could not be added");
    }
}
