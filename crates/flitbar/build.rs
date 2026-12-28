fn main() {
    println!("cargo:rerun-if-changed=../../assets/flitbar.ico");
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon("../../assets/flitbar.ico")
        .set("ProductName", "Flitbar")
        // Task manager and the startup settings show this as the name.
        .set("FileDescription", "Flitbar")
        .set("LegalCopyright", "Copyright (c) 2026 Johannes Grof");
    if let Err(error) = resource.compile() {
        panic!("could not embed the icon: {error}");
    }
}
