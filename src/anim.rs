//! Pure-Rust motion primitives for the add-on UI: easing curves, damped
//! springs, tab-pill glide, toggle stretch, toast lifecycle, and border beam.
//!
//! The motion vocabulary is inspired by SmoothUI, Motion Primitives,
//! NumberFlow, Sonner, and Magic UI, implemented with `std` only.

const MAX_DT: f32 = 0.05;
const MAX_SUBSTEP: f32 = 1.0 / 240.0;
const TOAST_START_OFFSET_Y: f32 = 14.0;
const TOGGLE_STRETCH_GAIN: f32 = 0.015;
const TOGGLE_STRETCH_MAX: f32 = 0.25;

fn clamp_unit(t: f32) -> f32 {
    if t.is_nan() {
        0.0
    } else {
        t.clamp(0.0, 1.0)
    }
}

/// Ease-out cubic curve clamped to `0.0..=1.0` (fast start, gentle stop).
pub fn ease_out_cubic(t: f32) -> f32 {
    let t = clamp_unit(t);
    let inv = 1.0 - t;
    1.0 - inv * inv * inv
}

/// Symmetric ease-in-out cubic curve clamped to `0.0..=1.0`.
pub fn ease_in_out_cubic(t: f32) -> f32 {
    let t = clamp_unit(t);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        let inv = -2.0 * t + 2.0;
        1.0 - (inv * inv * inv) / 2.0
    }
}

/// Parameters for a unit-mass damped spring.
///
/// A spring is critically damped when `damping == 2 * sqrt(stiffness)`;
/// larger damping is overdamped (no overshoot) and smaller damping is
/// underdamped (a touch of bounce).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringConfig {
    pub stiffness: f32,
    pub damping: f32,
    pub precision: f32,
}

impl SpringConfig {
    /// Ultra-crisp, zero-lag motion for tabs, pills, and toggles (~85ms settle).
    pub const SNAPPY: Self = Self {
        stiffness: 820.0,
        damping: 58.0,
        precision: 0.05,
    };

    /// Calm, critically-damped glide for cards and drawers.
    pub const SMOOTH: Self = Self {
        stiffness: 180.0,
        damping: 27.0,
        precision: 0.01,
    };

    /// Underdamped spring with a subtle overshoot for toast pops.
    pub const BOUNCY: Self = Self {
        stiffness: 260.0,
        damping: 20.0,
        precision: 0.01,
    };

    /// NumberFlow-style counter glide with a tight settle threshold.
    pub const NUMBER: Self = Self {
        stiffness: 160.0,
        damping: 25.4,
        precision: 0.001,
    };
}

/// A one-dimensional spring integrated with sub-stepped semi-implicit Euler.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    pub value: f32,
    pub target: f32,
    pub velocity: f32,
    pub config: SpringConfig,
}

impl Spring {
    /// Creates a spring at rest at `initial` (already at its target).
    pub fn new(initial: f32, config: SpringConfig) -> Self {
        Self {
            value: initial,
            target: initial,
            velocity: 0.0,
            config,
        }
    }

    /// Jumps immediately to `v` at rest, with `v` as the new target.
    pub fn snap(&mut self, v: f32) {
        self.value = v;
        self.target = v;
        self.velocity = 0.0;
    }

    /// Sets a new target; the current value and velocity are preserved.
    pub fn set_target(&mut self, v: f32) {
        self.target = v;
    }

    fn precision(&self) -> f32 {
        let p = self.config.precision;
        if p.is_finite() && p > 0.0 { p } else { 0.01 }
    }

    /// Tolerance used at the end of an integration step. Tiny values relative
    /// to the magnitude of `value` can become unrepresentable in `f32` before
    /// they reach the requested precision, so we also accept a small multiple
    /// of the floating-point spacing to guarantee convergence.
    fn integration_tolerance(&self) -> f32 {
        let scale = 1.0_f32
            .max(self.value.abs())
            .max(self.target.abs());
        self.precision()
            .max(scale * f32::EPSILON * 128.0)
    }

    fn at_rest_within(&self, tol: f32) -> bool {
        (self.target - self.value).abs() <= tol && self.velocity.abs() <= tol
    }

    /// True when the value and velocity are both within the settle threshold.
    pub fn is_settled(&self) -> bool {
        self.at_rest_within(self.precision())
    }

