fn main() {
    #[cfg(target_os = "windows")]
    {
        println!("cargo:rerun-if-changed=../../src/DualSenseEmu.Gui/Assets/icon.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../src/DualSenseEmu.Gui/Assets/icon.ico");
        res.set("ProductName", "DualSense Emulator");
        res.set(
            "FileDescription",
            "DualSense to Xbox 360 Controller Emulator",
        );
        res.compile().expect("embed Windows icon resource");
    }
}
