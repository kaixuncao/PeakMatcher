#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(feature = "gui")]
mod app;
#[cfg(feature = "gui")]
mod charts;
#[cfg(feature = "gui")]
mod theme;

#[cfg(feature = "gui")]
fn main() -> eframe::Result<()> {
    use std::sync::Arc;

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("质谱峰匹配工作台")
            .with_inner_size([1240.0, 900.0])
            .with_min_inner_size([1080.0, 720.0])
            .with_icon(Arc::new(app_icon())),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "质谱峰匹配工作台",
        options,
        Box::new(|cc| Ok(Box::new(app::PeakMatcherApp::new(cc)))),
    )
}

/// Programmatically drawn application icon (teal badge with a white peak trace).
#[cfg(feature = "gui")]
fn app_icon() -> eframe::egui::IconData {
    let size = 64usize;
    let s = size as f32;
    let peaks = [
        (10.0_f32, 44.0_f32),
        (22.0, 44.0),
        (30.0, 20.0),
        (39.0, 46.0),
        (46.0, 34.0),
        (54.0, 44.0),
    ];
    let mut rgba = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let dx = px - s / 2.0;
            let dy = py - s / 2.0;
            let r = (dx * dx + dy * dy).sqrt();
            let alpha = (31.0 - r + 0.5).clamp(0.0, 1.0);
            let t = ((px + py) / (2.0 * s)).clamp(0.0, 1.0);
            let mut cr = 10.0 + (13.0 - 10.0) * t;
            let mut cg = 48.0 + (148.0 - 48.0) * t;
            let mut cb = 70.0 + (136.0 - 70.0) * t;

            for pair in peaks.windows(2) {
                let (ax, ay) = pair[0];
                let (bx, by) = pair[1];
                let vx = bx - ax;
                let vy = by - ay;
                let wx = px - ax;
                let wy = py - ay;
                let len2 = vx * vx + vy * vy;
                let u = ((wx * vx + wy * vy) / len2).clamp(0.0, 1.0);
                let qx = ax + u * vx;
                let qy = ay + u * vy;
                let dist = ((px - qx).powi(2) + (py - qy).powi(2)).sqrt();
                let blend = (2.3 - dist + 0.5).clamp(0.0, 1.0);
                if blend > 0.0 {
                    cr += (255.0 - cr) * blend;
                    cg += (255.0 - cg) * blend;
                    cb += (255.0 - cb) * blend;
                }
            }
            // Warm marker dot on the second peak.
            let dot = ((px - 46.0).powi(2) + (py - 34.0).powi(2)).sqrt();
            let dot_blend = (3.2 - dot + 0.5).clamp(0.0, 1.0);
            if dot_blend > 0.0 {
                cr += (255.0 - cr) * dot_blend;
                cg += (205.0 - cg) * dot_blend;
                cb += (100.0 - cb) * dot_blend;
            }

            let i = (y * size + x) * 4;
            rgba[i] = cr.round() as u8;
            rgba[i + 1] = cg.round() as u8;
            rgba[i + 2] = cb.round() as u8;
            rgba[i + 3] = (alpha * 255.0).round() as u8;
        }
    }
    eframe::egui::IconData {
        rgba,
        width: size as u32,
        height: size as u32,
    }
}

#[cfg(not(feature = "gui"))]
fn main() {
    eprintln!("PeakMatcher 需要启用默认的 gui 特性：cargo run --features gui");
}