    /// Advances the simulation by `dt_secs` (clamped to `0.05` s and
    /// sub-stepped for stability).
    ///
    /// Returns `true` while the spring is still moving. Once settled, it snaps
    /// exactly onto the target, zeroes velocity, and returns `false`.
    pub fn step(&mut self, dt_secs: f32) -> bool {
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        if !dt_secs.is_finite() || dt_secs <= 0.0 {
            return true;
        }
        let dt = dt_secs.min(MAX_DT);
        if dt <= 0.0 {
            return true;
        }
        let substeps = ((dt / MAX_SUBSTEP).ceil() as usize).max(1);
        let h = dt / substeps as f32;
        let k = self.config.stiffness;
        let c = self.config.damping;

        for _ in 0..substeps {
            let accel = -k * (self.value - self.target) - c * self.velocity;
            self.velocity += accel * h;
            self.value += self.velocity * h;
        }

        if !self.value.is_finite() || !self.velocity.is_finite() {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }

        if self.at_rest_within(self.integration_tolerance()) {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

/// Sliding pill behind the active tab, gliding in both position and width.
#[derive(Debug, Clone, PartialEq)]
pub struct TabPillAnim {
    pub x: Spring,
    pub width: Spring,
}

impl TabPillAnim {
    /// Creates a pill already resting at `(initial_x, initial_width)`.
    pub fn new(initial_x: f32, initial_width: f32) -> Self {
        Self {
            x: Spring::new(initial_x, SpringConfig::SNAPPY),
            width: Spring::new(initial_width, SpringConfig::SNAPPY),
        }
    }

    /// Jumps the pill to `(x, width)` with no animation.
    pub fn snap_to(&mut self, x: f32, width: f32) {
        self.x.snap(x);
        self.width.snap(width);
    }

    /// Animates the pill toward `(x, width)`.
    pub fn move_to(&mut self, x: f32, width: f32) {
        self.x.set_target(x);
        self.width.set_target(width);
    }

    /// Advances both springs. Returns `true` while either is still moving.
    pub fn step(&mut self, dt_secs: f32) -> bool {
        let x_moving = self.x.step(dt_secs);
        let width_moving = self.width.step(dt_secs);
        x_moving || width_moving
    }
}

impl Default for TabPillAnim {
    fn default() -> Self {
        Self::new(0.0, 0.0)
    }
}

/// Toggle knob animation: a `0.0..=1.0` spring plus a derived stretch factor.
#[derive(Debug, Clone, PartialEq)]
pub struct ToggleAnim {
    pub progress: Spring,
}

impl ToggleAnim {
    /// Creates a toggle resting in the `on` or `off` position.
    pub fn new(on: bool) -> Self {
        Self {
            progress: Spring::new(if on { 1.0 } else { 0.0 }, SpringConfig::SNAPPY),
        }
    }

    /// Animates the toggle to the requested state.
    pub fn set(&mut self, on: bool) {
        self.progress.set_target(if on { 1.0 } else { 0.0 });
    }

    /// Advances the toggle. Returns `true` while it is still moving.
    pub fn step(&mut self, dt_secs: f32) -> bool {
        self.progress.step(dt_secs)
    }

    /// Current progress, clamped to `0.0..=1.0`.
    pub fn value(&self) -> f32 {
        if self.progress.value.is_finite() {
            self.progress.value.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// Subtle pill stretch driven by velocity: `0.0` at rest, up to `0.25`
    /// during a fast transition.
    pub fn stretch(&self) -> f32 {
        let v = self.progress.velocity;
        if !v.is_finite() {
            return 0.0;
        }
        (v.abs() * TOGGLE_STRETCH_GAIN).clamp(0.0, TOGGLE_STRETCH_MAX)
    }
}

impl Default for ToggleAnim {
    fn default() -> Self {
        Self::new(false)
    }
}

/// A single toast notification managed by [`ToastQueue`].
#[derive(Debug, Clone)]
pub struct ToastItem {
    pub id: u64,
    pub message: String,
    pub is_error: bool,
    pub remaining_secs: f32,
    pub total_secs: f32,
    pub offset_y: Spring,
    pub opacity: Spring,
}

/// FIFO toast queue with spring-animated entrance and timed expiry.
#[derive(Debug, Clone)]
pub struct ToastQueue {
    next_id: u64,
    items: Vec<ToastItem>,
}

impl ToastQueue {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            items: Vec::new(),
        }
    }

    /// Enqueues a toast and returns its unique id.
    ///
    /// `duration_secs` is clamped to `>= 0.0` (non-finite values become `0.0`);
    /// a zero-duration toast is removed on the first positive `step`.
    pub fn push_replacing(
        &mut self,
        message: impl Into<String>,
        is_error: bool,
        duration_secs: f32,
    ) -> u64 {
        self.items.clear();
        self.push(message, is_error, duration_secs)
    }

    pub fn push(
        &mut self,
        message: impl Into<String>,
        is_error: bool,
        duration_secs: f32,
    ) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        if self.next_id == 0 {
            self.next_id = 1;
        }
        let total = if duration_secs.is_finite() {
            duration_secs.max(0.0)
        } else {
            0.0
        };

        let mut offset_y = Spring::new(TOAST_START_OFFSET_Y, SpringConfig::BOUNCY);
        offset_y.set_target(0.0);
        let mut opacity = Spring::new(0.0, SpringConfig::SNAPPY);
        opacity.set_target(1.0);

        self.items.push(ToastItem {
            id,
            message: message.into(),
            is_error,
            remaining_secs: total,
            total_secs: total,
            offset_y,
            opacity,
        });
        id
    }

    /// Advances toast animations, decrements lifetimes, and removes expired
    /// toasts. Returns `true` while any toast remains active.
    pub fn step(&mut self, dt_secs: f32) -> bool {
        let dt = if dt_secs.is_finite() && dt_secs > 0.0 {
            dt_secs
        } else {
            0.0
        };
        for item in &mut self.items {
            let _ = item.offset_y.step(dt);
            let _ = item.opacity.step(dt);
            if dt > 0.0 {
                item.remaining_secs = (item.remaining_secs - dt).max(0.0);
            }
        }
        if dt > 0.0 {
            self.items.retain(|item| item.remaining_secs > 0.0);
        }
        self.has_active()
    }

    /// Active toasts in insertion order.
    pub fn items(&self) -> &[ToastItem] {
        &self.items
    }

    /// True while at least one toast is queued or visible.
    pub fn has_active(&self) -> bool {
        !self.items.is_empty()
    }
}

impl Default for ToastQueue {
    fn default() -> Self {
        Self::new()
    }
}

fn wrap_unit(v: f32) -> f32 {
    if !v.is_finite() {
        return 0.0;
    }
    let wrapped = v.rem_euclid(1.0);
    if wrapped >= 1.0 || wrapped < 0.0 || !wrapped.is_finite() {
        0.0
    } else {
        wrapped
    }
}

/// Phase accumulator for an animated border beam sweeping around a control.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BorderBeam {
    pub phase: f32,
    pub speed_hz: f32,
    pub active: bool,
}

impl BorderBeam {
    /// Creates an active beam starting at phase `0.0`.
    pub fn new(speed_hz: f32) -> Self {
        Self {
            phase: 0.0,
            speed_hz,
            active: true,
        }
    }

