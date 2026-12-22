// SPDX-License-Identifier: GPL-3.0-or-later
//! Draws the SongStreamer app icon (1024×1024 PNG) with signed-distance shapes.
//!
//! cargo run -p songstreamer --example make_icon -- icon.png

use image::{Rgba, RgbaImage};

const SIZE: u32 = 1024;

/// Signed distance to a rounded rectangle centred at (cx, cy).
fn rounded_rect(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let dx = (px - cx).abs() - hw + r;
    let dy = (py - cy).abs() - hh + r;
    let outside = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt();
    outside + dx.max(dy).min(0.0) - r
}

fn coverage(d: f32) -> f32 {
    (0.5 - d).clamp(0.0, 1.0)
}

/// Alpha-blend `src` with opacity `a` over `dst`.
fn blend(dst: [f32; 4], src: [f32; 3], a: f32) -> [f32; 4] {
    let out_a = a + dst[3] * (1.0 - a);
    if out_a <= 0.0 {
        return [0.0; 4];
    }
    let mut out = [0.0; 4];
    for i in 0..3 {
        out[i] = (src[i] * a + dst[i] * dst[3] * (1.0 - a)) / out_a;
    }
    out[3] = out_a;
    out
}

fn main() {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "icon_1024.png".into());
    let mut img = RgbaImage::new(SIZE, SIZE);
    let c = SIZE as f32 / 2.0;
    let white = [1.0, 1.0, 1.0];
    let gold = [1.0, 0.80, 0.30];

    for y in 0..SIZE {
        for x in 0..SIZE {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let mut col = [0.0f32; 4];

            // Soft shadow, then the icon body (macOS grid: 824 px body, centred).
            let body = rounded_rect(px, py, c, c + 6.0, 412.0, 412.0, 185.0);
            let shadow = (1.0 - (body / 24.0).clamp(0.0, 1.0)) * 0.35;
            col = blend(col, [0.0, 0.0, 0.0], shadow);
            let body = rounded_rect(px, py, c, c, 412.0, 412.0, 185.0);
            let t = ((py - 100.0) / 824.0).clamp(0.0, 1.0);
            let top = [0.16, 0.30, 0.72];
            let bottom = [0.04, 0.08, 0.24];
            let grad = [
                top[0] + (bottom[0] - top[0]) * t,
                top[1] + (bottom[1] - top[1]) * t,
                top[2] + (bottom[2] - top[2]) * t,
            ];
            col = blend(col, grad, coverage(body));

            // Projection screen: translucent fill with a white frame.
            let screen = rounded_rect(px, py, c, 450.0, 300.0, 200.0, 36.0);
            col = blend(col, white, coverage(screen) * 0.10);
            let frame = screen.abs() - 9.0;
            col = blend(col, white, coverage(frame));

            // Lyric lines; the live line is gold.
            for (i, (half_len, color)) in [(200.0, gold), (160.0, white), (180.0, white)]
                .iter()
                .enumerate()
            {
                let ly = 365.0 + i as f32 * 85.0;
                let d = rounded_rect(px, py, c, ly, *half_len, 19.0, 19.0);
                col = blend(col, *color, coverage(d) * if i == 0 { 1.0 } else { 0.85 });
            }

            // Stand.
            col = blend(
                col,
                white,
                coverage(rounded_rect(px, py, c, 720.0, 13.0, 70.0, 6.0)),
            );
            col = blend(
                col,
                white,
                coverage(rounded_rect(px, py, c, 790.0, 150.0, 14.0, 14.0)),
            );

            img.put_pixel(
                x,
                y,
                Rgba([
                    (col[0] * 255.0).round() as u8,
                    (col[1] * 255.0).round() as u8,
                    (col[2] * 255.0).round() as u8,
                    (col[3] * 255.0).round() as u8,
                ]),
            );
        }
    }
    img.save(&path)
        .expect("Symbol konnte nicht gespeichert werden");
    println!("{path}");
}
