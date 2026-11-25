//! The app icon, drawn from geometry at whatever size is asked for: four bars
//! of a voice, each its own colour, on a near-black rounded square. The
//! bundle's icon comes from `brand/icon.svg`, the same shape; this draws it
//! in any palette's colours, and stands in when that SVG can't be rendered.

/// Bar heights, left to right, as a share of the tallest. The same shape as
/// the mark in the window and the menu bar, and `brand/icon.svg`.
pub const BARS: [f32; 4] = [320.0 / 576.0, 1.0, 448.0 / 576.0, 256.0 / 576.0];

/// The icon's own colours: pink, amber, green, blue (the "spectrum" palette's
/// marks).
pub const COLORS: [[u8; 3]; 4] = [
    [0xff, 0x4f, 0x8b],
    [0xff, 0xb0, 0x2e],
    [0x3d, 0xdc, 0x84],
    [0x4d, 0x9d, 0xff],
];

/// The tile behind the bars.
const FIELD: [f32; 3] = [
    0x14 as f32 / 255.0,
    0x12 as f32 / 255.0,
    0x1a as f32 / 255.0,
];

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// Distance to a superellipse (the "squircle" every Mac icon sits on),
/// negative inside. Not exact, close enough to antialias with.
fn squircle(x: f32, y: f32, half: f32) -> f32 {
    let n = 5.0;
    (x.abs().powf(n) + y.abs().powf(n)).powf(1.0 / n) - half
}

/// Distance to a bar with fully rounded ends.
fn pill(x: f32, y: f32, half_w: f32, half_h: f32) -> f32 {
    let dy = (y.abs() - (half_h - half_w)).max(0.0);
    (x * x + dy * dy).sqrt() - half_w
}

/// `size` x `size` straight-alpha RGBA, in the icon's own colours.
pub fn render(size: usize) -> Vec<[u8; 4]> {
    render_with(size, COLORS)
}

/// The icon with its bars in `colors`, left to right. On Apple's 1024 grid:
/// an 824 tile, bars 128 wide and 64 apart, the tallest 576.
pub fn render_with(size: usize, colors: [[u8; 3]; 4]) -> Vec<[u8; 4]> {
    let n = size as f32;
    let u = n / 1024.0;
    let c = n / 2.0;
    let half = 412.0 * u;
    let (bar_w, pitch, tallest) = (128.0 * u, 192.0 * u, 576.0 * u);
    let left = 160.0 * u + bar_w / 2.0;
    let tones = colors.map(|c| c.map(|v| v as f32 / 255.0));
    let mut out = Vec::with_capacity(size * size);
    for py in 0..size {
        for px in 0..size {
            let (x, y) = (px as f32 + 0.5 - c, py as f32 + 0.5 - c);
            // A soft shadow under the tile, then the tile.
            let shade = squircle(x, y - n * 0.012, half);
            let mut rgb = [0.0f32; 3];
            let mut a = 0.28 * (1.0 - (shade / (n * 0.03)).clamp(0.0, 1.0)).powi(2);
            let d = squircle(x, y, half);
            let inside = (0.5 - d).clamp(0.0, 1.0);
            if inside > 0.0 {
                let mut tile = FIELD;
                for (i, share) in BARS.iter().enumerate() {
                    let bx = left + i as f32 * pitch;
                    let cover = (0.5 - pill(x + c - bx, y, bar_w / 2.0, tallest * share / 2.0))
                        .clamp(0.0, 1.0);
                    tile = mix(tile, tones[i], cover);
                }
                rgb = tile;
                a = inside + a * (1.0 - inside);
            }
            out.push([
                (rgb[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                (rgb[1].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                (rgb[2].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                (a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
            ]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{COLORS, render, render_with};

    #[test]
    fn the_icon_is_a_tile_with_bars_at_every_size() {
        for size in [16usize, 32, 128, 512] {
            let px = render(size);
            assert_eq!(px.len(), size * size);
            // Corners are clear; the tall second bar is amber, the gap
            // beside it is the dark tile.
            assert_eq!(px[0][3], 0, "{size}: the corner should be transparent");
            let at =
                |x: f32, y: f32| px[(y * size as f32) as usize * size + (x * size as f32) as usize];
            let amber = at(416.0 / 1024.0, 0.5);
            assert_eq!(amber[3], 255);
            assert!(
                amber[0] > 230 && amber[1] > 140 && amber[2] < 90,
                "{size}: the tall bar should be amber, got {amber:?}"
            );
            if size >= 128 {
                let gap = at(512.0 / 1024.0, 0.5);
                assert!(
                    gap[0] < 40 && gap[1] < 40,
                    "{size}: the gap should be the tile, got {gap:?}"
                );
            }
        }
    }

    #[test]
    fn the_icon_takes_a_palettes_colours() {
        let blue = render_with(64, [[0, 0, 255]; 4]);
        let mid = blue[32 * 64 + (416 * 64 / 1024)];
        assert!(mid[2] > 200 && mid[0] < 40, "got {mid:?}");
        assert_ne!(render_with(64, COLORS), blue);
    }
}