    /// Advances the beam by `speed_hz * dt` and wraps it into `0.0..1.0`.
    /// Returns `true` while active; inactive beams do not advance and return
    /// `false`.
    pub fn step(&mut self, dt_secs: f32) -> bool {
        if !self.active {
            return false;
        }
        if self.speed_hz.is_finite() && dt_secs.is_finite() && dt_secs > 0.0 {
            let next = self.phase + self.speed_hz * dt_secs;
            if next.is_finite() {
                self.phase = wrap_unit(next);
            }
        }
        self.active
    }

    /// Current phase normalized into `0.0..1.0` (guaranteed `< 1.0`).
    pub fn normalized(&self) -> f32 {
        wrap_unit(self.phase)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32, tol: f32) -> bool {
        (a - b).abs() <= tol
    }

    fn critical_damping(stiffness: f32) -> f32 {
        2.0 * stiffness.sqrt()
    }

    #[test]
    fn easing_curves_have_expected_values_and_clamp() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert_eq!(ease_out_cubic(-1.0), 0.0);
        assert_eq!(ease_out_cubic(2.0), 1.0);
        assert_eq!(ease_out_cubic(f32::NAN), 0.0);
        assert!(approx(ease_out_cubic(0.5), 0.875, 1e-6));
        assert!(approx(ease_out_cubic(0.25), 0.578125, 1e-6));

