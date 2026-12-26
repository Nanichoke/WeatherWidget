fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/app.ico");
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        let mut res = winres::WindowsResource::new();
        // Resource 1, also used for the window icons at run time.
        res.set_icon("assets/app.ico");
        res.set("InternalName", "WeatherWidget");
        res.set("OriginalFilename", "weather_widget.exe");
        // Windows shows this as the name of the taskbar button.
        res.set("FileDescription", "WeatherWidget");
        res.set("LegalCopyright", "Copyright (c) 2026 Quoc (Nanichoke)");
        res.compile().unwrap();
    }
}
