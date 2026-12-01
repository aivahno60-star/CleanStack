use std::sync::Arc;

/// Generates a crisp 64x64 RGBA CleanStack icon (rounded dark badge with 3 stacked layers).
pub fn create_app_icon() -> Arc<egui::IconData> {
    const SIZE: usize = 64;
    let mut rgba = vec![0u8; SIZE * SIZE * 4];

    for y in 0..SIZE {
        for x in 0..SIZE {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;

            // Rounded square SDF (radius 14px, inset 2px)
            let half = 30.0_f32;
            let radius = 14.0_f32;
            let dx = (fx - 32.0).abs() - (half - radius);
            let dy = (fy - 32.0).abs() - (half - radius);
            let dist = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;

            if dist > 0.5 {
                continue;
            }
            let bg_alpha = (0.5 - dist).clamp(0.0, 1.0);

            // Subtle dark navy-to-slate vertical gradient
            let t = fy / SIZE as f32;
            let mut r = 24.0 + t * 14.0;
            let mut g = 34.0 + t * 18.0;
            let mut b = 56.0 + t * 24.0;

            // Crisp border highlight
            if dist > -1.5 {
                r += 28.0;
                g += 46.0;
                b += 74.0;
            }

            // Three stacked horizontal rounded bars representing "CleanStack"
            let layers: &[(f32, f32, f32, (f32, f32, f32))] = &[
                // (center_y, half_width, half_height, rgb)
                (19.0, 17.0, 3.6, (82.0, 214.0, 148.0)), // Top emerald (clean)
                (32.0, 17.0, 3.6, (84.0, 176.0, 255.0)), // Middle sky blue
                (45.0, 17.0, 3.6, (142.0, 130.0, 250.0)), // Bottom violet
            ];

            for &(cy, hw, hh, (lr, lg, lb)) in layers {
                let ldx = (fx - 32.0).abs() - (hw - hh);
                let ldy = (fy - cy).abs();
                let ldist = ldx.max(0.0).hypot(ldy) - hh;
                if ldist < 0.8 {
                    let a = (0.8 - ldist).clamp(0.0, 1.0);
                    r = r * (1.0 - a) + lr * a;
                    g = g * (1.0 - a) + lg * a;
                    b = b * (1.0 - a) + lb * a;
                }
            }

            let idx = (y * SIZE + x) * 4;
            rgba[idx] = r.clamp(0.0, 255.0) as u8;
            rgba[idx + 1] = g.clamp(0.0, 255.0) as u8;
            rgba[idx + 2] = b.clamp(0.0, 255.0) as u8;
            rgba[idx + 3] = (bg_alpha * 255.0) as u8;
        }
    }

    Arc::new(egui::IconData {
        rgba,
        width: SIZE as u32,
        height: SIZE as u32,
    })
}
