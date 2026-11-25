//! Where what a take shows sits: the presets on the Look page, and anywhere
//! you drag it. Points throughout, in the desktop's space: from the top-left
//! of the main display, y down, the space macOS gives display bounds and the
//! pointer in, and the space an overlay's `Rect` placement takes on the
//! primary display.

use rune::{Align, OverlayPlacement, ScreenEdge};
use wrat_core::config::{Desk, Spot};

/// A rectangle: x, y, width, height.
pub type Rect = [f32; 4];

/// The presets, as the Look page offers them: id, name, edge, align.
pub const PRESETS: [(&str, &str, &str, &str); 7] = [
    ("top-left", "Top left", "top", "left"),
    ("top", "Top center", "top", "center"),
    ("top-right", "Top right", "top", "right"),
    ("middle", "Center", "middle", "center"),
    ("bottom-left", "Bottom left", "bottom", "left"),
    ("bottom", "Bottom center", "bottom", "center"),
    ("bottom-right", "Bottom right", "bottom", "right"),
];

/// The preset a desk's edge and align make.
pub fn preset_id(desk: &Desk) -> &'static str {
    PRESETS
        .iter()
        .find(|(_, _, edge, align)| {
            *edge == desk.edge && (*align == desk.align || *edge == "middle")
        })
        .map_or("top", |(id, ..)| id)
}

/// Clear of the Dock at the bottom, of the menu bar and notch on top, off
/// the sides.
const TOP: f32 = 46.0;
const BOTTOM: f32 = 96.0;
const SIDE: f32 = 24.0;

/// Where a preset puts it, on whichever display it shows on (the one under
/// the pointer). The centre needs the display's size, so it is a rect on
/// `display` when that is known, and the top edge when it is not.
pub fn preset(desk: &Desk, size: (f32, f32), display: Option<Rect>) -> OverlayPlacement {
    if let (true, Some(d)) = (desk.edge == "middle", display) {
        return OverlayPlacement::Rect {
            x: ((d[2] - size.0) / 2.0).round(),
            y: ((d[3] - size.1) / 2.0).round(),
            width: size.0,
            height: size.1,
        };
    }
    let (edge, margin) = match desk.edge.as_str() {
        "bottom" => (ScreenEdge::Bottom, BOTTOM),
        _ => (ScreenEdge::Top, TOP),
    };
    let (align, inset) = match desk.align.as_str() {
        "left" => (Align::Start, SIDE),
        "right" => (Align::End, SIDE),
        _ => (Align::Center, 0.0),
    };
    OverlayPlacement::Edge {
        edge,
        margin,
        align,
        inset,
    }
}

/// The arrangement of displays, as a spot remembers it: each display's
/// bounds, in order.
pub fn arrangement(displays: &[Rect]) -> String {
    let mut all: Vec<String> = displays
        .iter()
        .map(|d| {
            format!(
                "{},{},{},{}",
                d[0].round(),
                d[1].round(),
                d[2].round(),
                d[3].round()
            )
        })
        .collect();
    all.sort();
    all.join(";")
}

/// The spot for the displays as they are now, if it was dragged on them.
pub fn spot_now<'a>(desk: &'a Desk, displays: &[Rect]) -> Option<&'a Spot> {
    if !desk.custom || displays.is_empty() {
        return None;
    }
    desk.spot(&arrangement(displays), &desk.mode)
}

/// Points. How small and how large each shape may be dragged: the capsule
/// keeps its graph, clock and tags readable at its smallest and stays a
/// capsule at its largest; the display the same as its presets allow.
pub fn limits(mode: &str) -> ((f32, f32), (f32, f32)) {
    if mode == "stage" {
        ((220.0, 160.0), (640.0, 480.0))
    } else {
        ((196.0, 34.0), (560.0, 64.0))
    }
}

/// What part of it a press is on: the middle moves it, an edge or corner
/// resizes it. -1, 0 or 1 on each axis: which side moves.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Grip {
    pub x: i8,
    pub y: i8,
}

impl Grip {
    pub fn moves(self) -> bool {
        self.x == 0 && self.y == 0
    }
}

