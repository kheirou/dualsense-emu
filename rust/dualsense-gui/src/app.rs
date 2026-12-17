//! The window: Hardware Studio shell (Dark / Light / System themes with persisted UI prefs)
//! + Home / Sticks / Buttons / Lightbar / Settings pages.

use crate::padview::{self, PadInput};
use crate::prefs::{ThemeMode, UiPrefs};
use dualsense_core::output::{parse_colour, resolve, resolve_leds};
use dualsense_core::profile::{DsButton, LightbarMode, MapProfile, PlayerLedMode, X360Button};
use dualsense_core::{mapper, state::ChargeState};
use dualsense_device::hidhide;
use dualsense_device::service::{EmuState, EmuStatus, EmulatorService, PadModel, Transport};
use dualsense_device::status_file;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Margin, Pos2, Rect, RichText, Sense, Shape,
    Stroke, StrokeKind, Vec2,
};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy)]
struct Palette {
    light: bool,
    bg: Color32,
    sidebar: Color32,
    card: Color32,
    raised: Color32,
    hover: Color32,
    inset: Color32,
    well: Color32,
    stage: Color32,
    border: Color32,
    outline: Color32,
    text: Color32,
    soft: Color32,
    dim: Color32,
    accent: Color32,
    green: Color32,
    amber: Color32,
    red: Color32,
    violet: Color32,
    cta_ink: Color32,
}

impl Palette {
    const fn dark() -> Self {
        Self {
            light: false,
            bg: Color32::from_rgb(0x0E, 0x11, 0x17),
            sidebar: Color32::from_rgb(0x13, 0x17, 0x22),
            card: Color32::from_rgb(0x18, 0x1D, 0x2A),
            raised: Color32::from_rgb(0x1F, 0x26, 0x38),
            hover: Color32::from_rgb(0x27, 0x30, 0x46),
            inset: Color32::from_rgb(0x11, 0x15, 0x20),
            well: Color32::from_rgb(0x11, 0x15, 0x20),
            stage: Color32::from_rgb(0x18, 0x1D, 0x2A),
            border: Color32::from_rgb(0x26, 0x2E, 0x42),
            outline: Color32::from_rgb(0x34, 0x3F, 0x5A),
            text: Color32::from_rgb(0xF2, 0xF5, 0xFA),
            soft: Color32::from_rgb(0xA6, 0xB1, 0xC6),
            dim: Color32::from_rgb(0x6E, 0x7A, 0x94),
            accent: Color32::from_rgb(0x4F, 0x9D, 0xFF),
            green: Color32::from_rgb(0x3D, 0xDC, 0x84),
            amber: Color32::from_rgb(0xF5, 0xA6, 0x23),
            red: Color32::from_rgb(0xF0, 0x54, 0x54),
            violet: Color32::from_rgb(0xA7, 0x8B, 0xFA),
            cta_ink: Color32::from_rgb(0x0D, 0x13, 0x1A),
        }
    }

    const fn light() -> Self {
        Self {
            light: true,
            bg: Color32::from_rgb(0xE4, 0xE9, 0xF2),
            sidebar: Color32::from_rgb(0xF1, 0xF4, 0xFA),
            card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            raised: Color32::from_rgb(0xEE, 0xF2, 0xF8),
            hover: Color32::from_rgb(0xE2, 0xE8, 0xF3),
            inset: Color32::from_rgb(0xF6, 0xF8, 0xFC),
            well: Color32::from_rgb(0xEB, 0xF0, 0xF7),
            stage: Color32::from_rgb(0xDC, 0xE3, 0xF0),
            border: Color32::from_rgb(0xD7, 0xDF, 0xEC),
            outline: Color32::from_rgb(0xBC, 0xC7, 0xDA),
            text: Color32::from_rgb(0x14, 0x1A, 0x26),
            soft: Color32::from_rgb(0x46, 0x53, 0x6A),
            dim: Color32::from_rgb(0x6B, 0x78, 0x90),
            accent: Color32::from_rgb(0x25, 0x63, 0xEB),
            green: Color32::from_rgb(0x16, 0xA3, 0x4A),
            amber: Color32::from_rgb(0xD9, 0x77, 0x06),
            red: Color32::from_rgb(0xDC, 0x26, 0x26),
            violet: Color32::from_rgb(0x7C, 0x3A, 0xED),
            cta_ink: Color32::from_rgb(0xFF, 0xFF, 0xFF),
        }
    }

    const fn for_mode(light: bool) -> Self {
        if light {
            Self::light()
        } else {
            Self::dark()
        }
    }

    fn nav_accent(self, tab: Tab) -> Color32 {
        match tab {
            Tab::Dashboard => self.accent,
            Tab::Sticks => self.red,
            Tab::Buttons => self.amber,
            Tab::Lightbar => self.green,
            Tab::Settings => self.violet,
        }
    }
}

const NAV: [(Tab, &str); 5] = [
    (Tab::Dashboard, "Home"),
    (Tab::Sticks, "Sticks"),
    (Tab::Buttons, "Buttons"),
    (Tab::Lightbar, "Lightbar"),
    (Tab::Settings, "Settings"),
];

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "DualSenseEmu";

const DS_BUTTONS: [(&str, DsButton); 17] = [
    ("Square", DsButton::Square),
    ("Cross", DsButton::Cross),
    ("Circle", DsButton::Circle),
    ("Triangle", DsButton::Triangle),
    ("L1", DsButton::L1),
    ("R1", DsButton::R1),
    ("Create", DsButton::Create),
    ("Options", DsButton::Options),
    ("L3", DsButton::L3),
    ("R3", DsButton::R3),
    ("Ps", DsButton::Ps),
    ("Touchpad", DsButton::Touchpad),
    ("Mute", DsButton::Mute),
    ("DpadUp", DsButton::DpadUp),
    ("DpadDown", DsButton::DpadDown),
    ("DpadLeft", DsButton::DpadLeft),
    ("DpadRight", DsButton::DpadRight),
];

const X360_BUTTONS: [(&str, X360Button); 15] = [
    ("DpadUp", X360Button::DpadUp),
    ("DpadDown", X360Button::DpadDown),
    ("DpadLeft", X360Button::DpadLeft),
    ("DpadRight", X360Button::DpadRight),
    ("Start", X360Button::Start),
    ("Back", X360Button::Back),
    ("LeftThumb", X360Button::LeftThumb),
    ("RightThumb", X360Button::RightThumb),
    ("LeftShoulder", X360Button::LeftShoulder),
    ("RightShoulder", X360Button::RightShoulder),
    ("Guide", X360Button::Guide),
    ("A", X360Button::A),
    ("B", X360Button::B),
    ("X", X360Button::X),
    ("Y", X360Button::Y),
];