        assert_eq!(ease_in_out_cubic(0.0), 0.0);
        assert_eq!(ease_in_out_cubic(1.0), 1.0);
        assert_eq!(ease_in_out_cubic(-1.0), 0.0);
        assert_eq!(ease_in_out_cubic(2.0), 1.0);
        assert_eq!(ease_in_out_cubic(f32::NAN), 0.0);
        assert!(approx(ease_in_out_cubic(0.25), 0.0625, 1e-6));
        assert!(approx(ease_in_out_cubic(0.5), 0.5, 1e-6));
        assert!(approx(ease_in_out_cubic(0.75), 0.9375, 1e-6));

        let mut prev_out = -1.0;
        let mut prev_io = -1.0;
        for i in 0..=100 {
            let t = i as f32 / 100.0;
            let out = ease_out_cubic(t);
            let io = ease_in_out_cubic(t);
            assert!((0.0..=1.0).contains(&out));
            assert!((0.0..=1.0).contains(&io));
            assert!(out >= prev_out);
            assert!(io >= prev_io);
            if i > 0 {
                assert!(out >= t - 1e-6, "ease-out should stay at or above linear");
            }
            prev_out = out;
            prev_io = io;
        }
    }

    #[test]
    fn presets_are_well_formed() {
        for cfg in [
            SpringConfig::SNAPPY,
            SpringConfig::SMOOTH,
            SpringConfig::BOUNCY,
            SpringConfig::NUMBER,
        ] {
            assert!(cfg.stiffness > 0.0 && cfg.stiffness.is_finite());
            assert!(cfg.damping > 0.0 && cfg.damping.is_finite());
            assert!(cfg.precision > 0.0 && cfg.precision < 0.1);
        }
        // Critically damped (or slightly overdamped) presets never overshoot.
        for cfg in [
            SpringConfig::SNAPPY,
            SpringConfig::SMOOTH,
            SpringConfig::NUMBER,
        ] {
            assert!(
                cfg.damping >= critical_damping(cfg.stiffness),
                "expected no-overshoot damping for {cfg:?} (critical {})",
                critical_damping(cfg.stiffness)
            );
        }
        // BOUNCY is deliberately underdamped for a subtle pop.
        assert!(SpringConfig::BOUNCY.damping < critical_damping(SpringConfig::BOUNCY.stiffness));
        assert!(SpringConfig::NUMBER.precision < SpringConfig::SMOOTH.precision);
    }

    #[test]
    fn new_spring_is_settled_at_rest() {
        let mut s = Spring::new(42.0, SpringConfig::SMOOTH);
        assert_eq!(s.value, 42.0);
        assert_eq!(s.target, 42.0);
        assert_eq!(s.velocity, 0.0);
        assert!(s.is_settled());
        let before = s;
        assert!(!s.step(1.0 / 60.0));
        assert_eq!(s, before);
        assert!(!s.step(10.0));
        assert_eq!(s, before);
    }

    #[test]
    fn critically_damped_presets_converge_without_overshoot() {
        for cfg in [
            SpringConfig::SNAPPY,
            SpringConfig::SMOOTH,
            SpringConfig::NUMBER,
        ] {
            let mut s = Spring::new(0.0, cfg);
            s.set_target(100.0);
            assert!(!s.is_settled());
            let mut max_value = f32::NEG_INFINITY;
            let mut min_value = f32::INFINITY;
            let mut steps = 0usize;
            let mut prev = s.value;
            while s.step(1.0 / 60.0) {
                steps += 1;
                assert!(s.value.is_finite() && s.velocity.is_finite());
                assert!(s.value >= prev - 1e-5, "{cfg:?} should approach monotonically");
                prev = s.value;
                max_value = max_value.max(s.value);
                min_value = min_value.min(s.value);
                assert!(steps < 600, "{cfg:?} did not settle in 10 seconds");
            }
            assert_eq!(s.value, 100.0, "{cfg:?} should snap exactly to target");
            assert_eq!(s.velocity, 0.0);
            assert!(s.is_settled());
            assert!(
                max_value <= 100.0 + 1e-3,
                "{cfg:?} overshot to {max_value}"
            );
            assert!(min_value >= -1e-3, "{cfg:?} undershot to {min_value}");
            assert!(steps < 240, "{cfg:?} settled too slowly ({steps} steps)");
            assert!(!s.step(1.0 / 60.0));
        }
    }

