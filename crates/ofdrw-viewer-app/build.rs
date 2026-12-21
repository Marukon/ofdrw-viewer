fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/icon.png");

    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "OFDRW-Viewer");
        res.set("FileDescription", "OFDRW-Viewer Windows 原生 OFD 阅读器");
        res.set("LegalCopyright", "MIT License");
        res.compile().expect("Failed to compile Windows icon resource");
    }
}