const PRESETS: [(&str, &str); 9] = [
    ("Red", "#FF3B30"),
    ("Orange", "#FF9500"),
    ("Yellow", "#FFD60A"),
    ("Green", "#3DDC84"),
    ("Cyan", "#3FE0FF"),
    ("Blue", "#3B6CFF"),
    ("Purple", "#9B5CFF"),
    ("Pink", "#FF5CA8"),
    ("White", "#FFFFFF"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Dashboard,
    Sticks,
    Buttons,
    Lightbar,
    Settings,
}

/// Results of work done off the UI thread (UAC prompts and installs block for a long time).
enum Msg {
    HideState { installed: bool, on: bool },
    HideDone { ok: bool, installed: bool, on: bool },
    HidHideInstalled { ok: bool, installed: bool, on: bool },
    VigemInstalled(bool),
}

struct HideUi {
    installed: bool,
    on: bool,
    busy: bool,
    text: String,
}

pub struct App {
    emu: Arc<EmulatorService>,
    status: Arc<Mutex<EmuStatus>>,
    profile: MapProfile,
    profile_path: PathBuf,
    dirty: bool, // profile changed, not yet saved
    prefs: UiPrefs,
    prefs_path: PathBuf,
    prefs_dirty: bool,
    is_light: bool,
    last_sys_theme_check: Instant,
    hidden: bool, // window is hidden in the tray
    tab: Tab,
    remap_sel: DsButton,
    link_deadzones: bool,
    hex_text: String,
    hide: HideUi,
    hidhide_installed: Arc<AtomicBool>,
    hidhide_on: Arc<AtomicBool>,
    startup_on: bool,
    vigem_note: Option<String>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    exiting: Arc<AtomicBool>,
    quit_status: Arc<AtomicBool>,
    status_thread: Option<JoinHandle<()>>,
    icon: egui::TextureHandle,
    pads: padview::PadTextures,
    _tray: Option<tray_icon::TrayIcon>,
    _lock: std::fs::File,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        lock: std::fs::File,
        prefs: UiPrefs,
        prefs_path: PathBuf,
    ) -> Self {
        let ctx = cc.egui_ctx.clone();
        let is_light = prefs.is_light();
        install_fonts(&ctx);
        apply_visuals(&ctx, Palette::for_mode(is_light));

        let profile_path = MapProfile::default_path();
        let profile = MapProfile::load(&profile_path);
        let link_deadzones = prefs
            .link_deadzones
            .unwrap_or_else(|| (profile.left_deadzone - profile.right_deadzone).abs() < 1e-6);
        let status = Arc::new(Mutex::new(EmuStatus {
            state: EmuState::Stopped,
            message: String::new(),
        }));
        let emu = {
            let (status, ctx) = (status.clone(), ctx.clone());
            Arc::new(EmulatorService::new(profile.clone(), move |s| {
                *status.lock().unwrap_or_else(|e| e.into_inner()) = s.clone();
                ctx.request_repaint();
            }))
        };
        emu.start(); // emulate straight away; Stop is one click

        let exiting = Arc::new(AtomicBool::new(false));
        let quit_status = Arc::new(AtomicBool::new(false));
        let hidhide_installed = Arc::new(AtomicBool::new(hidhide::is_installed()));
        let hidhide_on = Arc::new(AtomicBool::new(false));
        // keeps status.json fresh even while the window is hidden in the tray
        let status_thread = {
            let (emu, status, quit) = (emu.clone(), status.clone(), quit_status.clone());
            let (hh_installed, hh_on) = (hidhide_installed.clone(), hidhide_on.clone());
            let ctx_status = ctx.clone();
            let show_trigger = std::env::temp_dir().join(crate::tray::SHOW_TRIGGER);
            std::thread::spawn(move || {
                let mut last = String::new();
                while !quit.load(Relaxed) {
                    if show_trigger.is_file() {
                        let _ = std::fs::remove_file(&show_trigger);
                        crate::tray::show_window(&ctx_status);
                    }
                    let st = status.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    let extra = status_file::StatusExtra {
                        model: emu.model(),
                        hidhide_installed: hh_installed.load(Relaxed),
                        hidhide_on: hh_on.load(Relaxed),
                        poll_hz: emu.poll_hz(),
                        connected_since: emu.connected_since(),
                        audio: emu.audio(),
                        rumble: emu.is_rumbling(),
                        message: emu.last_message().or_else(|| {
                            (!st.message.trim().is_empty()).then_some(st.message.clone())
                        }),
                    };
                    let json = status_file::to_json_extended(
                        st.state,
                        emu.transport(),
                        emu.latest().map(|s| s.ds).as_ref(),
                        &extra,
                    );
                    if json != last {
                        status_file::write(&json, None);
                        last = json;
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
            })
        };

        let (tx, rx) = channel();
        spawn_hide_state(&tx, &ctx, &hidhide_installed, &hidhide_on);
        let hex_text = profile.lightbar.clone().unwrap_or_default();
        let (rgba, w, h) = crate::tray::icon_rgba();
        let icon = ctx.load_texture(
            "icon",
            egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba),
            egui::TextureOptions::LINEAR,
        );
        let pads = padview::PadTextures::load(&ctx);
        Self {
            emu,
            status,
            profile,
            profile_path,
            dirty: false,
            prefs,
            prefs_path,
            prefs_dirty: false,
            is_light,
            last_sys_theme_check: Instant::now(),
            hidden: false,
            tab: Tab::Dashboard,
            remap_sel: DsButton::Cross,
            link_deadzones,
            hex_text,
            hide: HideUi {
                installed: hidhide_installed.load(Relaxed),
                on: false,
                busy: false,
                text: String::new(),
            },
            hidhide_installed,
            hidhide_on,
            startup_on: startup_enabled(),
            vigem_note: None,
            tx,
            rx,
            exiting: exiting.clone(),
            quit_status,
            status_thread: Some(status_thread),
            icon,
            pads,
            _tray: crate::tray::create(&ctx, exiting),
            _lock: lock,
        }
    }

    fn pal(&self) -> Palette {
        Palette::for_mode(self.is_light)
    }

    fn set_theme(&mut self, ctx: &egui::Context, mode: ThemeMode) {
        if self.prefs.theme == mode {
            return;
        }
        self.prefs.theme = mode;
        let next_light = self.prefs.is_light();
        if next_light != self.is_light {
            self.is_light = next_light;
            apply_visuals(ctx, Palette::for_mode(self.is_light));
        }
        self.save_prefs_now();
    }

    fn save_prefs_now(&mut self) {
        self.prefs_dirty = false;
        let _ = self.prefs.save(&self.prefs_path);
    }

    fn apply(&mut self) {
        self.emu.set_profile(self.profile.clone());
        self.dirty = true; // saved once the pointer is released, not on every slider tick
    }

    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::HideState { installed, on } => {
                    self.hidhide_installed.store(installed, Relaxed);
                    self.hidhide_on.store(on, Relaxed);
                    self.hide.installed = installed;
                    self.hide.on = on;
                    self.hide.text = hide_text(installed, on);
                }
                Msg::HideDone { ok, installed, on } => {
                    self.hidhide_installed.store(installed, Relaxed);
                    self.hidhide_on.store(on, Relaxed);
                    self.hide.busy = false;
                    self.hide.installed = installed;
                    self.hide.on = on;
                    self.hide.text = if ok {
                        hide_text(installed, on)
                    } else {
                        "Not changed: approval declined, or no DualSense connected.".into()
                    };
                }
                Msg::HidHideInstalled { ok, installed, on } => {
                    self.hidhide_installed.store(installed, Relaxed);
                    self.hidhide_on.store(on, Relaxed);
                    self.hide.busy = false;
                    self.hide.installed = installed;
                    self.hide.on = on;
                    self.hide.text = if ok && installed {
                        hide_text(installed, on)
                    } else {
                        "HidHide install failed or was cancelled. A restart may be needed after installing.".into()
                    };
                }
                Msg::VigemInstalled(ok) => {
                    self.vigem_note =
                        (!ok).then(|| "ViGEmBus install failed or was cancelled.".to_string());
                }
            }
        }
        // Track Windows light/dark theme changes when ThemeMode::System is active
        if self.prefs.theme == ThemeMode::System
            && self.last_sys_theme_check.elapsed() >= Duration::from_secs(2)
        {
            self.last_sys_theme_check = Instant::now();
            let next_light = self.prefs.is_light();
            if next_light != self.is_light {
                self.is_light = next_light;
                apply_visuals(ctx, Palette::for_mode(self.is_light));
            }
        }
        // closing the window only hides it to the tray; the tray Exit item really quits
        if ctx.input(|i| i.viewport().close_requested()) && !self.exiting.load(Relaxed) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.hidden = true;
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.viewport().focused == Some(true)) {
            self.hidden = false; // the tray's Show window focuses it
        }
        // Track resized window size so it persists across restarts
        let win_size = ui.max_rect().size();
        if !self.hidden && win_size.x >= 400.0 && win_size.y >= 300.0 {
            let cur = [win_size.x.round(), win_size.y.round()];
            let prev = self.prefs.effective_window_size();
            if (cur[0] - prev[0]).abs() >= 2.0 || (cur[1] - prev[1]).abs() >= 2.0 {
                self.prefs.window_size = Some(cur);
                self.prefs_dirty = true;
            }
        }

        // 30 fps when live telemetry / stick radar / button highlights are visible; 4 fps otherwise
        let fps = match (self.hidden, self.tab) {
            (true, _) => Duration::from_secs(1),
            (_, Tab::Dashboard | Tab::Sticks | Tab::Buttons) => Duration::from_millis(33),
            _ => Duration::from_millis(250),
        };
        ctx.request_repaint_after(fps);

        let pointer_down = ctx.input(|i| i.pointer.any_down());
        if self.dirty && !pointer_down {
            self.dirty = false;
            let _ = self.profile.save(&self.profile_path);
        }
        if self.prefs_dirty && !pointer_down {
            self.save_prefs_now();
        }

        let pal = self.pal();
        let full = ui.max_rect().shrink(12.0);
        let side_w = 212.0_f32.min((full.width() * 0.25).max(180.0));
        let side = Rect::from_min_size(full.min, Vec2::new(side_w, full.height()));
        let main = Rect::from_min_max(egui::pos2(side.max.x + 12.0, full.min.y), full.max);

        ui.painter().rect(
            side,
            CornerRadius::same(16),
            pal.sidebar,
            Stroke::new(1.0, pal.border),
            StrokeKind::Inside,
        );
        ui.painter().rect(
            main,
            CornerRadius::same(16),
            pal.inset,
            Stroke::new(1.0, pal.border),
            StrokeKind::Inside,
        );

        ui.scope_builder(egui::UiBuilder::new().max_rect(side.shrink(14.0)), |ui| {
            self.sidebar(ui, &ctx, pal)
        });

        ui.scope_builder(egui::UiBuilder::new().max_rect(main.shrink(20.0)), |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let (title, subtitle) = match self.tab {
                        Tab::Dashboard => (None, None),
                        Tab::Sticks => (
                            Some("Sticks and triggers"),
                            Some("Tune radial deadzones, response curve, axis inversion, and trigger cutoff."),
                        ),
                        Tab::Buttons => (
                            Some("Button remapping"),
                            Some("Select any DualSense input to remap its Xbox 360 target or disable it."),
                        ),
                        Tab::Lightbar => (
                            Some("Lightbar and player LEDs"),
                            Some("Customize touchpad lightbar behaviour and the 5-dot player indicator."),
                        ),
                        Tab::Settings => (
                            Some("Settings"),
                            Some("Configure appearance, HidHide controller cloaking, startup behavior, and diagnostics."),
                        ),
                    };
                    if let Some(t) = title {
                        ui.label(RichText::new(t).font(semibold(22.0)).color(pal.text));
                        if let Some(sub) = subtitle {
                            ui.add_space(2.0);
                            ui.label(RichText::new(sub).size(13.0).color(pal.dim));
                        }
                        ui.add_space(14.0);
                    }
                    match self.tab {
                        Tab::Dashboard => self.dashboard(ui, pal),
                        Tab::Sticks => self.sticks(ui, pal),
                        Tab::Buttons => self.buttons(ui, pal),
                        Tab::Lightbar => self.lightbar(ui, pal),
                        Tab::Settings => self.settings(ui, &ctx, pal),
                    }
                });
        });
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.pal().bg.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.dirty {
            let _ = self.profile.save(&self.profile_path);
        }
        if self.prefs_dirty {
            let _ = self.prefs.save(&self.prefs_path);
        }
        self.quit_status.store(true, Relaxed);
        self.emu.stop();
        if let Some(t) = self.status_thread.take() {
            let _ = t.join();
        }
    }
}

// ---------- shell: sidebar, hero, tiles ----------

