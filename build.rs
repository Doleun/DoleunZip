fn main() {
    println!("cargo:rerun-if-changed=assets/icons/app-icon.ico");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("assets/icons/app-icon.ico");
    resource.set("ProductName", "DoleunZip");
    resource.set("FileDescription", "DoleunZip archive utility");
    resource.set("LegalCopyright", "Doleun");
    resource.set("FileVersion", env!("CARGO_PKG_VERSION"));
    resource.set("ProductVersion", env!("CARGO_PKG_VERSION"));
    if let Err(error) = resource.compile() {
        panic!("Windows resource compile failed: {error}");
    }
}
