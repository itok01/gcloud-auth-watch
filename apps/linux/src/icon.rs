use gcloud_auth_watch::probe::HealthState;

/// Renders an anti-aliased 32x32 ARGB32 (network byte order `[A, R, G, B]`) cloud icon
/// with a colored bottom-right status indicator badge for StatusNotifierItem (`ksni::Icon`).
pub fn render_tray_icon(state: Option<HealthState>, is_busy: bool) -> ksni::Icon {
    const W: i32 = 32;
    const H: i32 = 32;

    let badge_rgb: (u8, u8, u8) = if is_busy {
        (59, 130, 246) // Blue (checking / authenticating)
    } else {
        match state {
            Some(HealthState::Valid) => (34, 197, 94),         // Green
            Some(HealthState::ExpiringSoon) => (245, 158, 11), // Amber
            Some(HealthState::Expired) => (239, 68, 68),       // Red
            _ => (156, 163, 175),                              // Gray
        }
    };

    let mut data = Vec::with_capacity((W * H * 4) as usize);

    for y in 0..H {
        for x in 0..W {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;

            // Signed distance to union of cloud circles + flat base box
            let d_left = circle_sdf(px, py, 9.0, 17.5, 5.2);
            let d_top = circle_sdf(px, py, 14.5, 13.0, 6.6);
            let d_right = circle_sdf(px, py, 21.0, 16.5, 5.5);
            let d_base = box_sdf(px, py, 9.0, 14.5, 21.0, 22.7);
            let cloud_sdf = d_left.min(d_top).min(d_right).min(d_base);

            let cloud_alpha = smooth_coverage(cloud_sdf);

            // Badge ring & inner dot at (24.0, 24.0)
            let d_ring = circle_sdf(px, py, 24.0, 24.0, 7.2);
            let d_dot = circle_sdf(px, py, 24.0, 24.0, 5.4);
            let ring_alpha = smooth_coverage(d_ring);
            let dot_alpha = smooth_coverage(d_dot);

            let (mut r, mut g, mut b, mut a) = (0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32);

            if cloud_alpha > 0.0 {
                // Subtle slate outline near cloud edge, bright cloud interior
                let edge_t = smoothstep(-1.4, -0.2, cloud_sdf);
                let cr = lerp(242.0, 110.0, edge_t);
                let cg = lerp(246.0, 124.0, edge_t);
                let cb = lerp(250.0, 142.0, edge_t);
                (r, g, b, a) = blend_over((cr, cg, cb, cloud_alpha), (r, g, b, a));
            }

            if ring_alpha > 0.0 {
                (r, g, b, a) = blend_over((24.0, 24.0, 27.0, ring_alpha), (r, g, b, a));
            }

            if dot_alpha > 0.0 {
                let (br, bg, bb) = (badge_rgb.0 as f32, badge_rgb.1 as f32, badge_rgb.2 as f32);
                (r, g, b, a) = blend_over((br, bg, bb, dot_alpha), (r, g, b, a));
            }

            let out_a = (a * 255.0).round().clamp(0.0, 255.0) as u8;
            let out_r = (r.round().clamp(0.0, 255.0)) as u8;
            let out_g = (g.round().clamp(0.0, 255.0)) as u8;
            let out_b = (b.round().clamp(0.0, 255.0)) as u8;

            // ARGB32 in network byte order (A, R, G, B)
            data.extend_from_slice(&[out_a, out_r, out_g, out_b]);
        }
    }

    ksni::Icon {
        width: W,
        height: H,
        data,
    }
}

fn circle_sdf(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    let dx = px - cx;
    let dy = py - cy;
    (dx * dx + dy * dy).sqrt() - r
}

fn box_sdf(px: f32, py: f32, min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> f32 {
    let cx = (min_x + max_x) * 0.5;
    let cy = (min_y + max_y) * 0.5;
    let hx = (max_x - min_x) * 0.5;
    let hy = (max_y - min_y) * 0.5;
    let dx = (px - cx).abs() - hx;
    let dy = (py - cy).abs() - hy;
    let outside = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt();
    let inside = dx.max(dy).min(0.0);
    outside + inside
}

fn smooth_coverage(sdf: f32) -> f32 {
    1.0 - smoothstep(-0.6, 0.6, sdf)
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn blend_over(src: (f32, f32, f32, f32), dst: (f32, f32, f32, f32)) -> (f32, f32, f32, f32) {
    let (sr, sg, sb, sa) = src;
    let (dr, dg, db, da) = dst;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 1e-5 {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let out_r = (sr * sa + dr * da * (1.0 - sa)) / out_a;
    let out_g = (sg * sa + dg * da * (1.0 - sa)) / out_a;
    let out_b = (sb * sa + db * da * (1.0 - sa)) / out_a;
    (out_r, out_g, out_b, out_a)
}