impl App {
    fn sidebar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, pal: Palette) {
        let rect = ui.max_rect();
        let icon = self.icon.clone();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.add(
                egui::Image::new(&icon)
                    .fit_to_exact_size(Vec2::splat(34.0))
                    .corner_radius(8),
            );
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(
                    RichText::new("DualSense Emu")
                        .font(semibold(15.5))
                        .color(pal.text),
                );
                ui.label(RichText::new("Xbox 360 Bridge").size(11.5).color(pal.dim));
            });
        });
        ui.add_space(18.0);
        ui.painter().line_segment(
            [
                egui::pos2(rect.min.x, ui.cursor().top()),
                egui::pos2(rect.max.x, ui.cursor().top()),
            ],
            Stroke::new(1.0, pal.border),
        );
        ui.add_space(12.0);

        for (tab, name) in NAV {
            let tick = pal.nav_accent(tab);
            let (r, resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::click());
            let on = self.tab == tab;
            let p = ui.painter();
            if on {
                p.rect(
                    r,
                    CornerRadius::same(10),
                    if pal.light { pal.card } else { pal.raised },
                    Stroke::new(1.0, pal.border),
                    StrokeKind::Inside,
                );
            } else if resp.hovered() {
                p.rect_filled(r, CornerRadius::same(10), pal.hover.gamma_multiply(0.7));
            }
            if on {
                p.rect_filled(
                    Rect::from_min_size(r.min + Vec2::new(4.0, 10.0), Vec2::new(3.0, 20.0)),
                    2,
                    tick,
                );
            }
            let icon_center = r.min + Vec2::new(22.0, 20.0);
            let icon_col = if on {
                tick
            } else if resp.hovered() {
                pal.soft
            } else {
                pal.dim
            };
            draw_nav_icon(p, tab, icon_center, icon_col);
            p.text(
                r.min + Vec2::new(39.0, 20.0),
                Align2::LEFT_CENTER,
                name,
                if on {
                    semibold(14.5)
                } else {
                    FontId::proportional(14.5)
                },
                if on {
                    pal.text
                } else if resp.hovered() {
                    pal.soft
                } else {
                    pal.dim
                },
            );
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                self.tab = tab;
            }
            ui.add_space(2.0);
        }

        // Quick 1-click theme toggle button above footer pill
        let (transport, dot) = match self.emu.transport() {
            Transport::Bluetooth => ("Bluetooth", pal.green),
            Transport::Usb => ("USB", pal.green),
            Transport::None => ("No pad", pal.dim),
        };
        let footer_h = if self.hide.installed && self.hide.on {
            60.0
        } else {
            46.0
        };
        let theme_r = Rect::from_min_size(
            egui::pos2(rect.min.x, rect.max.y - footer_h - 42.0),
            Vec2::new(rect.width(), 34.0),
        );
        let theme_resp = ui.interact(theme_r, ui.scope_id().with("quick_theme"), Sense::click());
        let p = ui.painter();
        p.rect(
            theme_r,
            CornerRadius::same(10),
            if theme_resp.hovered() {
                pal.hover
            } else {
                pal.card
            },
            Stroke::new(
                1.0,
                if theme_resp.hovered() {
                    pal.outline
                } else {
                    pal.border
                },
            ),
            StrokeKind::Inside,
        );
        draw_theme_icon(
            p,
            theme_r.left_center() + Vec2::new(16.0, 0.0),
            pal.light,
            pal.soft,
        );
        let mode_label = match self.prefs.theme {
            ThemeMode::Dark => "Dark mode",
            ThemeMode::Light => "Light mode",
            ThemeMode::System => {
                if pal.light {
                    "System (Light)"
                } else {
                    "System (Dark)"
                }
            }
        };
        p.text(
            theme_r.left_center() + Vec2::new(32.0, 0.0),
            Align2::LEFT_CENTER,
            mode_label,
            FontId::proportional(12.0),
            pal.soft,
        );
        if theme_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if theme_resp
            .on_hover_text("Click to switch between Dark and Light mode")
            .clicked()
        {
            let next = if pal.light {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            };
            self.set_theme(ctx, next);
        }

        // Footer connection + version card
        let pill = Rect::from_min_size(
            egui::pos2(rect.min.x, rect.max.y - footer_h),
            Vec2::new(rect.width(), footer_h),
        );
        let p = ui.painter();
        p.rect(
            pill,
            CornerRadius::same(12),
            pal.card,
            Stroke::new(1.0, pal.border),
            StrokeKind::Inside,
        );
        let top_row_y = pill.min.y + 22.0;
        p.circle_filled(egui::pos2(pill.min.x + 14.0, top_row_y), 4.0, dot);
        p.text(
            egui::pos2(pill.min.x + 24.0, top_row_y),
            Align2::LEFT_CENTER,
            transport,
            FontId::proportional(12.5),
            if dot == pal.green { pal.text } else { pal.dim },
        );
        p.text(
            egui::pos2(pill.max.x - 12.0, top_row_y),
            Align2::RIGHT_CENTER,
            concat!("v", env!("CARGO_PKG_VERSION")),
            FontId::proportional(11.5),
            pal.dim,
        );
        if self.hide.installed && self.hide.on {
            p.text(
                egui::pos2(pill.min.x + 12.0, pill.min.y + 43.0),
                Align2::LEFT_CENTER,
                "HidHide cloaked",
                FontId::proportional(11.0),
                pal.violet,
            );
        }
    }

    fn hero(&mut self, ui: &mut egui::Ui, status: &EmuStatus, active: bool, pal: Palette) {
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 196.0), Sense::hover());
        paint_hero_backdrop(ui.painter(), rect, status.state, pal);
        let snap = self.emu.latest();
        let (word, state_col) = match status.state {
            EmuState::Running => ("Emulating", pal.green),
            EmuState::Waiting => ("Waiting for pad", pal.amber),
            EmuState::Error => ("Error", pal.red),
            EmuState::DriverMissing => ("Driver missing", pal.red),
            EmuState::Stopped => ("Off", pal.dim),
        };
        let model_title = match self.emu.model() {
            Some(PadModel::DualSenseEdge) => "DualSense Edge",
            Some(PadModel::DualSense) => "DualSense",
            None => "Controller emulation",
        };
        let transport = match self.emu.transport() {
            Transport::Bluetooth => "Bluetooth",
            Transport::Usb => "USB cable",
            Transport::None => "Not connected",
        };
        let uptime = self.emu.connected_since().and_then(|since| {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
            Some(format_uptime(now.saturating_sub(since)))
        });
        let conn_detail = match uptime {
            Some(u) => format!("{transport} · {u}"),
            None => transport.to_string(),
        };
        let ds_opt = snap.as_ref().map(|s| s.ds);
        let battery_pct = ds_opt.map(|d| d.battery_percent).filter(|&b| b >= 0);
        let charge = ds_opt.map(|d| d.charge);
        let battery_text = match battery_pct {
            Some(pct) => {
                let c = match charge {
                    Some(ChargeState::Charging) => " · charging",
                    Some(ChargeState::Full) => " · full",
                    _ => "",
                };
                format!("{pct}%{c}")
            }
            None => "--".to_string(),
        };
        let poll_text = self
            .emu
            .poll_hz()
            .map_or_else(|| "--".to_string(), |hz| format!("{hz} Hz"));

        let note = self.vigem_note.clone().unwrap_or_else(|| {
            if status.state == EmuState::Running {
                "Games see an Xbox 360 pad.".into()
            } else {
                status.message.clone()
            }
        });

        let p = ui.painter().clone();
        // Status pill
        let pill_origin = rect.min + Vec2::new(22.0, 16.0);
        let pill_text_galley =
            p.layout_no_wrap(word.to_string(), FontId::proportional(11.5), state_col);
        let pill_w = (pill_text_galley.size().x + 30.0).max(84.0);
        let pill_rect = Rect::from_min_size(pill_origin, Vec2::new(pill_w, 24.0));
        let pill_bg = if pal.light {
            tint_on(pal.card, state_col, 0.14)
        } else {
            state_col.gamma_multiply(0.14)
        };
        let pill_stroke = if pal.light {
            tint_on(pal.card, state_col, 0.42)
        } else {
            state_col.gamma_multiply(0.45)
        };
        p.rect(
            pill_rect,
            CornerRadius::same(12),
            pill_bg,
            Stroke::new(1.0, pill_stroke),
            StrokeKind::Inside,
        );
        p.circle_filled(
            pill_rect.left_center() + Vec2::new(11.0, 0.0),
            3.5,
            state_col,
        );
        p.galley(
            pill_rect.left_center() + Vec2::new(20.0, -pill_text_galley.size().y * 0.5),
            pill_text_galley,
            state_col,
        );

        // Live chips to the right of the state pill
        let mut chip_x = pill_rect.max.x + 8.0;
        let hide_label = if !self.hide.installed {
            ("HidHide missing", pal.dim)
        } else if self.hide.on {
            ("Real pad hidden", pal.violet)
        } else {
            ("Real pad visible", pal.amber)
        };
        chip_x = draw_chip(
            &p,
            egui::pos2(chip_x, pill_rect.min.y),
            hide_label.0,
            hide_label.1,
            pal,
        );
        if self.emu.is_rumbling() {
            chip_x = draw_chip(
                &p,
                egui::pos2(chip_x, pill_rect.min.y),
                "Rumble active",
                pal.accent,
                pal,
            );
        }
        if let Some(audio) = self.emu.audio() {
            if audio.headphones {
                let txt = if audio.mic && audio.mic_muted {
                    "Headset · Mic muted"
                } else {
                    "Headset"
                };
                draw_chip(&p, egui::pos2(chip_x, pill_rect.min.y), txt, pal.soft, pal);
            } else if audio.mic_muted {
                draw_chip(
                    &p,
                    egui::pos2(chip_x, pill_rect.min.y),
                    "Mic muted",
                    pal.soft,
                    pal,
                );
            }
        }

        // Title + subtitle
        p.text(
            rect.min + Vec2::new(22.0, 48.0),
            Align2::LEFT_TOP,
            model_title,
            semibold(26.0),
            pal.text,
        );
        let g = p.layout(
            note,
            FontId::proportional(13.0),
            pal.soft,
            rect.width() * 0.62,
        );
        p.galley(rect.min + Vec2::new(22.0, 82.0), g, pal.soft);

        // Telemetry strip along bottom-left (all values and battery icon share one vertical center)
        let y_label = rect.max.y - 54.0;
        let y_val_mid = rect.max.y - 27.0;
        let x0 = rect.min.x + 22.0;
        p.text(
            egui::pos2(x0, y_label),
            Align2::LEFT_TOP,
            "Connection",
            FontId::proportional(11.5),
            pal.dim,
        );
        p.text(
            egui::pos2(x0, y_val_mid),
            Align2::LEFT_CENTER,
            conn_detail,
            semibold(14.0),
            pal.text,
        );

        let x1 = x0 + 195.0;
        p.text(
            egui::pos2(x1, y_label),
            Align2::LEFT_TOP,
            "Battery",
            FontId::proportional(11.5),
            pal.dim,
        );
        draw_battery_icon(
            &p,
            egui::pos2(x1, y_val_mid - 5.0),
            battery_pct,
            charge == Some(ChargeState::Charging),
            pal,
        );
        p.text(
            egui::pos2(x1 + 28.0, y_val_mid),
            Align2::LEFT_CENTER,
            battery_text,
            semibold(14.0),
            pal.text,
        );

        let x2 = x1 + 170.0;
        p.text(
            egui::pos2(x2, y_label),
            Align2::LEFT_TOP,
            "Polling",
            FontId::proportional(11.5),
            pal.dim,
        );
        p.text(
            egui::pos2(x2, y_val_mid),
            Align2::LEFT_CENTER,
            poll_text,
            semibold(14.0),
            pal.text,
        );

        if status.state == EmuState::DriverMissing {
            let r = Rect::from_min_size(rect.min + Vec2::new(22.0, 108.0), Vec2::new(196.0, 30.0));
            if ui
                .put(r, egui::Button::new("Install ViGEmBus driver"))
                .clicked()
            {
                self.vigem_note = Some("Installing ViGEmBus (approve the prompt)...".into());
                let (tx, ctx) = (self.tx.clone(), ui.ctx().clone());
                std::thread::spawn(move || {
                    let _ = tx.send(Msg::VigemInstalled(hidhide::install(
                        hidhide::VIGEM_BUS_PACKAGE,
                    )));
                    ctx.request_repaint();
                });
            }
        }

        // Start / Stop button
        let br = Rect::from_min_size(
            egui::pos2(rect.max.x - 22.0 - 176.0, rect.max.y - 18.0 - 46.0),
            Vec2::new(176.0, 46.0),
        );
        let resp = ui.interact(br, ui.scope_id().with("play"), Sense::click());
        let (face, lip, label) = if active {
            (
                pal.amber,
                if pal.light {
                    Color32::from_rgb(0xA1, 0x56, 0x05)
                } else {
                    Color32::from_rgb(0x9A, 0x62, 0x0E)
                },
                "Stop emulation",
            )
        } else {
            (
                pal.green,
                if pal.light {
                    Color32::from_rgb(0x12, 0x73, 0x36)
                } else {
                    Color32::from_rgb(0x1E, 0x7A, 0x46)
                },
                "Start emulation",
            )
        };
        let down = if resp.is_pointer_button_down_on() {
            3.0
        } else {
            0.0
        };
        let f = br.translate(Vec2::new(0.0, down));
        p.rect_filled(br.translate(Vec2::new(0.0, 4.0)), 12, lip);
        p.rect_filled(
            f,
            12,
            if resp.hovered() {
                if pal.light {
                    tint_on(face, Color32::WHITE, 0.10)
                } else {
                    face.gamma_multiply(1.08)
                }
            } else {
                face
            },
        );
        p.text(
            f.center(),
            Align2::CENTER_CENTER,
            label,
            semibold(16.0),
            pal.cta_ink,
        );
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            if self.emu.is_emulating() {
                self.emu.stop();
            } else {
                self.emu.start();
            }
        }
    }

    fn tiles(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let w = (ui.available_width() - 36.0) / 4.0;
        let p = &self.profile;
        let sticks = format!(
            "Deadzone {:.0}% · Curve {:.1}",
            p.left_deadzone * 100.0,
            p.curve
        );
        let flags = format!(
            "Invert Y {} · Swap {}",
            if p.invert_left_y || p.invert_right_y {
                "on"
            } else {
                "off"
            },
            if p.swap_sticks { "on" } else { "off" }
        );
        let remaps = p.remap.as_ref().map_or(0, |m| m.len());
        let maps = if remaps == 0 {
            "Standard layout".to_string()
        } else {
            format!("{remaps} remapped")
        };
        let bar = match p.lightbar_mode {
            LightbarMode::Static => p
                .lightbar
                .clone()
                .unwrap_or_else(|| "Pad's own colour".into()),
            LightbarMode::Battery => "Battery level".into(),
            LightbarMode::Charging => "Charging status".into(),
        };
        let leds = match p.player_mode {
            PlayerLedMode::Leave => "Player LEDs: default",
            PlayerLedMode::Player => "Player LEDs: player #",
            PlayerLedMode::Battery => "Player LEDs: battery",
            PlayerLedMode::Charging => "Player LEDs: charging",
        };
        let hide = if !self.hide.installed {
            "HidHide missing"
        } else if self.hide.on {
            "Real pad hidden"
        } else {
            "Real pad visible"
        };
        let startup = format!(
            "Start with Windows: {}",
            if self.startup_on { "on" } else { "off" }
        );
        let mut go = None;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            if tile(ui, w, pal.red, "Sticks", &sticks, &flags, "Tune", pal) {
                go = Some(Tab::Sticks);
            }
            if tile(
                ui,
                w,
                pal.amber,
                "Buttons",
                &maps,
                "Click a DualSense button to remap",
                "Remap",
                pal,
            ) {
                go = Some(Tab::Buttons);
            }
            if tile(ui, w, pal.green, "Lightbar", &bar, leds, "Customize", pal) {
                go = Some(Tab::Lightbar);
            }
            if tile(ui, w, pal.violet, "System", hide, &startup, "Manage", pal) {
                go = Some(Tab::Settings);
            }
        });
        if let Some(t) = go {
            self.tab = t;
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new("Changes reach the pad instantly and save automatically on release.")
                .size(12.0)
                .color(pal.dim),
        );
    }
}

