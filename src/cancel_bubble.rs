//! Reusable physics-driven white cancel bubble component.
//!
//! Spawns a translucent white spring-physics bubble around the cursor when:
//! - The user goes AFK (no movement for ~2.6s while nothing is pinned yet), OR
//! - The user triggers a rapid-exit gesture (fast mouse shake or rapid triple-click).
//!
//! While visible:
//! - Clicking dismisses/cancels the active overlay immediately.
//! - Moving normally (for AFK mode) smoothly dissolves the bubble back so picking continues.
//! - Staying idle until the radial ring completes (AFK + 0 pins) auto-cancels cleanly.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CancelReason {
    Afk,
    RapidExit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BubbleEvent {
    None,
    CancelNow,
}

#[derive(Debug, Clone)]
pub struct CancelBubble {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub scale: f32,
    pub alpha: f32,
    pub visible: bool,
    pub reason: CancelReason,
    pub age: f32,
    pub ttl: f32,
    last_move_x: f32,
    last_move_y: f32,
    idle_secs: f32,
    last_dx_sign: i8,
    shake_flips: Vec<f32>,
    click_times: Vec<f32>,
    clock: f32,
}

impl CancelBubble {
    pub const AFK_DELAY_SECS: f32 = 2.6;
    pub const AFK_COUNTDOWN_SECS: f32 = 2.2;
    pub const RAPID_TTL_SECS: f32 = 3.0;
    pub const BASE_RADIUS: f32 = 20.0;

    pub fn new(start_x: f32, start_y: f32) -> Self {
        Self {
            x: start_x,
            y: start_y,
            vx: 0.0,
            vy: 0.0,
            scale: 0.0,
            alpha: 0.0,
            visible: false,
            reason: CancelReason::Afk,
            age: 0.0,
            ttl: Self::AFK_COUNTDOWN_SECS,
            last_move_x: start_x,
            last_move_y: start_y,
            idle_secs: 0.0,
            last_dx_sign: 0,
            shake_flips: Vec::new(),
            click_times: Vec::new(),
            clock: 0.0,
        }
    }

    pub fn trigger(&mut self, reason: CancelReason) {
        self.visible = true;
        self.reason = reason;
        self.age = 0.0;
        self.ttl = match reason {
            CancelReason::Afk => Self::AFK_COUNTDOWN_SECS,
            CancelReason::RapidExit => Self::RAPID_TTL_SECS,
        };
    }

    pub fn dismiss(&mut self) {
        self.visible = false;
        self.idle_secs = 0.0;
        self.shake_flips.clear();
        self.click_times.clear();
    }

    /// Call on mouse clicks. Returns `CancelNow` if clicking while bubble is active.
    pub fn on_click(&mut self) -> BubbleEvent {
        if self.visible && self.alpha > 0.2 {
            return BubbleEvent::CancelNow;
        }
        self.idle_secs = 0.0;
        self.click_times.push(self.clock);
        let cutoff = self.clock - 0.65;
        self.click_times.retain(|&t| t >= cutoff);
        if self.click_times.len() >= 3 {
            self.click_times.clear();
            self.trigger(CancelReason::RapidExit);
        }
        BubbleEvent::None
    }