    #[test]
    fn bouncy_preset_overshoots_then_settles() {
        let mut s = Spring::new(0.0, SpringConfig::BOUNCY);
        s.set_target(100.0);
        let mut max_value = 0.0f32;
        let mut steps = 0usize;
        while s.step(1.0 / 120.0) {
            steps += 1;
            max_value = max_value.max(s.value);
            assert!(steps < 1_200, "BOUNCY did not settle within 10 seconds");
        }
        assert!(
            max_value > 100.5,
            "BOUNCY should visibly overshoot, peaked at {max_value}"
        );
        assert!(max_value < 120.0, "BOUNCY overshoot should stay subtle: {max_value}");
        assert_eq!(s.value, 100.0);
        assert_eq!(s.velocity, 0.0);
        assert!(s.is_settled());
        assert!(!s.step(1.0 / 120.0));
    }

    #[test]
    fn snap_and_retarget_are_continuous() {
        let mut s = Spring::new(0.0, SpringConfig::SMOOTH);
        s.set_target(100.0);
        for _ in 0..10 {
            assert!(s.step(1.0 / 60.0));
        }
        let before_retarget = s.value;
        s.set_target(-50.0);
        assert_eq!(s.value, before_retarget, "retarget must not jump the value");
        let mut steps = 0usize;
        while s.step(1.0 / 60.0) {
            steps += 1;
            assert!(steps < 600);
        }
        assert_eq!(s.value, -50.0);
        assert!(s.is_settled());

        // Snap cancels motion and immediately rests at the new value.
        s.set_target(200.0);
        assert!(s.step(1.0 / 60.0));
        s.snap(7.5);
        assert_eq!(s.value, 7.5);
        assert_eq!(s.target, 7.5);
        assert_eq!(s.velocity, 0.0);
        assert!(s.is_settled());
        assert!(!s.step(1.0 / 60.0));

        // A fresh target starts moving from the snapped position.
        s.set_target(10.0);
        assert!(!s.is_settled());
        assert!(s.step(1.0 / 60.0));
        assert!(s.value > 7.5 && s.value < 10.0);
    }

    #[test]
    fn non_positive_or_non_finite_dt_is_a_no_op() {
        let mut s = Spring::new(0.0, SpringConfig::SNAPPY);
        s.set_target(100.0);
        let initial = s;
        for bad in [0.0, -0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(s.step(bad), "moving spring should remain moving for dt={bad}");
            assert_eq!(s, initial, "dt={bad} must not integrate");
        }
        // A huge finite dt is clamped rather than rejected.
        assert!(s.step(1_000_000.0));
        assert!(s.value > 0.0 && s.value < 100.0);
        assert!(s.velocity > 0.0);
        assert!(s.value.is_finite() && s.velocity.is_finite());
    }

    #[test]
    fn large_dt_stays_stable_and_eventually_settles() {
        let mut s = Spring::new(0.0, SpringConfig::SNAPPY);
        s.set_target(100.0);
        let mut steps = 0usize;
        while s.step(10.0) {
            steps += 1;
            assert!(s.value.is_finite() && s.velocity.is_finite());
            assert!(
                s.value >= -1e-3 && s.value <= 100.0 + 1e-3,
                "value escaped bounds: {}",
                s.value
            );
            assert!(steps < 200, "spring did not settle under large dt calls");
        }
        assert!(steps > 0);
        assert_eq!(s.value, 100.0);
        assert_eq!(s.velocity, 0.0);
        assert!(s.is_settled());
    }

    #[test]
    fn custom_overdamped_and_tiny_precision_work() {
        let cfg = SpringConfig {
            stiffness: 120.0,
            damping: 40.0,
            precision: 0.0001,
        };
        let mut s = Spring::new(-25.0, cfg);
        s.set_target(75.0);
        let mut steps = 0;
        while s.step(1.0 / 60.0) {
            steps += 1;
            assert!(s.value <= 75.0 + 1e-3);
            assert!(steps < 600);
        }
        assert_eq!(s.value, 75.0);
        // Negative/NaN precision falls back to a sane default instead of hanging.
        let weird = Spring {
            value: 0.0,
            target: 1.0,
            velocity: 0.0,
            config: SpringConfig {
                stiffness: 180.0,
                damping: 27.0,
                precision: f32::NAN,
            },
        };
        assert!(!weird.is_settled());
        let mut weird = weird;
        let mut steps = 0;
        while weird.step(1.0 / 60.0) {
            steps += 1;
            assert!(steps < 600);
        }
        assert_eq!(weird.value, 1.0);
    }