/// A coloured-top summary card; true when clicked.
#[allow(clippy::too_many_arguments)]
fn tile(
    ui: &mut egui::Ui,
    w: f32,
    top: Color32,
    title: &str,
    big: &str,
    small: &str,
    link: &str,
    pal: Palette,
) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 124.0), Sense::click());
    let p = ui.painter();
    p.rect(
        r,
        CornerRadius::same(12),
        if resp.hovered() { pal.raised } else { pal.card },
        Stroke::new(
            1.0,
            if resp.hovered() {
                pal.outline
            } else {
                pal.border
            },
        ),
        StrokeKind::Inside,
    );
    p.rect_filled(
        Rect::from_min_size(r.min, Vec2::new(w, 4.0)),
        CornerRadius {
            nw: 12,
            ne: 12,
            sw: 0,
            se: 0,
        },
        top,
    );
    p.text(
        r.min + Vec2::new(14.0, 16.0),
        Align2::LEFT_TOP,
        title,
        FontId::proportional(12.0),
        pal.dim,
    );
    let g = p.layout(big.to_string(), semibold(15.0), pal.text, w - 28.0);
    let h = g.size().y;
    p.galley(r.min + Vec2::new(14.0, 36.0), g, pal.text);
    let g = p.layout(
        small.to_string(),
        FontId::proportional(12.0),
        pal.soft,
        w - 28.0,
    );
    p.galley(r.min + Vec2::new(14.0, 44.0 + h), g, pal.soft);
    p.text(
        egui::pos2(r.min.x + 14.0, r.max.y - 18.0),
        Align2::LEFT_CENTER,
        format!("{link} ›"),
        semibold(12.5),
        top,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

/// Hardware studio hero backdrop (adapts cleanly between dark navy-slate and light platinum gradients).
fn paint_hero_backdrop(p: &egui::Painter, r: Rect, state: EmuState, pal: Palette) {
    let (top_l, top_r, bot_l, bot_r) = if pal.light {
        (
            Color32::from_rgb(0xEE, 0xF3, 0xFB),
            match state {
                EmuState::Running => Color32::from_rgb(0xE6, 0xF6, 0xEE),
                EmuState::Error | EmuState::DriverMissing => Color32::from_rgb(0xFB, 0xEC, 0xEE),
                _ => Color32::from_rgb(0xEC, 0xF1, 0xFA),
            },
            Color32::from_rgb(0xFF, 0xFF, 0xFF),
            Color32::from_rgb(0xF8, 0xFA, 0xFE),
        )
    } else {
        (
            Color32::from_rgb(0x16, 0x20, 0x38),
            match state {
                EmuState::Running => Color32::from_rgb(0x14, 0x2A, 0x2E),
                EmuState::Error | EmuState::DriverMissing => Color32::from_rgb(0x2A, 0x16, 0x1E),
                _ => Color32::from_rgb(0x19, 0x22, 0x3B),
            },
            Color32::from_rgb(0x11, 0x15, 0x21),
            Color32::from_rgb(0x10, 0x16, 0x24),
        )
    };

    p.rect_filled(r, 16, bot_l);
    let inner = r.shrink(1.0);
    let mut m = egui::Mesh::default();
    for (pt, col) in [
        (inner.left_top(), top_l),
        (inner.right_top(), top_r),
        (inner.right_bottom(), bot_r),
        (inner.left_bottom(), bot_l),
    ] {
        m.colored_vertex(pt, col);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    let cp = p.with_clip_rect(r);
    cp.add(m);

    let glow_center = egui::pos2(r.max.x - 110.0, r.min.y + 44.0);
    let glow_col = match state {
        EmuState::Running => pal.green,
        EmuState::Error | EmuState::DriverMissing => pal.red,
        _ => pal.accent,
    };
    let (a1, a2, ring_col) = if pal.light {
        (
            Color32::from_rgba_unmultiplied(glow_col.r(), glow_col.g(), glow_col.b(), 14),
            Color32::from_rgba_unmultiplied(glow_col.r(), glow_col.g(), glow_col.b(), 18),
            Color32::from_rgba_unmultiplied(0x25, 0x45, 0x80, 14),
        )
    } else {
        (
            glow_col.gamma_multiply(0.06),
            glow_col.gamma_multiply(0.08),
            Color32::from_white_alpha(10),
        )
    };
    cp.circle_filled(glow_center, 110.0, a1);
    cp.circle_filled(glow_center, 58.0, a2);
    for rad in [70.0, 115.0, 160.0] {
        cp.circle_stroke(
            egui::pos2(r.max.x - 95.0, r.max.y - 45.0),
            rad,
            Stroke::new(1.0, ring_col),
        );
    }

    p.rect_stroke(
        r,
        CornerRadius::same(16),
        Stroke::new(1.0, pal.border),
        StrokeKind::Inside,
    );
}

fn tint_on(base: Color32, tint: Color32, k: f32) -> Color32 {
    let m = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * k) as u8;
    Color32::from_rgb(
        m(base.r(), tint.r()),
        m(base.g(), tint.g()),
        m(base.b(), tint.b()),
    )
}

fn draw_chip(p: &egui::Painter, pos: Pos2, label: &str, col: Color32, pal: Palette) -> f32 {
    let g = p.layout_no_wrap(label.to_string(), FontId::proportional(11.0), col);
    let w = g.size().x + 18.0;
    let r = Rect::from_min_size(pos, Vec2::new(w, 24.0));
    let bg = if pal.light {
        tint_on(pal.card, col, 0.12)
    } else {
        col.gamma_multiply(0.11)
    };
    let border = if pal.light {
        tint_on(pal.card, col, 0.35)
    } else {
        col.gamma_multiply(0.35)
    };
    p.rect(
        r,
        CornerRadius::same(12),
        bg,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    p.galley(
        r.center() - Vec2::new(g.size().x * 0.5, g.size().y * 0.5),
        g,
        col,
    );
    r.max.x + 8.0
}

fn draw_battery_icon(p: &egui::Painter, pos: Pos2, pct: Option<i32>, charging: bool, pal: Palette) {
    let body = Rect::from_min_size(pos, Vec2::new(20.0, 11.0));
    let tip = Rect::from_min_size(pos + Vec2::new(20.5, 3.0), Vec2::new(2.0, 5.0));
    p.rect_stroke(
        body,
        CornerRadius::same(2),
        Stroke::new(1.2, pal.soft),
        StrokeKind::Inside,
    );
    p.rect_filled(tip, 1, pal.soft);
    if let Some(val) = pct {
        let ratio = (val as f32 / 100.0).clamp(0.0, 1.0);
        let fill_col = if charging {
            pal.amber
        } else if val <= 19 {
            pal.red
        } else if val <= 39 {
            pal.amber
        } else {
            pal.green
        };
        let fill_w = (16.0 * ratio).max(if val > 0 { 2.0 } else { 0.0 });
        p.rect_filled(
            Rect::from_min_size(pos + Vec2::new(2.0, 2.0), Vec2::new(fill_w, 7.0)),
            1,
            fill_col,
        );
    }
}

fn draw_theme_icon(p: &egui::Painter, c: Pos2, is_light: bool, col: Color32) {
    let s = Stroke::new(1.4, col);
    if is_light {
        // Sun
        p.circle_stroke(c, 3.2, s);
        for i in 0..8 {
            let a = i as f32 * std::f32::consts::TAU / 8.0;
            let dir = Vec2::new(a.cos(), a.sin());
            p.line_segment([c + dir * 5.0, c + dir * 6.8], s);
        }
    } else {
        // Crescent moon
        p.circle_stroke(c, 5.2, s);
        p.circle_filled(c + Vec2::new(2.4, -1.8), 3.6, Palette::dark().card);
    }
}

fn draw_nav_icon(p: &egui::Painter, tab: Tab, c: Pos2, col: Color32) {
    let s = Stroke::new(1.5, col);
    match tab {
        Tab::Dashboard => {
            for (dx, dy) in [(-4.5, -4.5), (1.5, -4.5), (-4.5, 1.5), (1.5, 1.5)] {
                p.rect_stroke(
                    Rect::from_min_size(c + Vec2::new(dx, dy), Vec2::splat(4.0)),
                    CornerRadius::same(1),
                    s,
                    StrokeKind::Inside,
                );
            }
        }
        Tab::Sticks => {
            p.circle_stroke(c, 6.0, s);
            p.circle_filled(c + Vec2::new(1.5, -1.5), 2.2, col);
        }
        Tab::Buttons => {
            p.circle_stroke(c + Vec2::new(0.0, -4.5), 2.0, s);
            p.circle_stroke(c + Vec2::new(0.0, 4.5), 2.0, s);
            p.circle_stroke(c + Vec2::new(-4.5, 0.0), 2.0, s);
            p.circle_stroke(c + Vec2::new(4.5, 0.0), 2.0, s);
        }
        Tab::Lightbar => {
            p.circle_stroke(c, 3.2, s);
            for a in 0..6 {
                let ang = a as f32 * std::f32::consts::TAU / 6.0;
                let dir = Vec2::new(ang.cos(), ang.sin());
                p.line_segment([c + dir * 5.2, c + dir * 7.2], s);
            }
        }
        Tab::Settings => {
            for dy in [-3.5, 3.5] {
                p.line_segment([c + Vec2::new(-6.0, dy), c + Vec2::new(6.0, dy)], s);
            }
            p.circle_filled(c + Vec2::new(-2.0, -3.5), 2.2, col);
            p.circle_filled(c + Vec2::new(2.5, 3.5), 2.2, col);
        }
    }
}

fn card(ui: &mut egui::Ui, pal: Palette, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(pal.card)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(14)
        .inner_margin(Margin::same(20))
        .show(ui, |ui| ui.vertical(add));
}

// ---------- dashboard ----------

impl App {
    fn dashboard(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let status = self
            .status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let active = matches!(
            status.state,
            EmuState::Running | EmuState::Waiting | EmuState::Error | EmuState::DriverMissing
        );
        self.hero(ui, &status, active, pal);
        ui.add_space(12.0);
        self.live_card(ui, pal);
        ui.add_space(12.0);
        self.tiles(ui, pal);
    }

    fn settings(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, pal: Palette) {
        // Card 1: Appearance (Light / Dark / System)
        card(ui, pal, |ui| {
            ui.set_width(ui.available_width().max(0.0));
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Appearance")
                        .font(semibold(15.5))
                        .color(pal.text),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let active_txt = if pal.light { "Light" } else { "Dark" };
                    ui.label(RichText::new(active_txt).size(12.5).color(pal.accent));
                });
            });
            ui.add_space(8.0);
            let mut next_mode = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                for (mode, label) in [
                    (ThemeMode::Dark, "Dark"),
                    (ThemeMode::Light, "Light"),
                    (ThemeMode::System, "System (Windows)"),
                ] {
                    if pill_chip(ui, label, self.prefs.theme == mode, pal.accent, pal) {
                        next_mode = Some(mode);
                    }
                }
            });
            if let Some(m) = next_mode {
                self.set_theme(ctx, m);
            }
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "Theme, window size, and deadzone link state are saved automatically.",
                )
                .size(11.5)
                .color(pal.dim),
            );
        });

        ui.add_space(12.0);

        // Card 2: HidHide cloaking
        card(ui, pal, |ui| {
            ui.set_width(ui.available_width().max(0.0));
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Controller cloaking (HidHide)")
                        .font(semibold(15.5))
                        .color(pal.text),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (badge, col) = if !self.hide.installed {
                        ("Missing", pal.red)
                    } else if self.hide.on {
                        ("Cloaked", pal.violet)
                    } else {
                        ("Visible", pal.amber)
                    };
                    ui.label(RichText::new(badge).size(12.5).color(col));
                });
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(self.hide.installed && !self.hide.busy, |ui| {
                    let mut on = self.hide.on;
                    if toggle(ui, &mut on, pal).clicked() {
                        self.hide.busy = true;
                        self.hide.text = "Waiting for admin approval (UAC)...".into();
                        let (tx, ctx) = (self.tx.clone(), ctx.clone());
                        let (hh_installed, hh_on) =
                            (self.hidhide_installed.clone(), self.hidhide_on.clone());
                        std::thread::spawn(move || {
                            let exe = std::env::current_exe()
                                .map(|p| p.display().to_string())
                                .unwrap_or_default();
                            let ok = hidhide::set_hidden(on, &exe);
                            let installed = hidhide::is_installed();
                            let cloak = installed && hidhide::is_cloak_on();
                            hh_installed.store(installed, Relaxed);
                            hh_on.store(cloak, Relaxed);
                            let _ = tx.send(Msg::HideDone {
                                ok,
                                installed,
                                on: cloak,
                            });
                            ctx.request_repaint();
                        });
                    }
                });
                ui.vertical(|ui| {
                    ui.label(RichText::new("Hide real pad").size(14.0).color(pal.text));
                    let text = if self.hide.text.is_empty() {
                        hide_text(self.hide.installed, self.hide.on)
                    } else {
                        self.hide.text.clone()
                    };
                    ui.add(egui::Label::new(RichText::new(text).size(12.0).color(pal.dim)).wrap());
                });
            });
            if !self.hide.installed && !self.hide.busy {
                ui.add_space(8.0);
                if ui.button("Install HidHide").clicked() {
                    self.hide.busy = true;
                    self.hide.text = "Installing HidHide (approve the prompts)...".into();
                    let (tx, ctx) = (self.tx.clone(), ctx.clone());
                    let (hh_installed, hh_on) =
                        (self.hidhide_installed.clone(), self.hidhide_on.clone());
                    std::thread::spawn(move || {
                        let ok = hidhide::install(hidhide::HIDHIDE_PACKAGE);
                        let installed = hidhide::is_installed();
                        let cloak = installed && hidhide::is_cloak_on();
                        hh_installed.store(installed, Relaxed);
                        hh_on.store(cloak, Relaxed);
                        let _ = tx.send(Msg::HidHideInstalled {
                            ok,
                            installed,
                            on: cloak,
                        });
                        ctx.request_repaint();
                    });
                }
            }
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "HidHide hides the connection currently active. When switching between USB and Bluetooth, toggle it off and on again.",
                )
                .size(11.5)
                .color(pal.dim),
            );
        });

        ui.add_space(12.0);

        // Card 3: Startup & Tray
        card(ui, pal, |ui| {
            ui.set_width(ui.available_width().max(0.0));
            ui.label(
                RichText::new("Startup and tray")
                    .font(semibold(15.5))
                    .color(pal.text),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let mut on = self.startup_on;
                if toggle(ui, &mut on, pal).clicked() {
                    set_startup(on);
                    self.startup_on = startup_enabled();
                }
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Start with Windows (in tray)")
                            .size(14.0)
                            .color(pal.text),
                    );
                    ui.label(
                        RichText::new(
                            "Closing the window hides it to the system tray while emulation stays active.",
                        )
                        .size(12.0)
                        .color(pal.dim),
                    );
                });
            });
        });

        ui.add_space(12.0);

        // Card 4: Profile & Diagnostics
        card(ui, pal, |ui| {
            ui.set_width(ui.available_width().max(0.0));
            ui.label(
                RichText::new("Profile and diagnostics")
                    .font(semibold(15.5))
                    .color(pal.text),
            );
            ui.add_space(8.0);
            let status = self
                .status
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            let vigem_text = if status.state == EmuState::DriverMissing {
                "Not installed"
            } else {
                "Ready"
            };
            let vigem_col = if status.state == EmuState::DriverMissing {
                pal.red
            } else {
                pal.green
            };
            egui::Grid::new("diag_grid")
                .num_columns(2)
                .spacing([16.0, 6.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("ViGEmBus driver").size(12.5).color(pal.dim));
                    ui.label(RichText::new(vigem_text).size(12.5).color(vigem_col));
                    ui.end_row();

                    ui.label(RichText::new("Profile file").size(12.5).color(pal.dim));
                    ui.label(
                        RichText::new(self.profile_path.display().to_string())
                            .size(12.0)
                            .color(pal.soft),
                    );
                    ui.end_row();

                    ui.label(RichText::new("Preferences file").size(12.5).color(pal.dim));
                    ui.label(
                        RichText::new(self.prefs_path.display().to_string())
                            .size(12.0)
                            .color(pal.soft),
                    );
                    ui.end_row();

                    ui.label(RichText::new("Status telemetry").size(12.5).color(pal.dim));
                    ui.label(
                        RichText::new(status_file::default_path().display().to_string())
                            .size(12.0)
                            .color(pal.soft),
                    );
                    ui.end_row();
                });
            ui.add_space(12.0);
            if ui.button("Reset controller profile").clicked() {
                self.profile = MapProfile::default();
                self.link_deadzones = true;
                self.prefs.link_deadzones = Some(true);
                self.save_prefs_now();
                self.hex_text.clear();
                self.apply();
            }
        });
    }

    fn live_card(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let snap = self.emu.latest();
        let emulating = self.emu.is_emulating() && snap.is_some();
        let (ds, x) = match &snap {
            Some(s) => (Some(s.ds), Some(s.x360)),
            None => (None, None),
        };
        let ds_buttons = ds.map_or(0, |d| d.buttons);
        let x_buttons = x.map_or(0, |x| x.buttons);
        let (ds_lx, ds_ly, ds_rx, ds_ry) =
            ds.map_or((128, 128, 128, 128), |d| (d.lx, d.ly, d.rx, d.ry));
        let (x_lx, x_ly, x_rx, x_ry) = x.map_or((128, 128, 128, 128), |x| {
            (
                padview::x360_axis_to_u8(x.left_x, false),
                padview::x360_axis_to_u8(x.left_y, true),
                padview::x360_axis_to_u8(x.right_x, false),
                padview::x360_axis_to_u8(x.right_y, true),
            )
        });
        let lightbar =
            resolve(&self.profile, ds.as_ref()).map(|(r, g, b)| Color32::from_rgb(r, g, b));
        let player_leds = resolve_leds(&self.profile, ds.as_ref());
        let rumbling = self.emu.is_rumbling();

        card(ui, pal, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Live input")
                        .font(semibold(15.5))
                        .color(pal.text),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (badge, col) = if emulating {
                        ("Translating", pal.green)
                    } else {
                        ("Idle", pal.dim)
                    };
                    ui.label(RichText::new(badge).size(12.5).color(col));
                    if let Some(hz) = self.emu.poll_hz() {
                        ui.label(
                            RichText::new(format!("{hz} Hz  ·"))
                                .size(12.0)
                                .color(pal.dim),
                        );
                    }
                });
            });
            ui.add_space(8.0);

            let avail_w = ui.available_width();
            let arrow_w = 34.0;
            let col_w = ((avail_w - arrow_w) * 0.5).max(160.0);
            let pad_scale = ((col_w - 20.0) / padview::CANVAS.x).clamp(0.90, 1.06);
            let pad_h = padview::CANVAS.y * pad_scale;

            // In light mode, frame both controllers on a soft cool-slate studio stage so the white shells pop
            let stage_pad = if pal.light { 6.0 } else { 0.0 };
            let stage_frame = |ui: &mut egui::Ui, add: Box<dyn FnOnce(&mut egui::Ui) + '_>| {
                if pal.light {
                    egui::Frame::new()
                        .fill(pal.stage)
                        .stroke(Stroke::new(1.0, pal.border))
                        .corner_radius(12)
                        .inner_margin(Margin::symmetric(8, 4))
                        .show(ui, |ui| add(ui));
                } else {
                    add(ui);
                }
            };

            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.allocate_ui(Vec2::new(col_w, pad_h + 40.0 + stage_pad), |ui| {
                    ui.vertical_centered(|ui| {
                        stage_frame(
                            ui,
                            Box::new(|ui| {
                                padview::show(
                                    ui,
                                    &self.pads,
                                    pad_scale,
                                    &PadInput {
                                        xbox: false,
                                        pressed: &|k| {
                                            DS_BUTTONS
                                                .iter()
                                                .any(|(n, b)| *n == k && ds_buttons & b.bit() != 0)
                                        },
                                        l2: ds.map_or(0, |d| d.l2),
                                        r2: ds.map_or(0, |d| d.r2),
                                        left: (ds_lx, ds_ly),
                                        right: (ds_rx, ds_ry),
                                        lightbar,
                                        player_leds,
                                        rumbling,
                                    },
                                );
                            }),
                        );
                        ui.add_space(5.0);
                        trigger_strip(
                            ui,
                            padview::CANVAS.x * pad_scale,
                            "L2",
                            ds.map_or(0, |d| d.l2),
                            "R2",
                            ds.map_or(0, |d| d.r2),
                            pal.accent,
                            pal,
                        );
                        ui.add_space(2.0);
                        ui.label(RichText::new("PS5 DualSense").size(12.5).color(pal.soft));
                    });
                });

                let (arrow_rect, _) =
                    ui.allocate_exact_size(Vec2::new(arrow_w, pad_h + stage_pad), Sense::hover());
                let ap = ui.painter();
                let ac = arrow_rect.center();
                let acol = if emulating { pal.accent } else { pal.dim };
                ap.circle(
                    ac,
                    12.0,
                    pal.well,
                    Stroke::new(
                        1.0,
                        if emulating {
                            pal.accent.gamma_multiply(0.55)
                        } else {
                            pal.border
                        },
                    ),
                );
                ap.text(
                    ac,
                    Align2::CENTER_CENTER,
                    "→",
                    FontId::proportional(14.0),
                    acol,
                );

                ui.allocate_ui(Vec2::new(col_w, pad_h + 40.0 + stage_pad), |ui| {
                    ui.vertical_centered(|ui| {
                        stage_frame(
                            ui,
                            Box::new(|ui| {
                                padview::show(
                                    ui,
                                    &self.pads,
                                    pad_scale,
                                    &PadInput {
                                        xbox: true,
                                        pressed: &|k| {
                                            X360_BUTTONS
                                                .iter()
                                                .any(|(n, b)| *n == k && x_buttons & b.bits() != 0)
                                        },
                                        l2: x.map_or(0, |x| x.left_trigger),
                                        r2: x.map_or(0, |x| x.right_trigger),
                                        left: (x_lx, x_ly),
                                        right: (x_rx, x_ry),
                                        lightbar: None,
                                        player_leds: None,
                                        rumbling,
                                    },
                                );
                            }),
                        );
                        ui.add_space(5.0);
                        trigger_strip(
                            ui,
                            padview::CANVAS.x * pad_scale,
                            "LT",
                            x.map_or(0, |x| x.left_trigger),
                            "RT",
                            x.map_or(0, |x| x.right_trigger),
                            pal.green,
                            pal,
                        );
                        ui.add_space(2.0);
                        ui.label(RichText::new("Xbox 360 output").size(12.5).color(pal.soft));
                    });
                });
            });
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn trigger_strip(
    ui: &mut egui::Ui,
    width: f32,
    l_lbl: &str,
    l: u8,
    r_lbl: &str,
    r: u8,
    fill_col: Color32,
    pal: Palette,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width.min(280.0), 14.0), Sense::hover());
    let p = ui.painter();
    let half = (rect.width() - 16.0) * 0.5;
    for (i, (lbl, val)) in [(l_lbl, l), (r_lbl, r)].into_iter().enumerate() {
        let bx = if i == 0 {
            rect.min.x
        } else {
            rect.max.x - half
        };
        let label_r = Rect::from_min_size(egui::pos2(bx, rect.min.y), Vec2::new(22.0, 14.0));
        p.text(
            label_r.left_center(),
            Align2::LEFT_CENTER,
            lbl,
            FontId::proportional(10.5),
            pal.dim,
        );
        let bar = Rect::from_min_size(
            egui::pos2(bx + 22.0, rect.min.y + 4.0),
            Vec2::new((half - 52.0).max(20.0), 6.0),
        );
        p.rect_filled(bar, 3, pal.well);
        let ratio = f32::from(val) / 255.0;
        if ratio > 0.0 {
            p.rect_filled(
                Rect::from_min_size(bar.min, Vec2::new(bar.width() * ratio, bar.height())),
                3,
                fill_col,
            );
        }
        p.text(
            egui::pos2(bx + half, rect.center().y),
            Align2::RIGHT_CENTER,
            format!("{:.0}%", ratio * 100.0),
            FontId::proportional(10.5),
            pal.soft,
        );
    }
}