    /// Advance physics & timers. Call every frame (~16ms).
    pub fn tick(&mut self, dt: f32, tx: f32, ty: f32, pin_count: usize, editing_note: bool) -> BubbleEvent {
        let dt = dt.clamp(0.001, 0.05);
        self.clock += dt;

        // Track cursor displacement for idle & shake detection.
        let mdx = tx - self.last_move_x;
        let mdy = ty - self.last_move_y;
        let dist = (mdx * mdx + mdy * mdy).sqrt();
        if dist >= 6.0 {
            self.last_move_x = tx;
            self.last_move_y = ty;
            self.idle_secs = 0.0;

            // Detect brisk horizontal mouse shake (>= 4 flips inside 0.45s).
            if mdx.abs() > 14.0 {
                let sign = if mdx > 0.0 { 1 } else { -1 };
                if self.last_dx_sign != 0 && sign != self.last_dx_sign {
                    self.shake_flips.push(self.clock);
                    let cutoff = self.clock - 0.45;
                    self.shake_flips.retain(|&t| t >= cutoff);
                    if self.shake_flips.len() >= 4 && !self.visible {
                        self.shake_flips.clear();
                        self.trigger(CancelReason::RapidExit);
                    }
                }
                self.last_dx_sign = sign;
            }

            // Moving normally dismisses an AFK bubble immediately so picking feels effortless.
            if self.visible && self.reason == CancelReason::Afk && dist >= 10.0 {
                self.dismiss();
            }
        } else if !editing_note {
            self.idle_secs += dt;
            if !self.visible && pin_count == 0 && self.idle_secs >= Self::AFK_DELAY_SECS {
                self.trigger(CancelReason::Afk);
            }
        }

        // Critically-damped spring follow with slight trailing feel.
        let stiffness = 240.0f32;
        let damping = 22.0f32;
        let ax = (tx - self.x) * stiffness - self.vx * damping;
        let ay = (ty - self.y) * stiffness - self.vy * damping;
        self.vx += ax * dt;
        self.vy += ay * dt;
        self.x += self.vx * dt;
        self.y += self.vy * dt;

        let target_a = if self.visible { 1.0 } else { 0.0 };
        let k = 1.0 - (-dt / if self.visible { 0.075 } else { 0.11 }).exp();
        self.alpha += (target_a - self.alpha) * k;
        self.scale += (target_a - self.scale) * (1.0 - (-dt / 0.085).exp());
        if !self.visible && self.alpha < 0.015 {
            self.alpha = 0.0;
            self.scale = 0.0;
        }

        if self.visible {
            self.age += dt;
            if self.age >= self.ttl {
                if self.reason == CancelReason::Afk && pin_count == 0 {
                    return BubbleEvent::CancelNow;
                }
                self.dismiss();
            }
        }
        BubbleEvent::None
    }

    /// Remaining ring fraction in `0.0..=1.0`.
    pub fn progress_remaining(&self) -> f32 {
        if self.ttl <= 0.001 {
            return 0.0;
        }
        (1.0 - self.age / self.ttl).clamp(0.0, 1.0)
    }

    /// Subtle velocity-driven squash/stretch ratio (horizontal, vertical).
    pub fn squash(&self) -> (f32, f32) {
        let speed = (self.vx * self.vx + self.vy * self.vy).sqrt().min(900.0);
        let stretch = (speed / 3600.0).clamp(0.0, 0.22);
        if self.vx.abs() >= self.vy.abs() {
            (1.0 + stretch, 1.0 - stretch * 0.65)
        } else {
            (1.0 - stretch * 0.65, 1.0 + stretch)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn afk_spawns_only_when_zero_pins_and_auto_cancels() {
        let mut b = CancelBubble::new(100.0, 100.0);
        // With pins present, AFK never triggers.
        for _ in 0..300 {
            assert_eq!(b.tick(0.02, 100.0, 100.0, 2, false), BubbleEvent::None);
        }
        assert!(!b.visible);

        // With 0 pins, AFK triggers after delay then auto-cancels after countdown.
        let mut cancelled = false;
        for _ in 0..300 {
            if b.tick(0.02, 100.0, 100.0, 0, false) == BubbleEvent::CancelNow {
                cancelled = true;
                break;
            }
        }
        assert!(cancelled);
    }

    #[test]
    fn moving_mouse_dismisses_afk_bubble() {
        let mut b = CancelBubble::new(50.0, 50.0);
        b.trigger(CancelReason::Afk);
        assert!(b.visible);
        b.tick(0.016, 90.0, 50.0, 0, false);
        assert!(!b.visible);
    }

    #[test]
    fn clicking_while_bubble_visible_cancels_immediately() {
        let mut b = CancelBubble::new(50.0, 50.0);
        b.trigger(CancelReason::RapidExit);
        b.alpha = 0.8;
        assert_eq!(b.on_click(), BubbleEvent::CancelNow);
    }

    #[test]
    fn rapid_triple_click_spawns_bubble() {
        let mut b = CancelBubble::new(50.0, 50.0);
        assert_eq!(b.on_click(), BubbleEvent::None);
        b.tick(0.05, 50.0, 50.0, 0, false);
        assert_eq!(b.on_click(), BubbleEvent::None);
        b.tick(0.05, 50.0, 50.0, 0, false);
        assert_eq!(b.on_click(), BubbleEvent::None);
        assert!(b.visible);
        assert_eq!(b.reason, CancelReason::RapidExit);
    }
}
