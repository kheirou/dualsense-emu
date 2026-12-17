//! Photorealistic PS5 DualSense & Xbox Series X|S controller renderer (3:2 canvas) with
//! pixel-aligned live overlays: glowing lightbar, 5 player LEDs, pressed button blooms,
//! analog trigger glows, moving thumbstick displacement caps, and rumble aura.

use eframe::egui::{
    self, Color32, CornerRadius, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2,
};

pub const CANVAS: Vec2 = Vec2::new(282.0, 188.0);

const DS_PNG: &[u8] = include_bytes!("../assets/pad_dualsense.png");
const XBOX_PNG: &[u8] = include_bytes!("../assets/pad_xbox.png");

const PS_BLUE: Color32 = Color32::from_rgb(0x4F, 0x9D, 0xFF);
const XBOX_GREEN: Color32 = Color32::from_rgb(0x3D, 0xDC, 0x84);
const GREEN: Color32 = Color32::from_rgb(0x3D, 0xDC, 0x84);
const RED: Color32 = Color32::from_rgb(0xF0, 0x56, 0x5B);
const AMBER: Color32 = Color32::from_rgb(0xF5, 0xC5, 0x31);
const BLUE: Color32 = Color32::from_rgb(0x52, 0x9C, 0xFF);
const VIOLET: Color32 = Color32::from_rgb(0xD2, 0x7E, 0xE6);

pub struct PadTextures {
    dualsense: egui::TextureHandle,
    xbox: egui::TextureHandle,
}

impl PadTextures {
    pub fn load(ctx: &egui::Context) -> Self {
        Self {
            dualsense: load_png(ctx, "pad_dualsense", DS_PNG),
            xbox: load_png(ctx, "pad_xbox", XBOX_PNG),
        }
    }
}

fn load_png(ctx: &egui::Context, name: &str, bytes: &[u8]) -> egui::TextureHandle {
    let img = image::load_from_memory(bytes)
        .expect("embedded controller PNG is valid")
        .into_rgba8();
    let (w, h) = img.dimensions();
    ctx.load_texture(
        name,
        egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &img.into_raw()),
        egui::TextureOptions::LINEAR,
    )
}

/// Blends towards white (`t` 0..1).
fn lit(c: Color32, t: f32) -> Color32 {
    let m = |v: u8| (f32::from(v) + (255.0 - f32::from(v)) * t) as u8;
    Color32::from_rgb(m(c.r()), m(c.g()), m(c.b()))
}

/// Converts an Xbox 360 signed axis (`-32768..=32767`, Y+ = up) into `0..=255` canvas space (128 = centre).
pub fn x360_axis_to_u8(v: i16, invert_y: bool) -> u8 {
    let signed = if invert_y {
        -i32::from(v)
    } else {
        i32::from(v)
    };
    (f64::from(signed) / 32768.0 * 128.0 + 128.0)
        .round()
        .clamp(0.0, 255.0) as u8
}

/// What to draw: the pad kind and the live input. Sticks are raw 0-255 (centre 128); triggers 0-255.
pub struct PadInput<'a> {
    pub xbox: bool,
    pub pressed: &'a dyn Fn(&str) -> bool,
    pub l2: u8,
    pub r2: u8,
    pub left: (u8, u8),
    pub right: (u8, u8),
    pub lightbar: Option<Color32>,
    pub player_leds: Option<u8>,
    pub rumbling: bool,
}