fn hide_text(installed: bool, on: bool) -> String {
    if !installed {
        "HidHide is not installed. It is needed to hide the real pad from games.".into()
    } else if on {
        "Real pad is hidden from games.".into()
    } else {
        "Real pad is visible to games (double input possible).".into()
    }
}

/// iOS-style switch; the caller reads the new value from `on` after a click.
fn toggle(ui: &mut egui::Ui, on: &mut bool, pal: Palette) -> egui::Response {
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(42.0, 22.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool(resp.id, *on);
    let fill = if *on {
        tint_on(pal.raised, pal.accent, 0.35 + 0.65 * t)
    } else {
        pal.raised
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(11),
        fill,
        Stroke::new(1.0, if *on { pal.accent } else { pal.outline }),
        StrokeKind::Inside,
    );
    let x = egui::lerp((rect.left() + 11.0)..=(rect.right() - 11.0), t);
    ui.painter().circle(
        egui::pos2(x, rect.center().y),
        7.5,
        Color32::WHITE,
        Stroke::new(if pal.light && !*on { 0.8 } else { 0.0 }, pal.outline),
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

// ---------- tuning tabs ----------

impl App {
    fn sticks(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let snap = self.emu.latest();
        let avail = ui.available_width();
        let left_w = ((avail - 12.0) * 0.52).max(260.0);
        let right_w = (avail - 12.0 - left_w).max(240.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.allocate_ui(Vec2::new(left_w, 0.0), |ui| {
                card(ui, pal, |ui| {
                    ui.set_width(ui.available_width().max(0.0));
                    let mut changed = false;

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Deadzones")
                                .font(semibold(15.0))
                                .color(pal.text),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .checkbox(&mut self.link_deadzones, "Link L & R")
                                .changed()
                            {
                                self.prefs.link_deadzones = Some(self.link_deadzones);
                                self.prefs_dirty = true;
                                if self.link_deadzones {
                                    self.profile.right_deadzone = self.profile.left_deadzone;
                                    changed = true;
                                }
                            }
                        });
                    });
                    ui.add_space(6.0);

                    let l_label = if self.link_deadzones {
                        "Stick deadzone"
                    } else {
                        "Left stick deadzone"
                    };
                    ui.label(RichText::new(l_label).size(13.0).color(pal.soft));
                    let mut ldz_pct = self.profile.left_deadzone * 100.0;
                    if ui
                        .add(
                            egui::Slider::new(&mut ldz_pct, 0.0..=40.0)
                                .step_by(0.5)
                                .suffix("%"),
                        )
                        .changed()
                    {
                        self.profile.left_deadzone = ldz_pct / 100.0;
                        if self.link_deadzones {
                            self.profile.right_deadzone = self.profile.left_deadzone;
                        }
                        changed = true;
                    }

                    if !self.link_deadzones {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Right stick deadzone")
                                .size(13.0)
                                .color(pal.soft),
                        );
                        let mut rdz_pct = self.profile.right_deadzone * 100.0;
                        if ui
                            .add(
                                egui::Slider::new(&mut rdz_pct, 0.0..=40.0)
                                    .step_by(0.5)
                                    .suffix("%"),
                            )
                            .changed()
                        {
                            self.profile.right_deadzone = rdz_pct / 100.0;
                            changed = true;
                        }
                    }

                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("Response curve (1.0 = linear)")
                            .size(13.0)
                            .color(pal.soft),
                    );
                    changed |= ui
                        .add(egui::Slider::new(&mut self.profile.curve, 1.0..=3.0).step_by(0.01))
                        .changed();

                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("Trigger threshold")
                            .size(13.0)
                            .color(pal.soft),
                    );
                    changed |= ui
                        .add(egui::Slider::new(
                            &mut self.profile.trigger_threshold,
                            0..=100,
                        ))
                        .changed();

                    ui.add_space(12.0);
                    ui.label(RichText::new("Axes").font(semibold(15.0)).color(pal.text));
                    ui.add_space(4.0);
                    changed |= ui
                        .checkbox(&mut self.profile.invert_left_y, "Invert left stick Y")
                        .changed();
                    changed |= ui
                        .checkbox(&mut self.profile.invert_right_y, "Invert right stick Y")
                        .changed();
                    changed |= ui
                        .checkbox(&mut self.profile.swap_sticks, "Swap left and right sticks")
                        .changed();

                    ui.add_space(12.0);
                    if ui.button("Reset sticks & triggers").clicked() {
                        let def = MapProfile::default();
                        self.profile.left_deadzone = def.left_deadzone;
                        self.profile.right_deadzone = def.right_deadzone;
                        self.profile.curve = def.curve;
                        self.profile.trigger_threshold = def.trigger_threshold;
                        self.profile.invert_left_y = def.invert_left_y;
                        self.profile.invert_right_y = def.invert_right_y;
                        self.profile.swap_sticks = def.swap_sticks;
                        self.link_deadzones = true;
                        self.prefs.link_deadzones = Some(true);
                        self.prefs_dirty = true;
                        changed = true;
                    }
                    if changed {
                        self.apply();
                    }
                });
            });

            ui.allocate_ui(Vec2::new(right_w, 0.0), |ui| {
                card(ui, pal, |ui| {
                    ui.set_width(ui.available_width().max(0.0));
                    ui.label(
                        RichText::new("Live telemetry & curve")
                            .font(semibold(15.0))
                            .color(pal.text),
                    );
                    ui.add_space(8.0);

                    let ds = snap.map(|s| s.ds);
                    let x = snap.map(|s| s.x360);
                    let (dlx, dly, drx, dry) =
                        ds.map_or((128, 128, 128, 128), |d| (d.lx, d.ly, d.rx, d.ry));
                    let (xlx, xly, xrx, xry) =
                        x.map_or((0, 0, 0, 0), |x| (x.left_x, x.left_y, x.right_x, x.right_y));

                    ui.columns(2, |cols| {
                        cols[0].vertical_centered(|ui| {
                            stick_radar(
                                ui,
                                "Left stick",
                                self.profile.left_deadzone,
                                (dlx, dly),
                                (xlx, xly),
                                pal,
                            );
                        });
                        cols[1].vertical_centered(|ui| {
                            stick_radar(
                                ui,
                                "Right stick",
                                self.profile.right_deadzone,
                                (drx, dry),
                                (xrx, xry),
                                pal,
                            );
                        });
                    });

                    ui.add_space(12.0);
                    ui.label(RichText::new("Response curve").size(12.5).color(pal.dim));
                    ui.add_space(4.0);
                    let live_mag = ((f32::from(dlx) - 128.0).hypot(f32::from(dly) - 128.0) / 128.0)
                        .clamp(0.0, 1.0);
                    curve_graph(
                        ui,
                        self.profile.left_deadzone,
                        self.profile.curve,
                        live_mag,
                        pal,
                    );

                    ui.add_space(12.0);
                    ui.label(RichText::new("Trigger cutoff").size(12.5).color(pal.dim));
                    ui.add_space(4.0);
                    trigger_threshold_bar(
                        ui,
                        "L2 → LT",
                        ds.map_or(0, |d| d.l2),
                        x.map_or(0, |x| x.left_trigger),
                        self.profile.trigger_threshold,
                        pal,
                    );
                    ui.add_space(6.0);
                    trigger_threshold_bar(
                        ui,
                        "R2 → RT",
                        ds.map_or(0, |d| d.r2),
                        x.map_or(0, |x| x.right_trigger),
                        self.profile.trigger_threshold,
                        pal,
                    );
                });
            });
        });
    }

    fn buttons(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let ds_buttons = self.emu.latest().map_or(0, |s| s.ds.buttons);
        card(ui, pal, |ui| {
            ui.set_width(ui.available_width().max(0.0));
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("1. Pick a DualSense button")
                        .font(semibold(14.5))
                        .color(pal.text),
                );
                ui.label(
                    RichText::new("(amber = remapped · green = pressed)")
                        .size(12.0)
                        .color(pal.dim),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.profile.remap.is_some() && ui.button("Reset all remaps").clicked() {
                        self.profile.remap = None;
                        self.apply();
                    }
                });
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                for (name, b) in DS_BUTTONS {
                    let over = self.profile.remap.as_ref().and_then(|r| r.get(&b)).copied();
                    let target = match over {
                        None => {
                            mapper::default_for(b).map_or("-".to_string(), |t| format!("{t:?}"))
                        }
                        Some(X360Button::None) => "off".to_string(),
                        Some(t) => format!("{t:?}"),
                    };
                    let live_down = ds_buttons & b.bit() != 0;
                    let selected = b == self.remap_sel;
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(112.0, 50.0), Sense::click());
                    let p = ui.painter();
                    let bg = if live_down {
                        tint_on(pal.raised, pal.green, 0.20)
                    } else if selected {
                        tint_on(pal.raised, pal.accent, 0.16)
                    } else if resp.hovered() {
                        pal.hover
                    } else {
                        pal.raised
                    };
                    let stroke_col = if live_down {
                        pal.green
                    } else if selected {
                        pal.accent
                    } else if over.is_some() {
                        tint_on(pal.border, pal.amber, 0.65)
                    } else {
                        pal.border
                    };
                    p.rect(
                        rect,
                        CornerRadius::same(8),
                        bg,
                        Stroke::new(if selected || live_down { 1.5 } else { 1.0 }, stroke_col),
                        StrokeKind::Inside,
                    );
                    p.text(
                        rect.center() - Vec2::new(0.0, 8.0),
                        Align2::CENTER_CENTER,
                        name,
                        semibold(13.5),
                        pal.text,
                    );
                    p.text(
                        rect.center() + Vec2::new(0.0, 10.0),
                        Align2::CENTER_CENTER,
                        format!("→ {target}"),
                        FontId::proportional(11.5),
                        if live_down {
                            pal.green
                        } else if over.is_none() {
                            pal.dim
                        } else {
                            pal.amber
                        },
                    );
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        self.remap_sel = b;
                    }
                }
            });

            ui.add_space(16.0);
            let sel = self.remap_sel;
            let sel_name = DS_BUTTONS
                .iter()
                .find(|(_, b)| *b == sel)
                .map_or("", |(n, _)| n);
            ui.label(
                RichText::new(format!("2. {sel_name} acts as:"))
                    .font(semibold(14.5))
                    .color(pal.text),
            );
            ui.add_space(8.0);
            let cur = self
                .profile
                .remap
                .as_ref()
                .and_then(|r| r.get(&sel))
                .copied();
            let def = mapper::default_for(sel);
            let mut pick: Option<Option<X360Button>> = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(6.0);
                let default_label = def.map_or("Default (unmapped)".to_string(), |d| {
                    format!("Default ({d:?})")
                });
                if pill_chip(ui, &default_label, cur.is_none(), pal.accent, pal) {
                    pick = Some(None);
                }
                if pill_chip(
                    ui,
                    "Off (Disabled)",
                    cur == Some(X360Button::None),
                    pal.red,
                    pal,
                ) {
                    pick = Some(Some(X360Button::None));
                }
                for (name, t) in X360_BUTTONS {
                    if pill_chip(ui, name, cur == Some(t), pal.amber, pal) {
                        pick = Some(Some(t));
                    }
                }
            });
            if let Some(choice) = pick {
                let mut map: BTreeMap<DsButton, X360Button> =
                    self.profile.remap.clone().unwrap_or_default();
                match choice {
                    None => {
                        map.remove(&sel);
                    }
                    Some(t) => {
                        map.insert(sel, t);
                    }
                }
                self.profile.remap = (!map.is_empty()).then_some(map);
                self.apply();
            }
        });
    }

    fn lightbar(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let ds = self.emu.latest().map(|s| s.ds);
        let resolved_bar = resolve(&self.profile, ds.as_ref());
        let resolved_leds = resolve_leds(&self.profile, ds.as_ref());

        // Live preview card (always uses dark preview well so glowing RGB lightbar & white LEDs stay vivid)
        card(ui, pal, |ui| {
            ui.set_width(ui.available_width().max(0.0));
            ui.label(
                RichText::new("Live touchpad preview")
                    .font(semibold(14.5))
                    .color(pal.text),
            );
            ui.add_space(8.0);
            let (rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 94.0), Sense::hover());
            let p = ui.painter();
            let preview_bg = Color32::from_rgb(0x13, 0x17, 0x22);
            p.rect(
                rect,
                CornerRadius::same(10),
                preview_bg,
                Stroke::new(1.0, pal.border),
                StrokeKind::Inside,
            );

            let pad =
                Rect::from_center_size(rect.center() - Vec2::new(0.0, 6.0), Vec2::new(170.0, 60.0));
            let bar_col = resolved_bar.map_or(Color32::from_rgb(0x4F, 0x9D, 0xFF), |(r, g, b)| {
                Color32::from_rgb(r, g, b)
            });
            let u = vec![
                egui::pos2(pad.min.x - 2.0, pad.min.y + 4.0),
                egui::pos2(pad.min.x - 2.0, pad.max.y + 2.0),
                egui::pos2(pad.max.x + 2.0, pad.max.y + 2.0),
                egui::pos2(pad.max.x + 2.0, pad.min.y + 4.0),
            ];
            p.add(Shape::line(
                u.clone(),
                Stroke::new(9.0, bar_col.gamma_multiply(0.22)),
            ));
            p.add(Shape::line(
                u.clone(),
                Stroke::new(4.5, bar_col.gamma_multiply(0.55)),
            ));
            p.add(Shape::line(u, Stroke::new(2.0, bar_col)));
            p.rect(
                pad,
                CornerRadius::same(8),
                Color32::from_rgb(0x22, 0x26, 0x32),
                Stroke::new(1.0, Color32::from_rgb(0x38, 0x42, 0x58)),
                StrokeKind::Inside,
            );

            let led_mask = resolved_leds.unwrap_or(0);
            for i in 0..5u8 {
                let cx = rect.center().x + (f32::from(i) - 2.0) * 14.0;
                let cy = rect.max.y - 12.0;
                let on = (led_mask & (1 << i)) != 0;
                if on {
                    p.circle_filled(
                        egui::pos2(cx, cy),
                        4.5,
                        Color32::from_rgb(0x4F, 0x9D, 0xFF).gamma_multiply(0.40),
                    );
                    p.circle_filled(egui::pos2(cx, cy), 2.2, Color32::from_rgb(0xF2, 0xF5, 0xFA));
                } else {
                    p.circle_filled(egui::pos2(cx, cy), 2.0, Color32::from_rgb(0x30, 0x38, 0x4C));
                }
            }
        });

        ui.add_space(12.0);

        card(ui, pal, |ui| {
            ui.set_width(ui.available_width().max(0.0));
            let mut changed = false;

            ui.label(
                RichText::new("Lightbar mode")
                    .font(semibold(14.5))
                    .color(pal.text),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                for (mode, label) in [
                    (LightbarMode::Static, "Static colour"),
                    (LightbarMode::Battery, "Battery level"),
                    (LightbarMode::Charging, "Charging status"),
                ] {
                    if pill_chip(
                        ui,
                        label,
                        self.profile.lightbar_mode == mode,
                        pal.accent,
                        pal,
                    ) {
                        self.profile.lightbar_mode = mode;
                        changed = true;
                    }
                }
            });

            if self.profile.lightbar_mode == LightbarMode::Static {
                ui.add_space(12.0);
                ui.label(RichText::new("Presets").size(13.0).color(pal.soft));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                    for (name, hex) in PRESETS {
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
                        let c = parse_colour(Some(hex))
                            .map_or(Color32::WHITE, |(r, g, b)| Color32::from_rgb(r, g, b));
                        let selected = self
                            .profile
                            .lightbar
                            .as_deref()
                            .is_some_and(|h| h.eq_ignore_ascii_case(hex));
                        if selected {
                            ui.painter().circle_stroke(
                                rect.center(),
                                17.5,
                                Stroke::new(2.0, pal.text),
                            );
                        }
                        ui.painter()
                            .circle(rect.center(), 14.5, c, Stroke::new(1.0, pal.outline));
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if resp.on_hover_text(name).clicked() {
                            self.profile.lightbar = Some(hex.to_string());
                            self.hex_text = hex.to_string();
                            changed = true;
                        }
                    }
                });

                ui.add_space(10.0);
                ui.label(RichText::new("Custom RGB").size(13.0).color(pal.soft));
                let (mut r, mut g, mut b) =
                    parse_colour(self.profile.lightbar.as_deref()).unwrap_or((0, 0, 0));
                let mut moved = false;
                moved |= ui
                    .add(egui::Slider::new(&mut r, 0..=255).text("Red"))
                    .changed();
                moved |= ui
                    .add(egui::Slider::new(&mut g, 0..=255).text("Green"))
                    .changed();
                moved |= ui
                    .add(egui::Slider::new(&mut b, 0..=255).text("Blue"))
                    .changed();
                if moved {
                    let hex = format!("#{r:02X}{g:02X}{b:02X}");
                    self.profile.lightbar = Some(hex.clone());
                    self.hex_text = hex;
                    changed = true;
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let valid = self.hex_text.trim().is_empty()
                        || parse_colour(Some(self.hex_text.trim())).is_some();
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut self.hex_text)
                                .hint_text("#RRGGBB")
                                .desired_width(110.0),
                        )
                        .changed()
                    {
                        let hex = self.hex_text.trim().to_string();
                        if hex.is_empty() {
                            self.profile.lightbar = None;
                            changed = true;
                        } else if parse_colour(Some(&hex)).is_some() {
                            self.profile.lightbar = Some(hex);
                            changed = true;
                        }
                    }
                    ui.label(
                        RichText::new(if valid { "Valid hex" } else { "Invalid hex" })
                            .size(11.5)
                            .color(if valid { pal.dim } else { pal.red }),
                    );
                    if ui.button("Use pad's own colour").clicked() {
                        self.profile.lightbar = None;
                        self.hex_text.clear();
                        changed = true;
                    }
                });
            }

            ui.add_space(14.0);
            ui.label(
                RichText::new("Player LEDs")
                    .font(semibold(14.5))
                    .color(pal.text),
            );
            ui.add_space(6.0);
            let before = self.profile.player_mode;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                for (mode, label) in [
                    (PlayerLedMode::Leave, "Leave as is"),
                    (PlayerLedMode::Player, "Player number"),
                    (PlayerLedMode::Battery, "Battery (1-5 LEDs)"),
                    (PlayerLedMode::Charging, "Charging (all lit)"),
                ] {
                    if pill_chip(ui, label, self.profile.player_mode == mode, pal.green, pal) {
                        self.profile.player_mode = mode;
                        changed = true;
                    }
                }
            });
            if self.profile.player_mode != before && self.profile.player_number == 0 {
                self.profile.player_number = 1;
            }
            if self.profile.player_mode == PlayerLedMode::Player {
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                    for n in 1..=4u8 {
                        if pill_chip(
                            ui,
                            &format!("Player {n}"),
                            self.profile.player_number == n,
                            pal.accent,
                            pal,
                        ) {
                            self.profile.player_number = n;
                            changed = true;
                        }
                    }
                });
            }
            if changed {
                self.apply();
            }
        });
    }
}

