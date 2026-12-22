fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/rechord_icon.ico");
        res.set("ProductName", "ReChord PC");
        res.set("FileDescription", "ReChord PC v1.14 - Bit-Perfect Audiophile Player");
        res.compile().expect("winresource failed");
    }
    println!("cargo:rerun-if-changed=assets/rechord_icon.ico");
}