    #[test]
    fn tab_pill_glides_and_snaps() {
        let mut pill = TabPillAnim::new(10.0, 60.0);
        assert_eq!(pill.x.value, 10.0);
        assert_eq!(pill.width.value, 60.0);
        assert!(!pill.step(1.0 / 60.0));

        pill.move_to(140.0, 90.0);
        assert_eq!(pill.x.target, 140.0);
        assert_eq!(pill.width.target, 90.0);
        assert_eq!(pill.x.value, 10.0, "move_to must not teleport");
        assert!(pill.step(1.0 / 60.0));
        assert!(pill.x.value > 10.0);
        assert!(pill.width.value > 60.0);

        let mut steps = 1;
        while pill.step(1.0 / 60.0) {
            steps += 1;
            assert!(pill.x.value <= 140.0 + 1e-3);
            assert!(pill.width.value <= 90.0 + 1e-3);
            assert!(steps < 600);
        }
        assert!(steps < 240, "pill glide took {steps} steps");
        assert_eq!(pill.x.value, 140.0);
        assert_eq!(pill.width.value, 90.0);
        assert!(!pill.step(1.0 / 60.0));

        pill.snap_to(200.0, 50.0);
        assert_eq!(pill.x.value, 200.0);
        assert_eq!(pill.width.value, 50.0);
        assert!(pill.x.is_settled() && pill.width.is_settled());
        assert!(!pill.step(100.0));
        assert_eq!(pill.x.value, 200.0);
    }

    #[test]
    fn tab_pill_reports_moving_while_either_spring_moves() {
        let mut pill = TabPillAnim::new(0.0, 40.0);
        pill.move_to(0.0, 120.0); // only width needs to move
        assert!(pill.step(1.0 / 60.0));
        let mut steps = 1;
        while pill.step(1.0 / 60.0) {
            steps += 1;
            assert_eq!(pill.x.value, 0.0);
            assert!(steps < 600);
        }
        assert_eq!(pill.width.value, 120.0);
        assert_eq!(pill.x.value, 0.0);

        let mut pill = TabPillAnim::default();
        assert_eq!(pill.x.value, 0.0);
        assert_eq!(pill.width.value, 0.0);
        assert!(!pill.step(1.0 / 60.0));
    }

    #[test]
    fn toggle_animates_with_subtle_stretch() {
        let mut toggle = ToggleAnim::new(false);
        assert_eq!(toggle.value(), 0.0);
        assert_eq!(toggle.progress.target, 0.0);
        assert!(!toggle.step(1.0 / 60.0));
        assert_eq!(toggle.stretch(), 0.0);

        toggle.set(true);
        assert_eq!(toggle.progress.target, 1.0);
        assert_eq!(toggle.value(), 0.0, "set should not jump the value");
        assert!(toggle.step(1.0 / 60.0));
        assert!(toggle.value() > 0.0 && toggle.value() <= 1.0);
        assert!(toggle.stretch() > 0.0, "moving toggle should stretch");
        assert!(toggle.stretch() <= 0.25);

        let mut steps = 1;
        let mut max_stretch = toggle.stretch();
        while toggle.step(1.0 / 60.0) {
            steps += 1;
            max_stretch = max_stretch.max(toggle.stretch());
            assert!((0.0..=1.0).contains(&toggle.value()));
            assert!((0.0..=0.25).contains(&toggle.stretch()));
            assert!(steps < 600);
        }
        assert!(steps < 240);
        assert_eq!(toggle.value(), 1.0);
        assert_eq!(toggle.progress.value, 1.0);
        assert_eq!(toggle.stretch(), 0.0);
        assert!(max_stretch > 0.02, "stretch should be perceptible: {max_stretch}");
        assert!(!toggle.step(1.0 / 60.0));

        // Setting the already-active state keeps the toggle at rest.
        toggle.set(true);
        assert!(!toggle.step(1.0 / 60.0));

        toggle.set(false);
        assert!(toggle.step(1.0 / 60.0));
        let mut steps = 1;
        while toggle.step(1.0 / 60.0) {
            steps += 1;
            assert!((0.0..=1.0).contains(&toggle.value()));
            assert!(steps < 600);
        }
        assert_eq!(toggle.value(), 0.0);
        assert_eq!(toggle.stretch(), 0.0);
        assert!(steps < 240);

        let on = ToggleAnim::new(true);
        assert_eq!(on.value(), 1.0);
        assert!(on.progress.is_settled());
        assert_eq!(ToggleAnim::default().value(), 0.0);
    }