fn pill_chip(
    ui: &mut egui::Ui,
    label: &str,
    selected: bool,
    accent: Color32,
    pal: Palette,
) -> bool {
    let text_g = ui.painter().layout_no_wrap(
        label.to_string(),
        if selected {
            semibold(12.5)
        } else {
            FontId::proportional(12.5)
        },
        pal.text,
    );
    let size = Vec2::new(text_g.size().x + 22.0, 30.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let bg = if selected {
        tint_on(pal.card, accent, if pal.light { 0.14 } else { 0.22 })
    } else if resp.hovered() {
        pal.hover
    } else {
        pal.raised
    };
    let stroke = if selected {
        accent
    } else if resp.hovered() {
        pal.outline
    } else {
        pal.border
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(8),
        bg,
        Stroke::new(if selected { 1.4 } else { 1.0 }, stroke),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        if selected {
            semibold(12.5)
        } else {
            FontId::proportional(12.5)
        },
        if selected {
            if pal.light {
                accent
            } else {
                pal.text
            }
        } else {
            pal.soft
        },
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

fn stick_radar(
    ui: &mut egui::Ui,
    label: &str,
    deadzone: f64,
    raw: (u8, u8),
    mapped: (i16, i16),
    pal: Palette,
) {
    ui.label(RichText::new(label).size(12.5).color(pal.soft));
    ui.add_space(4.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(112.0), Sense::hover());
    let p = ui.painter();
    let c = rect.center();
    let rad = 48.0_f32;
    p.circle(c, rad, pal.well, Stroke::new(1.0, pal.outline));
    p.line_segment(
        [c - Vec2::new(rad, 0.0), c + Vec2::new(rad, 0.0)],
        Stroke::new(0.8, pal.border),
    );
    p.line_segment(
        [c - Vec2::new(0.0, rad), c + Vec2::new(0.0, rad)],
        Stroke::new(0.8, pal.border),
    );
    if deadzone > 0.0 {
        let dz_r = (deadzone as f32).clamp(0.0, 0.9) * rad;
        p.circle(
            c,
            dz_r,
            Color32::from_rgba_unmultiplied(pal.red.r(), pal.red.g(), pal.red.b(), 26),
            Stroke::new(1.0, pal.red.gamma_multiply(0.65)),
        );
    }
    let rx = (f32::from(raw.0) - 128.0) / 128.0;
    let ry = (f32::from(raw.1) - 128.0) / 128.0;
    let raw_pt = c + Vec2::new(rx * rad, ry * rad);
    p.line_segment([c, raw_pt], Stroke::new(1.0, pal.dim));
    p.circle_filled(raw_pt, 3.5, pal.soft);

    let mx = f32::from(mapped.0) / 32768.0;
    let my = -f32::from(mapped.1) / 32768.0;
    let map_pt = c + Vec2::new(mx * rad, my * rad);
    p.circle_filled(
        map_pt,
        5.5,
        Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), 70),
    );
    p.circle_filled(map_pt, 3.5, pal.accent);
}

fn curve_graph(ui: &mut egui::Ui, deadzone: f64, curve: f64, live_x: f32, pal: Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 108.0), Sense::hover());
    let p = ui.painter();
    p.rect(
        rect,
        CornerRadius::same(8),
        pal.well,
        Stroke::new(1.0, pal.border),
        StrokeKind::Inside,
    );
    let inner = rect.shrink(10.0);
    let dz = deadzone.clamp(0.0, 0.9) as f32;
    if dz > 0.0 {
        p.rect_filled(
            Rect::from_min_max(
                inner.min,
                egui::pos2(inner.min.x + inner.width() * dz, inner.max.y),
            ),
            0,
            Color32::from_rgba_unmultiplied(pal.red.r(), pal.red.g(), pal.red.b(), 24),
        );
    }
    p.line_segment(
        [inner.left_bottom(), inner.right_top()],
        Stroke::new(1.0, pal.outline),
    );
    let pts: Vec<Pos2> = (0..=40)
        .map(|i| {
            let x = i as f64 / 40.0;
            let y = eval_stick_curve(x, deadzone, curve);
            egui::pos2(
                inner.min.x + inner.width() * x as f32,
                inner.max.y - inner.height() * y as f32,
            )
        })
        .collect();
    p.add(Shape::line(pts, Stroke::new(2.0, pal.accent)));
    let lx = live_x.clamp(0.0, 1.0);
    let ly = eval_stick_curve(f64::from(lx), deadzone, curve) as f32;
    let dot = egui::pos2(
        inner.min.x + inner.width() * lx,
        inner.max.y - inner.height() * ly,
    );
    p.circle_filled(dot, 4.0, pal.green);
}

