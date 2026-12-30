//! Pure-Rust measurement geometry for the DPI-aware screen ruler: snapping,
//! measurement, unit conversion, and clipboard formatting.
//!
//! Coordinates use a screen-like space: `x` grows right, `y` grows down, and
//! angles are measured clockwise from the positive `x` axis.
//!
//! This module intentionally depends on `std` only.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

/// Display unit for ruler readouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Unit {
    #[default]
    Px,
    Dip,
    Inch,
    Cm,
}

impl Unit {
    pub const ALL: [Unit; 4] = [Self::Px, Self::Dip, Self::Inch, Self::Cm];

    /// Compact human-readable label for unit selectors.
    pub fn label(self) -> &'static str {
        match self {
            Self::Px => "px",
            Self::Dip => "dip",
            Self::Inch => "inch",
            Self::Cm => "cm",
        }
    }

    /// Stable identifier / short suffix used for persistence and readouts.
    pub fn id(self) -> &'static str {
        match self {
            Self::Px => "px",
            Self::Dip => "dip",
            Self::Inch => "in",
            Self::Cm => "cm",
        }
    }

    /// Returns the next unit in [`Unit::ALL`], wrapping around.
    pub fn cycle(self) -> Unit {
        let idx = Self::ALL.iter().position(|&u| u == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    /// Parses a unit id or alias case-insensitively (`"in"`, `"inch"`,
    /// `"pixels"`, `"centimetres"`, etc.).
    pub fn parse(s: &str) -> Option<Unit> {
        match s.trim().to_ascii_lowercase().as_str() {
            "px" | "pixel" | "pixels" => Some(Self::Px),
            "dip" | "dips" | "dp" => Some(Self::Dip),
            "in" | "inch" | "inches" => Some(Self::Inch),
            "cm" | "centimeter" | "centimeters" | "centimetre" | "centimetres" => {
                Some(Self::Cm)
            }
            _ => None,
        }
    }
}

/// Optional snapping modifiers applied during measurement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Snap {
    /// Restrict the result to the dominant axis (ties choose horizontal).
    pub lock_axis: bool,
    /// Snap the direction to the nearest multiple of this many degrees when
    /// in `1..=180`. Length is preserved.
    pub angle_step_deg: Option<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measure {
    pub start: Point,
    pub end: Point,
    pub dx: i64,
    pub dy: i64,
    pub width: i64,
    pub height: i64,
    pub distance_px: f64,
    /// Clockwise angle from the positive x axis in `[0.0, 360.0)`.
    pub angle_deg: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuideOrientation {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Guide {
    pub orientation: GuideOrientation,
    pub pos: i32,
}

fn clamp_i64_to_i32(v: i64) -> i32 {
    v.clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

fn is_horizontal_angle(deg: f64) -> bool {
    let m = deg.rem_euclid(180.0);
    m <= 1e-7 || (180.0 - m) <= 1e-7
}

/// Rotates `(dx, dy)` to the nearest multiple of `step` degrees, preserving
/// its length. Exact half-way ties prefer a horizontal direction when one is
/// available, otherwise the lower angle.
fn snap_angle_vector(dx: f64, dy: f64, step: u16) -> (f64, f64) {
    let len = dx.hypot(dy);
    if len == 0.0 || !(1..=180).contains(&step) || !len.is_finite() {
        return (dx, dy);
    }
    let step_f = step as f64;
    let mut angle = dy.atan2(dx).to_degrees();
    if angle < 0.0 {
        angle += 360.0;
    }
    angle = angle.rem_euclid(360.0);

    let lower = (angle / step_f).floor() * step_f;
    let upper = lower + step_f;
    let d_low = angle - lower;
    let d_up = upper - angle;

    const EPS: f64 = 1e-9;
    let chosen = if d_low + EPS < d_up {
        lower
    } else if d_up + EPS < d_low {
        upper
    } else {
        // Half-way tie: horizontal wins if either candidate is horizontal.
        let low_n = lower.rem_euclid(360.0);
        let up_n = upper.rem_euclid(360.0);
        let low_h = is_horizontal_angle(low_n);
        let up_h = is_horizontal_angle(up_n);
        if up_h && !low_h { up_n } else { low_n }
    };

    let snapped = chosen.rem_euclid(360.0);
    let snapped = if snapped >= 360.0 { 0.0 } else { snapped };

    // Keep cardinal directions exact instead of accumulating sin/cos error.
    let quarter = snapped / 90.0;
    if (quarter - quarter.round()).abs() < 1e-9 {
        match (quarter.round() as i64).rem_euclid(4) {
            0 => (len, 0.0),
            1 => (0.0, len),
            2 => (-len, 0.0),
            _ => (0.0, -len),
        }
    } else {
        let rad = snapped.to_radians();
        (len * rad.cos(), len * rad.sin())
    }
}

/// Snaps `raw_end` relative to `start`.
///
/// Angle snapping is applied first (when `angle_step_deg` is in `1..=180`),
/// preserving the raw distance. Axis locking is applied afterwards; when the
/// absolute horizontal and vertical deltas tie, the result is horizontal.
/// All intermediate math uses `i64`/`f64`, so the full `i32` coordinate range
/// is safe.
pub fn snap(start: Point, raw_end: Point, options: Snap) -> Point {
    let angle_step = options
        .angle_step_deg
        .filter(|&step| (1..=180).contains(&step));

    let mut end = if let Some(step) = angle_step {
        let dx = raw_end.x as i64 - start.x as i64;
        let dy = raw_end.y as i64 - start.y as i64;
        let (sx, sy) = snap_angle_vector(dx as f64, dy as f64, step);
        Point {
            x: clamp_i64_to_i32(start.x as i64 + sx.round() as i64),
            y: clamp_i64_to_i32(start.y as i64 + sy.round() as i64),
        }
    } else {
        raw_end
    };

    if options.lock_axis {
        let dx = end.x as i64 - start.x as i64;
        let dy = end.y as i64 - start.y as i64;
        if dx.abs() >= dy.abs() {
            // Horizontal (ties choose horizontal).
            end.y = start.y;
        } else {
            // Vertical.
            end.x = start.x;
        }
    }
    end
}

/// Measures from `start` to the snapped position of `raw_end`.
pub fn measure(start: Point, raw_end: Point, options: Snap) -> Measure {
    let end = snap(start, raw_end, options);
    let dx = end.x as i64 - start.x as i64;
    let dy = end.y as i64 - start.y as i64;
    let width = dx.abs();
    let height = dy.abs();
    let distance_px = (dx as f64).hypot(dy as f64);
    let angle_deg = if dx == 0 && dy == 0 {
        0.0
    } else {
        let mut deg = (dy as f64).atan2(dx as f64).to_degrees();
        if deg < 0.0 {
            deg += 360.0;
        }
        if deg >= 360.0 || deg == 0.0 {
            0.0
        } else {
            deg
        }
    };
    Measure {
        start,
        end,
        dx,
        dy,
        width,
        height,
        distance_px,
        angle_deg,
    }
}

/// Converts a pixel length into `unit` for the given DPI (`dpi == 0` => 96).
///
/// A DIP is 1/96 inch, so `px -> dip` is `px * 96 / dpi`.
pub fn to_unit(px: f64, dpi: u32, unit: Unit) -> f64 {
    let effective_dpi = if dpi == 0 { 96.0 } else { dpi as f64 };
    match unit {
        Unit::Px => px,
        Unit::Dip => px * 96.0 / effective_dpi,
        Unit::Inch => px / effective_dpi,
        Unit::Cm => px * 2.54 / effective_dpi,
    }
}

fn clean_zero(v: f64) -> f64 {
    if v == 0.0 { 0.0 } else { v }
}

/// Formats a pixel distance in the active unit, e.g. `"2202.91 px"`.
pub fn format_distance(px: f64, dpi: u32, unit: Unit) -> String {
    let value = clean_zero(to_unit(px, dpi, unit));
    format!("{value:.2} {}", unit.id())
}

/// Normalizes an angle to `[0, 360)`, formats with one decimal, and wraps
/// values that round up to 360 back to `"0.0°"`.
pub fn format_angle(angle_deg: f64) -> String {
    if !angle_deg.is_finite() {
        return "0.0°".to_string();
    }
    let normalized = angle_deg.rem_euclid(360.0);
    let rounded = (normalized * 10.0).round() / 10.0;
    let wrapped = if rounded >= 360.0 || rounded == 0.0 {
        0.0
    } else {
        rounded
    };
    format!("{wrapped:.1}°")
}

/// Formats a box dimension line, e.g. `"1920 × 1080 px"`.
pub fn format_box_line(width: i64, height: i64) -> String {
    format!("{width} × {height} px")
}

/// Builds the clipboard summary for a measurement.
///
/// In pixels this is `"1920 × 1080 px · dist 2202.91 px · 29.4°"`. For other
/// units the box and distance are shown in the active unit.
pub fn format_measure_copy(m: Measure, dpi: u32, unit: Unit) -> String {
    let box_part = match unit {
        Unit::Px => format_box_line(m.width, m.height),
        _ => format!(
            "{:.2} × {:.2} {}",
            clean_zero(to_unit(m.width as f64, dpi, unit)),
            clean_zero(to_unit(m.height as f64, dpi, unit)),
            unit.id()
        ),
    };
    format!(
        "{box_part} · dist {} · {}",
        format_distance(m.distance_px, dpi, unit),
        format_angle(m.angle_deg)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn point_and_defaults() {
        assert_eq!(Point::default(), Point::new(0, 0));
        assert_eq!(Point::new(-3, 7), Point { x: -3, y: 7 });
        assert_eq!(Unit::default(), Unit::Px);
        assert_eq!(Snap::default(), Snap { lock_axis: false, angle_step_deg: None });
    }

    #[test]
    fn unit_metadata_cycle_and_parse() {
        assert_eq!(Unit::ALL, [Unit::Px, Unit::Dip, Unit::Inch, Unit::Cm]);
        assert_eq!(
            Unit::ALL.iter().map(|u| u.id()).collect::<Vec<_>>(),
            vec!["px", "dip", "in", "cm"]
        );
        for u in Unit::ALL {
            assert!(!u.label().is_empty());
            assert_eq!(Unit::parse(u.id()), Some(u));
            assert_eq!(Unit::parse(&u.id().to_ascii_uppercase()), Some(u));
        }
        assert_eq!(Unit::Px.cycle(), Unit::Dip);
        assert_eq!(Unit::Dip.cycle(), Unit::Inch);
        assert_eq!(Unit::Inch.cycle(), Unit::Cm);
        assert_eq!(Unit::Cm.cycle(), Unit::Px);

        assert_eq!(Unit::parse("inch"), Some(Unit::Inch));
        assert_eq!(Unit::parse(" Inches "), Some(Unit::Inch));
        assert_eq!(Unit::parse("in"), Some(Unit::Inch));
        assert_eq!(Unit::parse("PIXELS"), Some(Unit::Px));
        assert_eq!(Unit::parse("dp"), Some(Unit::Dip));
        assert_eq!(Unit::parse("centimetre"), Some(Unit::Cm));
        assert_eq!(Unit::parse("CM"), Some(Unit::Cm));
        assert_eq!(Unit::parse("yards"), None);
        assert_eq!(Unit::parse(""), None);
    }

    #[test]
    fn snap_without_modifiers_is_identity() {
        let start = Point::new(10, 20);
        let raw = Point::new(-35, 72);
        assert_eq!(snap(start, raw, Snap::default()), raw);
        // Out-of-range angle steps are ignored.
        assert_eq!(
            snap(start, raw, Snap { lock_axis: false, angle_step_deg: Some(0) }),
            raw
        );
        assert_eq!(
            snap(start, raw, Snap { lock_axis: false, angle_step_deg: Some(181) }),
            raw
        );
    }

    #[test]
    fn axis_lock_keeps_dominant_component_and_ties_go_horizontal() {
        let start = Point::new(100, 200);
        let lock = Snap { lock_axis: true, angle_step_deg: None };
        assert_eq!(snap(start, Point::new(110, 203), lock), Point::new(110, 200));
        assert_eq!(snap(start, Point::new(103, 215), lock), Point::new(100, 215));
        assert_eq!(snap(start, Point::new(90, 197), lock), Point::new(90, 200));
        assert_eq!(snap(start, Point::new(95, 215), lock), Point::new(100, 215));
        // Diagonal ties choose horizontal in every quadrant.
        assert_eq!(snap(start, Point::new(105, 205), lock), Point::new(105, 200));
        assert_eq!(snap(start, Point::new(95, 205), lock), Point::new(95, 200));
        assert_eq!(snap(start, Point::new(105, 195), lock), Point::new(105, 200));
        assert_eq!(snap(start, Point::new(95, 195), lock), Point::new(95, 200));
        // Zero vector stays put.
        assert_eq!(snap(start, start, lock), start);
    }

    #[test]
    fn angle_snap_quarters_and_horizontal_tie() {
        let start = Point::new(0, 0);
        let snap90 = Snap { lock_axis: false, angle_step_deg: Some(90) };

        // 3-4-5 triangle at ~36.87 degrees snaps to 0 while preserving length 5.
        assert_eq!(snap(start, Point::new(4, 3), snap90), Point::new(5, 0));
        // ~53.13 degrees snaps to 90.
        assert_eq!(snap(start, Point::new(3, 4), snap90), Point::new(0, 5));
        // 45-degree diagonals are ties and must choose horizontal.
        assert_eq!(snap(start, Point::new(10, 10), snap90), Point::new(14, 0));
        assert_eq!(snap(start, Point::new(-10, 10), snap90), Point::new(-14, 0));
        assert_eq!(snap(start, Point::new(-10, -10), snap90), Point::new(-14, 0));
        assert_eq!(snap(start, Point::new(10, -10), snap90), Point::new(14, 0));
    }

    #[test]
    fn angle_snap_other_steps() {
        let start = Point::new(10, 10);
        // ~26.57 degrees snaps to 30, length sqrt(125) = 11.1803 -> (9.68, 5.59).
        let snapped = snap(start, Point::new(20, 15), Snap { lock_axis: false, angle_step_deg: Some(30) });
        assert_eq!(snapped, Point::new(20, 16));

        // 38.66 degrees snaps to 45, length sqrt(164) = 12.806 -> (9.055, 9.055).
        let snapped = snap(start, Point::new(20, 18), Snap { lock_axis: false, angle_step_deg: Some(45) });
        assert_eq!(snapped, Point::new(19, 19));

        // 180-degree step collapses to horizontal in both directions.
        let snap180 = Snap { lock_axis: false, angle_step_deg: Some(180) };
        assert_eq!(snap(Point::new(0, 0), Point::new(8, 2), snap180), Point::new(8, 0));
        assert_eq!(snap(Point::new(0, 0), Point::new(-8, 2), snap180), Point::new(-8, 0));
        // Exact 90 degrees is a tie between 0 and 180, both horizontal; picks 0.
        assert_eq!(snap(Point::new(0, 0), Point::new(0, 10), snap180), Point::new(10, 0));

        // ~21.8 degrees snaps to 0 with a 45-degree step, preserving length.
        let snap45 = Snap { lock_axis: false, angle_step_deg: Some(45) };
        assert_eq!(snap(Point::new(0, 0), Point::new(10, 4), snap45), Point::new(11, 0));

        // 1-degree step snaps ~44.7 degrees up to 45, preserving length.
        let snapped = snap(
            Point::new(0, 0),
            Point::new(100, 99),
            Snap { lock_axis: false, angle_step_deg: Some(1) },
        );
        assert_eq!(snapped, Point::new(100, 100));
    }

    #[test]
    fn angle_snap_runs_before_axis_lock() {
        // 38.66 deg -> 45 deg (tie, horizontal preferred) at length 12.806:
        // (9.055, 9.055) rounds to (9, 9); axis lock then sees a tie and picks
        // horizontal (9, 0). Without angle snapping first, raw (10, 8) would
        // lock horizontally to (10, 0) instead.
        let result = snap(
            Point::new(0, 0),
            Point::new(10, 8),
            Snap { lock_axis: true, angle_step_deg: Some(45) },
        );
        assert_eq!(result, Point::new(9, 0));
    }

    #[test]
    fn snap_handles_i32_extremes_without_overflow() {
        let start = Point::new(i32::MIN, i32::MIN);
        let raw = Point::new(i32::MAX, i32::MAX);
        // 45 degrees with a 90-degree step is a tie and chooses horizontal;
        // the rotated length exceeds the i32 range and must clamp, not wrap.
        let clamped = snap(
            start,
            raw,
            Snap { lock_axis: false, angle_step_deg: Some(90) },
        );
        assert_eq!(clamped, Point::new(i32::MAX, i32::MIN));
    }

    #[test]
    fn measure_basic_and_quadrants() {
        let m = measure(Point::new(0, 0), Point::new(3, 4), Snap::default());
        assert_eq!(m.end, Point::new(3, 4));
        assert_eq!((m.dx, m.dy, m.width, m.height), (3, 4, 3, 4));
        assert_eq!(m.distance_px, 5.0);
        assert!(approx(m.angle_deg, 53.130102354, 1e-6));

        let right = measure(Point::new(0, 0), Point::new(10, 0), Snap::default());
        assert_eq!((right.angle_deg, right.distance_px), (0.0, 10.0));
        let down = measure(Point::new(0, 0), Point::new(0, 10), Snap::default());
        assert!(approx(down.angle_deg, 90.0, 1e-9));
        let left = measure(Point::new(0, 0), Point::new(-10, 0), Snap::default());
        assert!(approx(left.angle_deg, 180.0, 1e-9));
        let up = measure(Point::new(0, 0), Point::new(0, -10), Snap::default());
        assert!(approx(up.angle_deg, 270.0, 1e-9));

        let up_left = measure(Point::new(10, 10), Point::new(0, 0), Snap::default());
        assert_eq!((up_left.dx, up_left.dy), (-10, -10));
        assert_eq!((up_left.width, up_left.height), (10, 10));
        assert!(approx(up_left.angle_deg, 225.0, 1e-9));

        let zero = measure(Point::new(5, 6), Point::new(5, 6), Snap::default());
        assert_eq!((zero.dx, zero.dy, zero.width, zero.height), (0, 0, 0, 0));
        assert_eq!(zero.distance_px, 0.0);
        assert_eq!(zero.angle_deg, 0.0);
    }

    #[test]
    fn measure_reference_diagonal_and_clipboard_string() {
        let m = measure(Point::new(0, 0), Point::new(1920, 1080), Snap::default());
        assert_eq!((m.width, m.height, m.dx, m.dy), (1920, 1080, 1920, 1080));
        assert!(approx(m.distance_px, 2202.9071700822983, 1e-9));
        assert!(approx(m.angle_deg, 29.357753542791276, 1e-9));
        assert_eq!(
            format_measure_copy(m, 96, Unit::Px),
            "1920 × 1080 px · dist 2202.91 px · 29.4°"
        );
        assert_eq!(
            format_measure_copy(m, 96, Unit::Inch),
            "20.00 × 11.25 in · dist 22.95 in · 29.4°"
        );
        assert_eq!(
            format_measure_copy(m, 192, Unit::Dip),
            "960.00 × 540.00 dip · dist 1101.45 dip · 29.4°"
        );
        assert_eq!(format_box_line(1920, 1080), "1920 × 1080 px");
        assert_eq!(format_box_line(0, -5), "0 × -5 px");
    }

    #[test]
    fn measure_snaps_using_options() {
        let snapped = measure(
            Point::new(0, 0),
            Point::new(10, 10),
            Snap { lock_axis: true, angle_step_deg: Some(90) },
        );
        assert_eq!(snapped.end, Point::new(14, 0));
        assert_eq!((snapped.dx, snapped.dy), (14, 0));
        assert_eq!(snapped.distance_px, 14.0);
        assert_eq!(snapped.angle_deg, 0.0);
    }

    #[test]
    fn measure_handles_i32_extremes() {
        let start = Point::new(i32::MIN, i32::MIN);
        let end = Point::new(i32::MAX, i32::MAX);
        let m = measure(start, end, Snap::default());
        let full = i32::MAX as i64 - i32::MIN as i64;
        assert_eq!(full, 4_294_967_295);
        assert_eq!((m.dx, m.dy, m.width, m.height), (full, full, full, full));
        assert!(m.distance_px.is_finite());
        assert!(approx(m.distance_px, (full as f64) * 2.0_f64.sqrt(), 1.0));
        assert!(approx(m.angle_deg, 45.0, 1e-9));

        let clamped = snap(
            start,
            end,
            Snap { lock_axis: false, angle_step_deg: Some(30) },
        );
        // Snapping 45 degrees to 30 keeps length but must clamp to i32 bounds.
        assert_eq!(clamped.x, i32::MAX);
        assert!(clamped.y >= i32::MIN && clamped.y <= i32::MAX);
    }

    #[test]
    fn unit_conversion_at_96_and_192_dpi() {
        assert_eq!(to_unit(96.0, 96, Unit::Px), 96.0);
        assert_eq!(to_unit(96.0, 96, Unit::Dip), 96.0);
        assert_eq!(to_unit(96.0, 96, Unit::Inch), 1.0);
        assert!(approx(to_unit(96.0, 96, Unit::Cm), 2.54, 1e-12));

        assert_eq!(to_unit(96.0, 192, Unit::Px), 96.0);
        assert_eq!(to_unit(96.0, 192, Unit::Dip), 48.0);
        assert_eq!(to_unit(96.0, 192, Unit::Inch), 0.5);
        assert!(approx(to_unit(96.0, 192, Unit::Cm), 1.27, 1e-12));

        // dpi == 0 falls back to 96 DPI.
        assert_eq!(to_unit(96.0, 0, Unit::Dip), 96.0);
        assert_eq!(to_unit(96.0, 0, Unit::Inch), 1.0);
        assert!(approx(to_unit(96.0, 0, Unit::Cm), 2.54, 1e-12));

        assert_eq!(to_unit(0.0, 144, Unit::Inch), 0.0);
        assert_eq!(to_unit(-96.0, 96, Unit::Cm), -2.54);
        assert_eq!(to_unit(144.0, 144, Unit::Inch), 1.0);
    }

    #[test]
    fn distance_formatting() {
        assert_eq!(format_distance(96.0, 96, Unit::Px), "96.00 px");
        assert_eq!(format_distance(96.0, 96, Unit::Inch), "1.00 in");
        assert_eq!(format_distance(96.0, 96, Unit::Cm), "2.54 cm");
        assert_eq!(format_distance(96.0, 192, Unit::Dip), "48.00 dip");
        assert_eq!(format_distance(2202.9071700822983, 96, Unit::Px), "2202.91 px");
        assert_eq!(format_distance(0.0, 96, Unit::Inch), "0.00 in");
        assert_eq!(format_distance(-0.0, 96, Unit::Px), "0.00 px");
    }

    #[test]
    fn angle_formatting_normalizes_and_wraps() {
        assert_eq!(format_angle(0.0), "0.0°");
        assert_eq!(format_angle(29.3577535), "29.4°");
        assert_eq!(format_angle(90.0), "90.0°");
        assert_eq!(format_angle(180.0), "180.0°");
        assert_eq!(format_angle(359.94), "359.9°");
        assert_eq!(format_angle(359.96), "0.0°");
        assert_eq!(format_angle(-0.04), "0.0°");
        assert_eq!(format_angle(360.0), "0.0°");
        assert_eq!(format_angle(720.0), "0.0°");
        assert_eq!(format_angle(-90.0), "270.0°");
        assert_eq!(format_angle(-0.06), "359.9°");
        assert_eq!(format_angle(450.0), "90.0°");
        assert_eq!(format_angle(-450.0), "270.0°");
        assert_eq!(format_angle(f64::NAN), "0.0°");
        assert_eq!(format_angle(f64::INFINITY), "0.0°");
    }
}