/// Points. How close to an edge a press resizes rather than moves.
const EDGE: f32 = 8.0;

/// The grip at (x, y) in a `w`×`h` shape. The capsule is short: its top and
/// bottom grips are thinner than its sides.
pub fn grip_at(x: f32, y: f32, w: f32, h: f32) -> Grip {
    let ey = (h * 0.18).clamp(4.0, EDGE);
    Grip {
        x: if x < EDGE {
            -1
        } else if x > w - EDGE {
            1
        } else {
            0
        },
        y: if y < ey {
            -1
        } else if y > h - ey {
            1
        } else {
            0
        },
    }
}

/// Points. Within this of a line it snaps to it.
pub const SNAP: f32 = 8.0;

/// `start` moved by (`dx`, `dy`) with `grip`: moved whole, or resized from
/// the sides the grip holds, within `limits`. A move snaps gently to the
/// edges and centre lines of the display it is mostly on; a resize does not.
pub fn dragged(
    start: Rect,
    grip: Grip,
    dx: f32,
    dy: f32,
    limits: ((f32, f32), (f32, f32)),
    displays: &[Rect],
) -> Rect {
    let ((min_w, min_h), (max_w, max_h)) = limits;
    if grip.moves() {
        let mut r = [start[0] + dx, start[1] + dy, start[2], start[3]];
        if let Some(d) = display_of(r, displays) {
            r[0] = snap(r[0], r[2], [d[0], d[0] + d[2]], SIDE);
            r[1] = snap(r[1], r[3], [d[1], d[1] + d[3]], 0.0);
        }
        return r.map(f32::round);
    }
    let [mut x, mut y, mut w, mut h] = start;
    match grip.x {
        -1 => {
            w = (start[2] - dx).clamp(min_w, max_w);
            x = start[0] + start[2] - w;
        }
        1 => w = (start[2] + dx).clamp(min_w, max_w),
        _ => {}
    }
    match grip.y {
        -1 => {
            h = (start[3] - dy).clamp(min_h, max_h);
            y = start[1] + start[3] - h;
        }
        1 => h = (start[3] + dy).clamp(min_h, max_h),
        _ => {}
    }
    [x, y, w, h].map(f32::round)
}

/// `at` (the start of something `len` long) snapped to the nearest line of
/// `span` within `SNAP`: an edge `inset` in, either edge flush, the centre.
fn snap(at: f32, len: f32, span: [f32; 2], inset: f32) -> f32 {
    let [lo, hi] = span;
    let lines = [
        lo + inset,
        lo,
        hi - len - inset,
        hi - len,
        (lo + hi - len) / 2.0,
    ];
    lines
        .into_iter()
        .filter(|l| (l - at).abs() <= SNAP)
        .min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs()))
        .unwrap_or(at)
}

/// The display holding most of `r`, else the nearest one.
pub fn display_of(r: Rect, displays: &[Rect]) -> Option<Rect> {
    let overlap = |d: &Rect| {
        let w = (r[0] + r[2]).min(d[0] + d[2]) - r[0].max(d[0]);
        let h = (r[1] + r[3]).min(d[1] + d[3]) - r[1].max(d[1]);
        w.max(0.0) * h.max(0.0)
    };
    let centre = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    let dist = |d: &Rect| {
        let cx = centre.0.clamp(d[0], d[0] + d[2]);
        let cy = centre.1.clamp(d[1], d[1] + d[3]);
        (cx - centre.0).powi(2) + (cy - centre.1).powi(2)
    };
    let best = displays
        .iter()
        .max_by(|a, b| overlap(a).total_cmp(&overlap(b)))?;
    if overlap(best) > 0.0 {
        return Some(*best);
    }
    displays
        .iter()
        .min_by(|a, b| dist(a).total_cmp(&dist(b)))
        .copied()
}