    #[test]
    fn toggle_value_and_stretch_are_clamped() {
        let mut toggle = ToggleAnim::new(false);
        toggle.progress.value = 1.4;
        assert_eq!(toggle.value(), 1.0);
        toggle.progress.value = -0.3;
        assert_eq!(toggle.value(), 0.0);
        toggle.progress.value = f32::NAN;
        assert_eq!(toggle.value(), 0.0);
        toggle.progress.velocity = 1000.0;
        assert_eq!(toggle.stretch(), 0.25);
        toggle.progress.velocity = -1000.0;
        assert_eq!(toggle.stretch(), 0.25);
        toggle.progress.velocity = f32::NAN;
        assert_eq!(toggle.stretch(), 0.0);
    }

    #[test]
    fn toast_queue_push_and_fields() {
        let mut q = ToastQueue::new();
        assert!(!q.has_active());
        assert!(q.items().is_empty());
        assert!(!q.step(1.0 / 60.0));

        let id = q.push("Saved", false, 2.0);
        assert_eq!(id, 1);
        assert!(q.has_active());
        assert_eq!(q.items().len(), 1);
        let item = &q.items()[0];
        assert_eq!(item.id, 1);
        assert_eq!(item.message, "Saved");
        assert!(!item.is_error);
        assert_eq!(item.remaining_secs, 2.0);
        assert_eq!(item.total_secs, 2.0);
        assert_eq!(item.offset_y.value, TOAST_START_OFFSET_Y);
        assert_eq!(item.offset_y.target, 0.0);
        assert_eq!(item.opacity.value, 0.0);
        assert_eq!(item.opacity.target, 1.0);

        let id2 = q.push(String::from("Something failed"), true, 0.5);
        assert_eq!(id2, 2);
        assert_eq!(q.items().len(), 2);
        assert!(q.items()[1].is_error);
        assert_eq!(q.items()[1].message, "Something failed");
        assert_ne!(q.items()[0].id, q.items()[1].id);
    }

    #[test]
    fn toast_queue_expires_and_removes_items() {
        let mut q = ToastQueue::new();
        assert_eq!(q.push("first", false, 2.0), 1);
        assert_eq!(q.push("second", true, 0.5), 2);

        assert!(q.step(0.25));
        assert_eq!(q.items().len(), 2);
        assert!(approx(q.items()[0].remaining_secs, 1.75, 1e-4));
        assert!(approx(q.items()[1].remaining_secs, 0.25, 1e-4));

        // Second toast expires; first survives in order.
        assert!(q.step(0.3));
        assert_eq!(q.items().len(), 1);
        assert_eq!(q.items()[0].id, 1);
        assert!(approx(q.items()[0].remaining_secs, 1.45, 1e-4));
        assert!(q.has_active());

        // Remaining time expires -> empty queue, step returns false.
        assert!(!q.step(1.5));
        assert!(!q.has_active());
        assert!(q.items().is_empty());
        assert!(!q.step(1.0));

        // Ids keep increasing across removals.
        assert_eq!(q.push("third", false, 1.0), 3);
        assert_eq!(q.items()[0].id, 3);
    }

    #[test]
    fn toast_queue_large_dt_expires_everything() {
        let mut q = ToastQueue::new();
        q.push("short", false, 1.0);
        q.push("long", false, 5.0);
        assert!(!q.step(100.0));
        assert!(q.items().is_empty());
        assert!(!q.has_active());
    }

    #[test]
    fn toast_queue_handles_zero_and_nonfinite_durations() {
        let mut q = ToastQueue::new();
        q.push("zero", false, 0.0);
        assert_eq!(q.items()[0].total_secs, 0.0);
        assert_eq!(q.items()[0].remaining_secs, 0.0);
        assert!(q.has_active());
        // Zero-duration toasts survive a zero step and expire on positive time.
        assert!(q.step(0.0));
        assert_eq!(q.items().len(), 1);
        assert!(!q.step(1.0 / 60.0));
        assert!(!q.has_active());

        q.push("negative", true, -3.0);
        q.push("nan", false, f32::NAN);
        q.push("inf", false, f32::INFINITY);
        assert_eq!(q.items().len(), 3);
        for item in q.items() {
            assert_eq!(item.total_secs, 0.0);
            assert_eq!(item.remaining_secs, 0.0);
        }
        assert!(!q.step(0.01));
        assert!(q.items().is_empty());
        assert!(!q.has_active());

        // Non-positive / NaN step does not advance timers.
        q.push("keep", false, 1.0);
        assert!(q.step(-5.0));
        assert!(q.step(f32::NAN));
        assert!(q.step(0.0));
        assert!(approx(q.items()[0].remaining_secs, 1.0, 1e-6));
        assert!(q.has_active());
    }

