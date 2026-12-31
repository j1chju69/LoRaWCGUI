fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");

    #[cfg(windows)]
    {
        if std::path::Path::new("assets/icon.ico").exists() {
            let mut res = winres::WindowsResource::new();
            res.set_icon("assets/icon.ico");
            res.set("ProductName", "LoRaWCGUI");
            res.set("FileDescription", "ComfyUI LoRA Wildcard Studio");
            res.set("OriginalFilename", "LoRaWCGUI.exe");
            res.set("LegalCopyright", "Produced by Chun Jong-Un");
            if let Err(e) = res.compile() {
                eprintln!("cargo:warning=Windows resource embedding failed: {}", e);
            }
        }
    }
}
