# dualsense-gui

egui window for the all-Rust rewrite. Dark Slate Studio theme: Home (hardware telemetry hero with Start/Stop, live DualSense + Xbox 360 diagrams with lightbar/player-LED/rumble feedback, summary cards), Sticks (linked or per-stick deadzones, live circular deadzone radar, response curve graph, trigger cutoff bars), Buttons (live press highlight + pill-chip remap), Lightbar (live touchpad preview, colour presets, player LEDs), Settings (HidHide cloaking, start with Windows, diagnostics). Tray icon (closing the window hides it; tray menu: Show / Exit), one instance at a time, `--tray` starts hidden. Uses `dualsense-core` and `dualsense-device`.

Run: `cargo run -p dualsense-gui` (from `rust/`).

- Not tested automatically: the window itself (helper math and pad-drawing helpers have unit tests). Checked by eye with a screenshot; the HID/ViGEm path still needs a real pad.
- Missing vs the Avalonia app: custom title bar.