    #[test]
    fn toast_animations_converge_while_toast_lives() {
        let mut q = ToastQueue::new();
        q.push("Long lived", false, 10.0);
        let dt = 1.0 / 60.0;
        let mut steps = 0usize;
        let mut first_opacity = 0.0f32;
        let mut max_opacity = 0.0f32;
        while q.step(dt) && steps < 120 {
            steps += 1;
            let item = &q.items()[0];
            if steps == 1 {
                first_opacity = item.opacity.value;
            }
            assert!(item.opacity.value >= 0.0 && item.opacity.value <= 1.0 + 1e-3);
            assert!(item.offset_y.value.is_finite());
            max_opacity = max_opacity.max(item.opacity.value);
            if item.offset_y.is_settled() && item.opacity.is_settled() {
                break;
            }
        }
        assert!(first_opacity > 0.0 && first_opacity < 0.2);
        assert!(max_opacity > 0.9);
        let item = &q.items()[0];
        assert!(item.offset_y.is_settled());
        assert!(item.opacity.is_settled());
        assert_eq!(item.offset_y.value, 0.0);
        assert_eq!(item.opacity.value, 1.0);
        assert_eq!(item.offset_y.velocity, 0.0);
        assert_eq!(item.opacity.velocity, 0.0);
        assert!(
            approx(item.remaining_secs, 10.0 - steps as f32 * dt, 1e-2),
            "remaining={}",
            item.remaining_secs
        );
        assert!(q.has_active());
    }

    #[test]
    fn border_beam_advances_wraps_and_respects_active() {
        let mut beam = BorderBeam::new(0.5);
        assert_eq!(beam.phase, 0.0);
        assert_eq!(beam.speed_hz, 0.5);
        assert!(beam.active);
        assert_eq!(beam.normalized(), 0.0);

        assert!(beam.step(0.5));
        assert!(approx(beam.phase, 0.25, 1e-6));
        assert!(approx(beam.normalized(), 0.25, 1e-6));

        // 0.25 + 0.5 * 1.5 = 1.0 -> wraps to 0.0.
        assert!(beam.step(1.5));
        assert!(approx(beam.phase, 0.0, 1e-6));
        assert!(approx(beam.normalized(), 0.0, 1e-6));

        assert!(beam.step(0.4));
        assert!(approx(beam.normalized(), 0.2, 1e-6));

        beam.active = false;
        let frozen = beam.phase;
        assert!(!beam.step(2.0));
        assert_eq!(beam.phase, frozen);
        assert!(!beam.step(0.016));
        assert_eq!(beam.phase, frozen);

        beam.active = true;
        assert!(beam.step(0.2));
        assert!(beam.normalized() > 0.2);
        assert!(beam.normalized() < 1.0);
    }

    #[test]
    fn border_beam_handles_multiple_wraps_and_bad_inputs() {
        let mut fast = BorderBeam::new(2.0);
        assert!(fast.step(2.6)); // advance 5.2 -> 0.2
        assert!(approx(fast.normalized(), 0.2, 1e-5));

        let mut many = BorderBeam::new(3.0);
        for _ in 0..100 {
            assert!(many.step(1.0 / 60.0));
            let n = many.normalized();
            assert!((0.0..1.0).contains(&n), "normalized out of range: {n}");
        }

        // Zero, negative, and non-finite dt do not advance an active beam.
        let mut idle = BorderBeam::new(1.0);
        for bad in [0.0, -0.5, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(idle.step(bad));
            assert_eq!(idle.phase, 0.0, "dt={bad} should not advance");
        }
        assert_eq!(idle.normalized(), 0.0);

        // normalized() normalizes manually assigned / odd phases into 0..1.
        let mut odd = BorderBeam::new(1.0);
        odd.phase = -0.25;
        assert!(approx(odd.normalized(), 0.75, 1e-6));
        odd.phase = 3.25;
        assert!(approx(odd.normalized(), 0.25, 1e-6));
        odd.phase = -1e-9;
        let n = odd.normalized();
        assert!((0.0..1.0).contains(&n), "tiny negative phase wrapped to {n}");
        odd.phase = f32::NAN;
        assert_eq!(odd.normalized(), 0.0);
        odd.phase = f32::INFINITY;
        assert_eq!(odd.normalized(), 0.0);
        odd.phase = 1.0;
        assert_eq!(odd.normalized(), 0.0);
    }
}
