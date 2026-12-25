fn main() {
    // The script runs on this computer, also when it builds for another system.
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=../../assets/spyglass.ico");
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon("../../assets/spyglass.ico")
            .set("ProductName", "Spyglass Capture")
            .set("FileDescription", "Spyglass Capture Studio")
            .set("LegalCopyright", "GPL-3.0");
        resource
            .compile()
            .expect("The program icon could not be added");
    }
}