fn trigger_threshold_bar(
    ui: &mut egui::Ui,
    label: &str,
    raw: u8,
    mapped: u8,
    threshold: u8,
    pal: Palette,
) {
    ui.horizontal(|ui| {
        ui.allocate_ui(Vec2::new(62.0, 16.0), |ui| {
            ui.label(RichText::new(label).size(12.0).color(pal.soft));
        });
        let (rect, _) = ui.allocate_exact_size(
            Vec2::new((ui.available_width() - 42.0).max(80.0), 12.0),
            Sense::hover(),
        );
        let p = ui.painter();
        p.rect(
            rect,
            CornerRadius::same(4),
            pal.well,
            Stroke::new(1.0, pal.border),
            StrokeKind::Inside,
        );
        let raw_r = f32::from(raw) / 255.0;
        if raw_r > 0.0 {
            p.rect_filled(
                Rect::from_min_size(rect.min, Vec2::new(rect.width() * raw_r, rect.height())),
                4,
                pal.dim.gamma_multiply(0.45),
            );
        }
        let map_r = f32::from(mapped) / 255.0;
        if map_r > 0.0 {
            p.rect_filled(
                Rect::from_min_size(
                    rect.min + Vec2::new(0.0, 3.0),
                    Vec2::new(rect.width() * map_r, rect.height() - 6.0),
                ),
                2,
                pal.accent,
            );
        }
        let tx = rect.min.x + rect.width() * (f32::from(threshold) / 255.0);
        p.line_segment(
            [egui::pos2(tx, rect.min.y), egui::pos2(tx, rect.max.y)],
            Stroke::new(1.5, pal.amber),
        );
        ui.label(
            RichText::new(format!("{:.0}%", map_r * 100.0))
                .size(11.5)
                .color(pal.soft),
        );
    });
}

