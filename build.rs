//! Embeds the icon in the Windows executable.

fn main() {
    println!("cargo:rerun-if-changed=assests/icon/icon.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon("assests/icon/icon.ico")
            .set("ProductName", "ReRay")
            .set("FileDescription", "ReRay");
        // The program works without it, for example if the Windows SDK is missing.
        if let Err(error) = resource.compile() {
            println!("cargo:warning=The executable will not have an icon: {error}");
        }
    }
}