/// A spot that can no longer be seen whole (a display went, the dock
/// moved): pulled back onto the display it is mostly on.
pub fn kept_on_screen(r: Rect, displays: &[Rect]) -> Rect {
    let Some(d) = display_of(r, displays) else {
        return r;
    };
    let w = r[2].min(d[2]);
    let h = r[3].min(d[3]);
    [
        r[0].clamp(d[0], d[0] + d[2] - w),
        r[1].clamp(d[1], d[1] + d[3] - h),
        w,
        h,
    ]
}

/// The displays and the pointer, from the system. Asking needs no
/// permission: bounds and where the pointer is are public.
#[cfg(target_os = "macos")]
mod system {
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGSize {
        w: f64,
        h: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGGetActiveDisplayList(max: u32, displays: *mut u32, count: *mut u32) -> i32;
        fn CGDisplayBounds(display: u32) -> CGRect;
        fn CGEventCreate(source: *const std::ffi::c_void) -> *mut std::ffi::c_void;
        fn CGEventGetLocation(event: *mut std::ffi::c_void) -> CGPoint;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(cf: *const std::ffi::c_void);
    }

    pub fn displays() -> Vec<super::Rect> {
        let mut ids = [0u32; 16];
        let mut count = 0u32;
        if unsafe { CGGetActiveDisplayList(16, ids.as_mut_ptr(), &mut count) } != 0 {
            return Vec::new();
        }
        ids[..count as usize]
            .iter()
            .map(|id| {
                let b = unsafe { CGDisplayBounds(*id) };
                [
                    b.origin.x as f32,
                    b.origin.y as f32,
                    b.size.w as f32,
                    b.size.h as f32,
                ]
            })
            .collect()
    }

    pub fn pointer() -> Option<(f32, f32)> {
        let event = unsafe { CGEventCreate(std::ptr::null()) };
        if event.is_null() {
            return None;
        }
        let p = unsafe { CGEventGetLocation(event) };
        unsafe { CFRelease(event) };
        Some((p.x as f32, p.y as f32))
    }
}

#[cfg(not(target_os = "macos"))]
mod system {
    pub fn displays() -> Vec<super::Rect> {
        Vec::new()
    }
    pub fn pointer() -> Option<(f32, f32)> {
        None
    }
}

pub use system::{displays, pointer};