// ---------- helpers ----------

fn semibold(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("semibold".into()))
}

pub fn format_uptime(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}h {m:02}m")
    } else if m > 0 {
        format!("{m}m {s:02}s")
    } else {
        format!("{s}s")
    }
}

pub fn eval_stick_curve(mag: f64, deadzone: f64, curve: f64) -> f64 {
    let dz = deadzone.clamp(0.0, 0.9);
    if mag <= dz || dz >= 1.0 {
        return 0.0;
    }
    ((mag.clamp(0.0, 1.0) - dz) / (1.0 - dz)).powf(curve.max(0.1))
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts
            .font_data
            .insert("segoe".into(), Arc::new(egui::FontData::from_owned(bytes)));
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "segoe".into());
    }
    let semibold_bytes = std::fs::read(r"C:\Windows\Fonts\seguisb.ttf")
        .or_else(|_| std::fs::read(r"C:\Windows\Fonts\segoeuib.ttf"));
    if let Ok(bytes) = semibold_bytes {
        fonts.font_data.insert(
            "segoe-sb".into(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        fonts.families.insert(
            egui::FontFamily::Name("semibold".into()),
            vec!["segoe-sb".into()],
        );
    } else {
        let fallback = fonts
            .families
            .get(&egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        fonts
            .families
            .insert(egui::FontFamily::Name("semibold".into()), fallback);
    }
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\seguisym.ttf") {
        fonts.font_data.insert(
            "symbols".into(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .push("symbols".into());
        fonts
            .families
            .entry(egui::FontFamily::Name("semibold".into()))
            .or_default()
            .push("symbols".into());
    }
    ctx.set_fonts(fonts);
}

fn apply_visuals(ctx: &egui::Context, pal: Palette) {
    let mut v = if pal.light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    v.panel_fill = pal.bg;
    v.window_fill = pal.card;
    v.extreme_bg_color = pal.well;
    v.faint_bg_color = pal.raised;
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.fg_stroke.color = pal.text;
        w.corner_radius = CornerRadius::same(8);
        w.expansion = 0.0;
    }
    v.widgets.noninteractive.fg_stroke.color = pal.soft;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, pal.border);
    v.widgets.inactive.bg_fill = pal.raised;
    v.widgets.inactive.weak_bg_fill = pal.raised;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, pal.border);
    v.widgets.hovered.bg_fill = pal.hover;
    v.widgets.hovered.weak_bg_fill = pal.hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, pal.outline);
    let active_fill = tint_on(pal.raised, pal.accent, if pal.light { 0.18 } else { 0.28 });
    v.widgets.active.bg_fill = active_fill;
    v.widgets.active.weak_bg_fill = active_fill;
    v.widgets.active.bg_stroke = Stroke::new(1.0, pal.accent);
    v.selection.bg_fill = tint_on(pal.card, pal.accent, if pal.light { 0.22 } else { 0.32 });
    v.slider_trailing_fill = true;
    v.selection.stroke = Stroke::new(1.0, pal.accent);
    let theme = if pal.light {
        egui::Theme::Light
    } else {
        egui::Theme::Dark
    };
    ctx.style_mut_of(theme, |s| {
        s.spacing.button_padding = Vec2::new(14.0, 7.0);
        s.spacing.interact_size.y = 30.0;
    });
    ctx.set_theme(if pal.light {
        egui::ThemePreference::Light
    } else {
        egui::ThemePreference::Dark
    });
    ctx.set_visuals_of(theme, v);
}

fn spawn_hide_state(
    tx: &Sender<Msg>,
    ctx: &egui::Context,
    hh_installed: &Arc<AtomicBool>,
    hh_on: &Arc<AtomicBool>,
) {
    let (tx, ctx) = (tx.clone(), ctx.clone());
    let (hh_installed, hh_on) = (hh_installed.clone(), hh_on.clone());
    std::thread::spawn(move || {
        let installed = hidhide::is_installed();
        let on = installed && hidhide::is_cloak_on();
        hh_installed.store(installed, Relaxed);
        hh_on.store(on, Relaxed);
        let _ = tx.send(Msg::HideState { installed, on });
        ctx.request_repaint();
    });
}

fn startup_enabled() -> bool {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|k| k.get_value::<String, _>(RUN_VALUE))
        .is_ok()
}

// shortcut: registers the exe where it runs now. Fine for the installed app (stable current\ folder); a standalone
// exe breaks start-at-login if rebuilt or moved.
fn set_startup(on: bool) {
    use winreg::{
        enums::{HKEY_CURRENT_USER, KEY_WRITE},
        RegKey,
    };
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN_KEY, KEY_WRITE)
    else {
        return;
    };
    if on {
        if let Ok(exe) = std::env::current_exe() {
            let _ = key.set_value(RUN_VALUE, &format!("\"{}\" --tray", exe.display()));
        }
    } else {
        let _ = key.delete_value(RUN_VALUE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_uptime_ranges() {
        assert_eq!(format_uptime(9), "9s");
        assert_eq!(format_uptime(65), "1m 05s");
        assert_eq!(format_uptime(3665), "1h 01m");
    }

    #[test]
    fn eval_stick_curve_deadzone_and_endpoints() {
        assert_eq!(eval_stick_curve(0.0, 0.1, 2.0), 0.0);
        assert_eq!(eval_stick_curve(0.1, 0.1, 2.0), 0.0);
        assert!((eval_stick_curve(1.0, 0.1, 2.0) - 1.0).abs() < 1e-6);
        assert!((eval_stick_curve(0.55, 0.1, 2.0) - 0.25).abs() < 1e-6);
    }
}