pub fn show(ui: &mut egui::Ui, textures: &PadTextures, scale: f32, input: &PadInput) {
    let size = CANVAS * scale;
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    let pt = |nx: f32, ny: f32| egui::pos2(rect.min.x + nx * size.x, rect.min.y + ny * size.y);
    let xbox = input.xbox;
    let accent = if xbox { XBOX_GREEN } else { PS_BLUE };
    let bar_col = input.lightbar.unwrap_or(PS_BLUE);

    // 1. Subtle rumble aura behind the controller silhouette
    if input.rumbling {
        let t = ui.input(|i| i.time) as f32;
        let pulse = 0.65 + 0.35 * (t * 18.0).sin();
        let aura_col = if xbox { XBOX_GREEN } else { bar_col };
        let alpha = (34.0 * pulse) as u8;
        for (cx, cy, r) in [(0.26, 0.62, 0.25), (0.74, 0.62, 0.25), (0.50, 0.38, 0.30)] {
            painter.circle_filled(
                pt(cx, cy),
                r * size.x,
                Color32::from_rgba_unmultiplied(aura_col.r(), aura_col.g(), aura_col.b(), alpha),
            );
        }
    }

    // 2. Render photorealistic studio controller PNG
    let tex = if xbox {
        &textures.xbox
    } else {
        &textures.dualsense
    };
    painter.image(
        tex.id(),
        rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );

    // 3. Analog trigger glow bars along top shoulder edges
    let trigger_overlay = |nx: f32, ny: f32, nw: f32, pull: u8, label: &str| {
        let ratio = f32::from(pull) / 255.0;
        let bar = Rect::from_center_size(pt(nx, ny), Vec2::new(nw * size.x, 4.5 * scale));
        if ratio > 0.01 {
            painter.rect_filled(
                bar.expand(2.5 * scale),
                CornerRadius::same(4),
                Color32::from_rgba_unmultiplied(
                    accent.r(),
                    accent.g(),
                    accent.b(),
                    (90.0 * ratio) as u8,
                ),
            );
            let fill_w = bar.width() * ratio;
            let fill_r = Rect::from_center_size(bar.center(), Vec2::new(fill_w, bar.height()));
            painter.rect_filled(fill_r, CornerRadius::same(3), lit(accent, 0.2));
        }
        ui.interact(
            bar.expand(6.0),
            ui.scope_id().with((xbox, label)),
            Sense::hover(),
        )
        .on_hover_text(label);
    };

    // 4. Button press highlight helpers
    let circle_hot = |key: &str, nx: f32, ny: f32, nr: f32, col: Color32| {
        let c = pt(nx, ny);
        let r = nr * size.x;
        if (input.pressed)(key) {
            painter.circle_filled(
                c,
                r * 1.45,
                Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 85),
            );
            painter.circle_filled(
                c,
                r * 0.92,
                Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 145),
            );
            painter.circle_stroke(c, r * 1.02, Stroke::new(1.8 * scale, lit(col, 0.45)));
        }
        ui.interact(
            Rect::from_center_size(c, Vec2::splat(r * 2.2)),
            ui.scope_id().with((xbox, key)),
            Sense::hover(),
        )
        .on_hover_text(spaced(key));
    };

    let pill_hot = |key: &str, nx: f32, ny: f32, nw: f32, nh: f32, col: Color32| {
        let r = Rect::from_center_size(pt(nx, ny), Vec2::new(nw * size.x, nh * size.y));
        let rr = CornerRadius::same((r.width().min(r.height()) * 0.45) as u8);
        if (input.pressed)(key) {
            painter.rect_filled(
                r.expand(2.5 * scale),
                rr,
                Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 90),
            );
            painter.rect(
                r,
                rr,
                Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 155),
                Stroke::new(1.5 * scale, lit(col, 0.45)),
                StrokeKind::Inside,
            );
        }
        ui.interact(
            r.expand(3.0),
            ui.scope_id().with((xbox, key)),
            Sense::hover(),
        )
        .on_hover_text(spaced(key));
    };

    // 5. Controller-specific overlays
    let (left_stick, right_stick) = if xbox {
        trigger_overlay(0.285, 0.048, 0.135, input.l2, "LT");
        trigger_overlay(0.715, 0.048, 0.135, input.r2, "RT");
        pill_hot("LeftShoulder", 0.288, 0.098, 0.145, 0.045, accent);
        pill_hot("RightShoulder", 0.712, 0.098, 0.145, 0.045, accent);

        circle_hot("Guide", 0.498, 0.190, 0.036, XBOX_GREEN);
        circle_hot("Back", 0.438, 0.312, 0.024, accent);
        circle_hot("Start", 0.562, 0.312, 0.024, accent);
        pill_hot("Share", 0.499, 0.382, 0.052, 0.036, accent);

        circle_hot("DpadUp", 0.391, 0.468, 0.026, accent);
        circle_hot("DpadDown", 0.391, 0.598, 0.026, accent);
        circle_hot("DpadLeft", 0.347, 0.533, 0.026, accent);
        circle_hot("DpadRight", 0.435, 0.533, 0.026, accent);

        circle_hot("Y", 0.716, 0.232, 0.034, AMBER);
        circle_hot("B", 0.775, 0.316, 0.034, RED);
        circle_hot("A", 0.716, 0.402, 0.034, GREEN);
        circle_hot("X", 0.656, 0.316, 0.034, BLUE);

        ((0.282, 0.312, 0.047), (0.605, 0.515, 0.047))
    } else {
        // Live DualSense lightbar tracing the exact touchpad groove
        let bar_u = vec![
            pt(0.326, 0.118),
            pt(0.351, 0.326),
            pt(0.376, 0.358),
            pt(0.624, 0.358),
            pt(0.649, 0.326),
            pt(0.674, 0.118),
        ];
        painter.add(Shape::line(
            bar_u.clone(),
            Stroke::new(5.2 * scale, bar_col.gamma_multiply(0.22)),
        ));
        painter.add(Shape::line(
            bar_u.clone(),
            Stroke::new(2.6 * scale, bar_col.gamma_multiply(0.55)),
        ));
        painter.add(Shape::line(
            bar_u,
            Stroke::new(1.25 * scale, lit(bar_col, 0.35)),
        ));

        // Touchpad press glow
        pill_hot("Touchpad", 0.500, 0.226, 0.300, 0.225, bar_col);

        // 5 Player LED micro-dots just beneath the touchpad groove
        if let Some(mask) = input.player_leds {
            for i in 0..5u8 {
                let nx = 0.452 + f32::from(i) * 0.024;
                let pos = pt(nx, 0.369);
                if (mask & (1 << i)) != 0 {
                    painter.circle_filled(pos, 2.6 * scale, PS_BLUE.gamma_multiply(0.45));
                    painter.circle_filled(pos, 1.2 * scale, Color32::from_rgb(0xF0, 0xF7, 0xFF));
                } else {
                    painter.circle_filled(pos, 0.9 * scale, Color32::from_white_alpha(26));
                }
            }
        }

        trigger_overlay(0.242, 0.044, 0.105, input.l2, "L2");
        trigger_overlay(0.758, 0.044, 0.105, input.r2, "R2");
        pill_hot("L1", 0.242, 0.088, 0.115, 0.042, accent);
        pill_hot("R1", 0.758, 0.088, 0.115, 0.042, accent);

        pill_hot("Create", 0.300, 0.172, 0.028, 0.068, accent);
        pill_hot("Options", 0.699, 0.172, 0.028, 0.068, accent);
        circle_hot("Ps", 0.500, 0.480, 0.030, accent);
        pill_hot("Mute", 0.500, 0.553, 0.044, 0.020, AMBER);

        circle_hot("DpadUp", 0.234, 0.242, 0.028, accent);
        circle_hot("DpadDown", 0.234, 0.372, 0.028, accent);
        circle_hot("DpadLeft", 0.186, 0.307, 0.028, accent);
        circle_hot("DpadRight", 0.281, 0.307, 0.028, accent);

        circle_hot("Triangle", 0.766, 0.215, 0.033, GREEN);
        circle_hot("Circle", 0.826, 0.308, 0.033, RED);
        circle_hot("Cross", 0.766, 0.402, 0.033, BLUE);
        circle_hot("Square", 0.705, 0.308, 0.033, VIOLET);

        ((0.362, 0.483, 0.046), (0.635, 0.483, 0.046))
    };

    // 6. Live analog thumbstick overlays (idle preserves crisp studio render; movement slides sculpted cap + glow)
    for (key, (nx, ny, cap_nr), (sx, sy)) in [
        (
            if xbox { "LeftThumb" } else { "L3" },
            left_stick,
            input.left,
        ),
        (
            if xbox { "RightThumb" } else { "R3" },
            right_stick,
            input.right,
        ),
    ] {
        let well = pt(nx, ny);
        let cap_r = cap_nr * size.x;
        let pressed = (input.pressed)(key);
        let dx_n = (f32::from(sx) - 128.0) / 128.0;
        let dy_n = (f32::from(sy) - 128.0) / 128.0;
        let mag = dx_n.hypot(dy_n);

        if pressed {
            painter.circle_filled(
                well,
                cap_r * 1.45,
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 65),
            );
            painter.circle_stroke(
                well,
                cap_r * 1.32,
                Stroke::new(1.8 * scale, lit(accent, 0.35)),
            );
        }

        if mag > 0.04 {
            // Mask static centered thumbstick with dark recessed socket and draw sliding sculpted cap
            painter.circle_filled(well, cap_r * 1.18, Color32::from_rgb(0x13, 0x16, 0x1E));
            painter.circle_stroke(
                well,
                cap_r * 1.18,
                Stroke::new(
                    1.0 * scale,
                    Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 110),
                ),
            );
            let travel = cap_r * 0.78;
            let cap = well + Vec2::new(dx_n * travel, dy_n * travel);
            painter.circle_filled(
                cap + Vec2::new(0.0, 1.5 * scale),
                cap_r * 1.04,
                Color32::from_black_alpha(120),
            );
            painter.circle(
                cap,
                cap_r,
                Color32::from_rgb(0x28, 0x2D, 0x3A),
                Stroke::new(
                    1.2 * scale,
                    if pressed { lit(accent, 0.35) } else { accent },
                ),
            );
            painter.circle(
                cap,
                cap_r * 0.72,
                Color32::from_rgb(0x18, 0x1B, 0x24),
                Stroke::new(0.8 * scale, Color32::from_white_alpha(32)),
            );
            // Tiny crisp direction indicator dot on rim
            painter.circle_filled(
                cap + Vec2::new(dx_n, dy_n) * (cap_r * 0.55),
                1.6 * scale,
                lit(accent, 0.4),
            );
        }

        ui.interact(
            Rect::from_center_size(well, Vec2::splat(cap_r * 2.6)),
            ui.scope_id().with((xbox, key)),
            Sense::hover(),
        )
        .on_hover_text(spaced(key));
    }
}

/// "LeftThumb" -> "Left Thumb"
pub fn spaced(key: &str) -> String {
    let mut out = String::new();
    for (i, c) in key.chars().enumerate() {
        if i > 0 && c.is_uppercase() && key.chars().nth(i - 1).is_some_and(char::is_lowercase) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaced_splits_camel_case() {
        assert_eq!(spaced("LeftThumb"), "Left Thumb");
        assert_eq!(spaced("L1"), "L1");
    }

    #[test]
    fn x360_axis_converts_extremes_and_center() {
        assert_eq!(x360_axis_to_u8(-32768, false), 0);
        assert_eq!(x360_axis_to_u8(0, false), 128);
        assert_eq!(x360_axis_to_u8(32767, false), 255);

        assert_eq!(x360_axis_to_u8(-32768, true), 255);
        assert_eq!(x360_axis_to_u8(0, true), 128);
        assert_eq!(x360_axis_to_u8(32767, true), 0);
    }

    #[test]
    fn embedded_controller_pngs_decode() {
        for bytes in [DS_PNG, XBOX_PNG] {
            let img = image::load_from_memory(bytes).expect("valid embedded controller PNG");
            assert_eq!(img.width(), 600);
            assert_eq!(img.height(), 400);
        }
    }
}