/// The display the pointer is on, as the overlay picks it.
pub fn display_under_pointer(displays: &[Rect]) -> Option<Rect> {
    let (x, y) = pointer()?;
    displays
        .iter()
        .find(|d| x >= d[0] && y >= d[1] && x < d[0] + d[2] && y < d[1] + d[3])
        .copied()
        .or(displays.first().copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAPTOP: Rect = [0.0, 0.0, 1512.0, 982.0];
    const MONITOR: Rect = [1512.0, -100.0, 1920.0, 1080.0];

    #[test]
    fn a_press_near_an_edge_resizes_and_the_middle_moves() {
        let (w, h) = (256.0, 42.0);
        assert!(grip_at(128.0, 21.0, w, h).moves());
        assert_eq!(grip_at(2.0, 21.0, w, h), Grip { x: -1, y: 0 });
        assert_eq!(grip_at(254.0, 40.0, w, h), Grip { x: 1, y: 1 });
        assert_eq!(grip_at(128.0, 2.0, w, h), Grip { x: 0, y: -1 });
        // A short capsule keeps most of its height for moving.
        assert!(grip_at(128.0, 10.0, w, h).moves());
    }

    #[test]
    fn a_move_snaps_gently_and_a_resize_stays_within_limits() {
        let pill = limits("pill");
        let start = [600.0, 300.0, 256.0, 42.0];
        // Free in the middle of nowhere.
        assert_eq!(
            dragged(start, Grip::default(), 133.0, 41.0, pill, &[LAPTOP]),
            [733.0, 341.0, 256.0, 42.0]
        );
        // Near the centre line: on it.
        let centred = (LAPTOP[2] - 256.0) / 2.0;
        assert_eq!(
            dragged(
                start,
                Grip::default(),
                centred - 600.0 + 5.0,
                0.0,
                pill,
                &[LAPTOP]
            )[0],
            centred.round()
        );
        // Near the left edge: flush with the inset, then flush with the edge.
        assert_eq!(
            dragged(start, Grip::default(), -600.0 + 28.0, 0.0, pill, &[LAPTOP])[0],
            24.0
        );
        assert_eq!(
            dragged(start, Grip::default(), -600.0 + 3.0, 0.0, pill, &[LAPTOP])[0],
            0.0
        );
        // Onto the monitor, which snaps on its own lines.
        let on = dragged(
            start,
            Grip::default(),
            1512.0 - 600.0 + 1920.0 - 256.0 - 5.0,
            -390.0,
            pill,
            &[LAPTOP, MONITOR],
        );
        assert_eq!(on[0], 1512.0 + 1920.0 - 256.0);
        // Wider from the right, narrower from the left, never past the limits.
        assert_eq!(
            dragged(start, Grip { x: 1, y: 0 }, 60.0, 0.0, pill, &[LAPTOP]),
            [600.0, 300.0, 316.0, 42.0]
        );
        assert_eq!(
            dragged(start, Grip { x: -1, y: 0 }, 40.0, 0.0, pill, &[LAPTOP]),
            [640.0, 300.0, 216.0, 42.0]
        );
        assert_eq!(
            dragged(start, Grip { x: -1, y: 0 }, 400.0, 0.0, pill, &[LAPTOP]),
            [660.0, 300.0, 196.0, 42.0]
        );
        assert_eq!(
            dragged(start, Grip { x: 1, y: 1 }, 900.0, 900.0, pill, &[LAPTOP]),
            [600.0, 300.0, 560.0, 64.0]
        );
        let stage = limits("stage");
        assert_eq!(
            dragged(
                [100.0, 100.0, 380.0, 290.0],
                Grip { x: -1, y: -1 },
                300.0,
                300.0,
                stage,
                &[LAPTOP]
            ),
            [260.0, 230.0, 220.0, 160.0]
        );
    }

    #[test]
    fn spots_belong_to_an_arrangement_and_come_back_on_screen() {
        assert_eq!(
            arrangement(&[MONITOR, LAPTOP]),
            arrangement(&[LAPTOP, MONITOR])
        );
        assert_ne!(arrangement(&[LAPTOP]), arrangement(&[LAPTOP, MONITOR]));
        let mut desk = Desk {
            custom: true,
            ..Desk::default()
        };
        desk.set_spot(Spot {
            screens: arrangement(&[LAPTOP, MONITOR]),
            mode: "pill".into(),
            x: 2000.0,
            y: 200.0,
            w: 300.0,
            h: 48.0,
        });
        assert!(spot_now(&desk, &[LAPTOP, MONITOR]).is_some());
        assert!(
            spot_now(&desk, &[LAPTOP]).is_none(),
            "the monitor went: the preset again"
        );
        desk.custom = false;
        assert!(spot_now(&desk, &[LAPTOP, MONITOR]).is_none());
        // Half off the laptop: pulled back on.
        assert_eq!(
            kept_on_screen([1400.0, 960.0, 300.0, 48.0], &[LAPTOP]),
            [1212.0, 934.0, 300.0, 48.0]
        );
    }

    #[test]
    fn presets_put_it_on_an_edge_or_in_the_middle() {
        let mut desk = Desk::default();
        for (id, _, edge, align) in PRESETS {
            desk.edge = edge.into();
            desk.align = align.into();
            assert_eq!(preset_id(&desk), id);
        }
        desk.edge = "middle".into();
        assert_eq!(
            preset(&desk, (256.0, 42.0), Some(LAPTOP)),
            OverlayPlacement::Rect {
                x: 628.0,
                y: 470.0,
                width: 256.0,
                height: 42.0
            }
        );
        assert!(matches!(
            preset(&desk, (256.0, 42.0), None),
            OverlayPlacement::Edge {
                edge: ScreenEdge::Top,
                ..
            }
        ));
        desk.edge = "bottom".into();
        desk.align = "right".into();
        assert_eq!(
            preset(&desk, (256.0, 42.0), None),
            OverlayPlacement::Edge {
                edge: ScreenEdge::Bottom,
                margin: 96.0,
                align: Align::End,
                inset: 24.0
            }
        );
    }
}
