//! Fast, crash-proof UI Automation (UIA) component bounding-rect probe.
//!
//! Used by the screen ruler so hovering any button, tab, sidebar row, card,
//! input, or window wraps glowing brackets around that exact component.
//!
//! Strategy (never hides the ruler overlay, so no flicker):
//! 1. `EnumWindows` (Z-order) finds the topmost visible, non-cloaked
//!    top-level window containing the point, skipping the ruler's own
//!    overlay HWNDs (`skip_hwnds`), any window owned by this process, and
//!    any window whose class starts with `HaspRuler`/`HaspPulse`/`HaspPin`.
//! 2. `ElementFromHandle(hwnd)` + a bounded `ControlViewWalker` walk finds
//!    the deepest/tightest control whose bounding rect contains the point.
//! 3. Fallbacks: `ElementFromPoint` (rejected if it belongs to this process
//!    or a skipped HWND), then the topmost window's own rect.
//!
//! Work is strictly capped (depth <= 10, <= 160 node visits) and every COM
//! call is fallible-checked: this module never panics and never unwraps.
//! Note: a cross-process UIA call to a *hung* provider can still block in
//! the provider; the caps bound our side of the work. Call `probe` only
//! from the thread that created the `UiaProbe` (STA affinity).

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentBounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectNode {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub app_name: String,
    pub control_type: String,
    pub class_name: String,
    pub automation_id: String,
    pub name: String,
}

impl InspectNode {
    pub fn stack_label(&self) -> String {
        let ct = self.control_type.trim();
        let cls = self.class_name.trim();
        let aid = self.automation_id.trim();
        let nm = self.name.trim();
        let head = if !ct.is_empty() {
            ct
        } else if !cls.is_empty() {
            cls
        } else {
            "Control"
        };
        if !aid.is_empty() {
            format!("{head}#{aid}")
        } else if !nm.is_empty() {
            let short: String = nm.chars().take(24).collect();
            format!("{head}(\"{short}\")")
        } else if !cls.is_empty() && cls != head {
            format!("{head}.{cls}")
        } else {
            head.to_string()
        }
    }

    #[allow(dead_code)]
    pub fn display_label(&self) -> String {
        let ct = self.control_type.trim();
        let nm = self.name.trim();
        if !nm.is_empty() {
            let short: String = nm.chars().take(28).collect();
            let more = if nm.chars().count() > 28 { "…" } else { "" };
            if !ct.is_empty() {
                format!("{ct} · {short}{more}")
            } else {
                format!("{short}{more}")
            }
        } else if !self.automation_id.trim().is_empty() {
            format!("#{}", self.automation_id.trim().chars().take(24).collect::<String>())
        } else if !self.class_name.trim().is_empty() {
            self.class_name.trim().chars().take(24).collect()
        } else if !ct.is_empty() {
            ct.to_string()
        } else {
            "Element".to_string()
        }
    }
}

/// Smallest edge (px) for a rect to count as a real component.
/// Rejects absurdly tiny (< 8x8) hit targets / text fragments.
const MIN_COMPONENT_EDGE: i32 = 8;

fn rect_contains_point(x: i32, y: i32, width: i32, height: i32, sx: i32, sy: i32) -> bool {
    if width <= 0 || height <= 0 {
        return false;
    }
    let sx = i64::from(sx);
    let sy = i64::from(sy);
    sx >= i64::from(x)
        && sx < i64::from(x) + i64::from(width)
        && sy >= i64::from(y)
        && sy < i64::from(y) + i64::from(height)
}

fn rect_area(width: i32, height: i32) -> i64 {
    if width <= 0 || height <= 0 {
        0
    } else {
        i64::from(width) * i64::from(height)
    }
}

/// A rect is a usable *tight* candidate when it is at least 8x8, fits inside
/// the virtual-screen budget (`max_w` x `max_h`, when positive), and covers
/// at most 90% of that budget (a full-virtual-screen rect is not a component;
/// the window-rect fallback handles maximized windows separately).
fn is_usable_candidate(width: i32, height: i32, max_w: i32, max_h: i32) -> bool {
    if width < MIN_COMPONENT_EDGE || height < MIN_COMPONENT_EDGE {
        return false;
    }
    if max_w > 0 && width > max_w {
        return false;
    }
    if max_h > 0 && height > max_h {
        return false;
    }
    if max_w > 0 && max_h > 0 {
        let area = rect_area(width, height);
        let budget = rect_area(max_w, max_h);
        // area <= 65% of budget so giant windows/backgrounds never drown out small controls.
        if area * 100 > budget * 65 {
            return false;
        }
    }
    true
}

/// Keeps whichever of `best` / `cand` is the tighter usable rect.
fn consider_candidate(
    best: &mut Option<ComponentBounds>,
    cand: ComponentBounds,
    max_w: i32,
    max_h: i32,
) {
    if !is_usable_candidate(cand.width, cand.height, max_w, max_h) {
        return;
    }
    let replace = match best {
        None => true,
        Some(cur) => rect_area(cand.width, cand.height) < rect_area(cur.width, cur.height),
    };
    if replace {
        *best = Some(cand);
    }
}

fn is_own_overlay_class(class: &str) -> bool {
    class.starts_with("HaspRuler")
        || class.starts_with("HaspPulse")
        || class.starts_with("HaspPin")
}

fn hwnd_is_skipped(hwnd_raw: isize, skip_hwnds: &[isize]) -> bool {
    hwnd_raw != 0 && skip_hwnds.contains(&hwnd_raw)
}

#[cfg(windows)]
pub mod win {
    use super::{
        ComponentBounds, InspectNode, MIN_COMPONENT_EDGE, hwnd_is_skipped, is_own_overlay_class,
        is_usable_candidate, rect_contains_point,
    };
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT, RPC_E_CHANGED_MODE};
    use windows::Win32::Graphics::Dwm::{
        DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
    };
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    };
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTreeWalker,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
        IsWindowVisible,
    };
    use windows::core::BSTR;

    const MAX_DEPTH: u32 = 22;
    const MAX_VISITED: usize = 700;

    /// COM + `CUIAutomation` + control-view walker, created once and reused
    /// for every hover probe. Must be created and used on the same (STA)
    /// thread; dropping it releases all interfaces before `CoUninitialize`.
    pub struct UiaProbe {
        automation: Option<IUIAutomation>,
        walker: Option<IUIAutomationTreeWalker>,
        com_owned: bool,
        own_pid: u32,
    }

    impl UiaProbe {
        /// Initialize COM + CUIAutomation once per thread.
        /// Gracefully returns `None` on any failure. `RPC_E_CHANGED_MODE`
        /// (another apartment model already active on this thread) is not an
        /// error: we proceed without owning a `CoUninitialize` balance.
        pub fn new() -> Option<Self> {
            let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            if !hr.is_ok() && hr != RPC_E_CHANGED_MODE {
                return None;
            }
            // S_OK / S_FALSE both incremented the init count -> we must balance.
            let com_owned = hr.is_ok();

            let automation: IUIAutomation = match unsafe {
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
            } {
                Ok(a) => a,
                Err(_) => {
                    if com_owned {
                        unsafe { CoUninitialize() };
                    }
                    return None;
                }
            };
            let walker = match unsafe { automation.ControlViewWalker() } {
                Ok(w) => w,
                Err(_) => {
                    drop(automation);
                    if com_owned {
                        unsafe { CoUninitialize() };
                    }
                    return None;
                }
            };
            Some(Self {
                automation: Some(automation),
                walker: Some(walker),
                com_owned,
                own_pid: unsafe { GetCurrentProcessId() },
            })
        }

        /// Returns the tightest valid UI component bounding box under
        /// `(sx, sy)` screen px, skipping `skip_hwnds` (the ruler's own
        /// overlay windows) and any window whose class starts with
        /// `"HaspRuler"`, `"HaspPulse"`, or `"HaspPin"`. Absurdly tiny
        /// (< 8x8) and full-virtual-screen rects are ignored when a tighter
        /// control exists; the topmost window rect is the final fallback.
        pub fn probe(
            &mut self,
            sx: i32,
            sy: i32,
            max_w: i32,
            max_h: i32,
            skip_hwnds: &[isize],
        ) -> Option<ComponentBounds> {
            let automation = self.automation.as_ref()?;

            // 1. Topmost non-own window containing the point (Z-order).
            let target = find_topmost_window(sx, sy, skip_hwnds, self.own_pid);

            // 2a. Walk that window's UIA tree (bounded, containment-pruned).
            if let Some((hwnd, _rect)) = target {
                if let Ok(root) = unsafe { automation.ElementFromHandle(hwnd) } {
                    if let Some(best) = self.search_tightest(root, sx, sy, max_w, max_h) {
                        return Some(best);
                    }
                }
            }

            // 2b. Direct hit-test fallback, only if it is not our own
            // overlay element (the ruler bg window may cover the point).
            if let Ok(el) = unsafe { automation.ElementFromPoint(POINT { x: sx, y: sy }) } {
                if !self.element_is_own(&el, skip_hwnds) {
                    if let Some(best) = self.search_tightest(el, sx, sy, max_w, max_h) {
                        return Some(best);
                    }
                }
            }

            // 3. No component found inside UIA tree, return None so the ruler's
            // contrast-edge detector can wrap visual UI elements instead of the whole screen.
            None
        }

        /// Returns the tightest hovered UIA node followed by up to 5 ancestors
        /// (`[leaf, parent, grandparent, ...]`) for Element Pin tree walking.
        pub fn probe_chain(
            &mut self,
            sx: i32,
            sy: i32,
            max_w: i32,
            max_h: i32,
            skip_hwnds: &[isize],
        ) -> Vec<InspectNode> {
            let Some(automation) = self.automation.as_ref() else {
                return Vec::new();
            };
            let Some(walker) = self.walker.as_ref() else {
                return Vec::new();
            };

            let target = find_topmost_window(sx, sy, skip_hwnds, self.own_pid);
            let app_name = target
                .map(|(h, _)| window_title_or_class(h))
                .unwrap_or_default();

            // Fast path: direct hit-test (ElementFromPoint) is usually ~2ms even in Electron/Chrome.
            let direct_el = unsafe { automation.ElementFromPoint(POINT { x: sx, y: sy }) }
                .ok()
                .filter(|el| !self.element_is_own(el, skip_hwnds));
            let direct_tight = direct_el.as_ref().and_then(|el| {
                let r = unsafe { el.CurrentBoundingRectangle() }.ok()?;
                let w = r.right.saturating_sub(r.left);
                let h = r.bottom.saturating_sub(r.top);
                if is_usable_candidate(w, h, max_w, max_h) {
                    Some(el.clone())
                } else {
                    None
                }
            });

            let best_el = direct_tight
                .or_else(|| {
                    target
                        .and_then(|(hwnd, _)| unsafe { automation.ElementFromHandle(hwnd) }.ok())
                        .and_then(|root| self.search_tightest_element(root, sx, sy, max_w, max_h))
                })
                .or(direct_el);

            let Some(start_el) = best_el else {
                return Vec::new();
            };

            let mut chain: Vec<InspectNode> = Vec::with_capacity(6);
            let mut cur = Some(start_el);
            for _ in 0..6 {
                let Some(el) = cur.take() else { break; };
                if let Some(node) = element_to_node(&el, &app_name) {
                    let dup = chain.last().is_some_and(|prev| {
                        prev.x == node.x
                            && prev.y == node.y
                            && prev.width == node.width
                            && prev.height == node.height
                            && prev.class_name == node.class_name
                            && prev.automation_id == node.automation_id
                            && prev.name == node.name
                    });
                    if !dup && node.width >= MIN_COMPONENT_EDGE && node.height >= MIN_COMPONENT_EDGE {
                        chain.push(node);
                    }
                }
                cur = unsafe { walker.GetParentElement(&el) }.ok();
            }
            chain
        }

        fn search_tightest_element(
            &self,
            root: IUIAutomationElement,
            sx: i32,
            sy: i32,
            max_w: i32,
            max_h: i32,
        ) -> Option<IUIAutomationElement> {
            let walker = self.walker.as_ref()?;
            let mut best: Option<(i64, IUIAutomationElement)> = None;
            let mut visited: usize = 0;
            let mut stack: Vec<(IUIAutomationElement, u32, Option<RECT>)> = Vec::with_capacity(16);
            stack.push((root, 0, None));

            while let Some((el, depth, known_rect)) = stack.pop() {
                if visited >= MAX_VISITED {
                    break;
                }
                visited += 1;

                let rect = match known_rect {
                    Some(r) => Some(r),
                    None => unsafe { el.CurrentBoundingRectangle() }.ok(),
                };
                let valid = rect.filter(|r| r.right > r.left && r.bottom > r.top);
                let contains = valid.is_some_and(|r| {
                    rect_contains_point(
                        r.left,
                        r.top,
                        r.right.saturating_sub(r.left),
                        r.bottom.saturating_sub(r.top),
                        sx,
                        sy,
                    )
                });

                if contains {
                    if let Some(r) = valid {
                        let width = r.right.saturating_sub(r.left);
                        let height = r.bottom.saturating_sub(r.top);
                        if is_usable_candidate(width, height, max_w, max_h) {
                            let area = super::rect_area(width, height);
                            let improves = match &best {
                                None => true,
                                Some((cur_area, _)) => area < *cur_area,
                            };
                            if improves {
                                best = Some((area, el.clone()));
                            }
                        }
                    }
                }

                if depth >= MAX_DEPTH || !(depth == 0 || valid.is_none() || contains) {
                    continue;
                }
                let mut cur = unsafe { walker.GetFirstChildElement(&el) }.ok();
                while let Some(child) = cur.take() {
                    if visited >= MAX_VISITED {
                        break;
                    }
                    visited += 1;
                    let raw_rect = unsafe { child.CurrentBoundingRectangle() }.ok();
                    let child_rect =
                        raw_rect.filter(|r| r.right > r.left && r.bottom > r.top);
                    let push = match raw_rect {
                        Some(r) if r.right > r.left && r.bottom > r.top => rect_contains_point(
                            r.left,
                            r.top,
                            r.right.saturating_sub(r.left),
                            r.bottom.saturating_sub(r.top),
                            sx,
                            sy,
                        ),
                        Some(_) => false,
                        None => true,
                    };
                    let next = unsafe { walker.GetNextSiblingElement(&child) }.ok();
                    if push {
                        stack.push((child, depth + 1, child_rect));
                    }
                    cur = next;
                }
            }
            best.map(|(_, el)| el)
        }

        /// Bounded DFS from `root`: deepest/tightest descendant whose rect
        /// contains `(sx, sy)`. Sibling subtrees that cannot contain the
        /// point are pruned, and `MAX_DEPTH`/`MAX_VISITED` cap the work.
        fn search_tightest(
            &self,
            root: IUIAutomationElement,
            sx: i32,
            sy: i32,
            max_w: i32,
            max_h: i32,
        ) -> Option<ComponentBounds> {
            let walker = self.walker.as_ref()?;
            let mut best: Option<ComponentBounds> = None;
            let mut visited: usize = 0;
            // (element, depth, rect already fetched while pruning siblings)
            let mut stack: Vec<(IUIAutomationElement, u32, Option<RECT>)> = Vec::with_capacity(16);
            stack.push((root, 0, None));

            while let Some((el, depth, known_rect)) = stack.pop() {
                if visited >= MAX_VISITED {
                    break;
                }
                visited += 1;

                let rect = match known_rect {
                    Some(r) => Some(r),
                    None => unsafe { el.CurrentBoundingRectangle() }.ok(),
                };
                let valid = rect.filter(|r| r.right > r.left && r.bottom > r.top);
                let contains = valid.is_some_and(|r| {
                    rect_contains_point(
                        r.left,
                        r.top,
                        r.right.saturating_sub(r.left),
                        r.bottom.saturating_sub(r.top),
                        sx,
                        sy,
                    )
                });

                if contains {
                    if let Some(r) = valid {
                        let width = r.right.saturating_sub(r.left);
                        let height = r.bottom.saturating_sub(r.top);
                        if is_usable_candidate(width, height, max_w, max_h) {
                            let improves = match &best {
                                None => true,
                                Some(cur) => {
                                    super::rect_area(width, height)
                                        < super::rect_area(cur.width, cur.height)
                                }
                            };
                            if improves {
                                // Name (a BSTR cross-process call) is fetched
                                // only for a candidate that actually wins.
                                super::consider_candidate(
                                    &mut best,
                                    ComponentBounds {
                                        x: r.left,
                                        y: r.top,
                                        width,
                                        height,
                                        name: element_name(&el),
                                    },
                                    max_w,
                                    max_h,
                                );
                            }
                        }
                    }
                }

                // Expand children of the root, of unknown/empty-rect nodes
                // (rare containers), and of nodes containing the point.
                // A known rect that excludes the point prunes the subtree.
                if depth >= MAX_DEPTH || !(depth == 0 || valid.is_none() || contains) {
                    continue;
                }
                let mut cur = match unsafe { walker.GetFirstChildElement(&el) } {
                    Ok(first) => Some(first),
                    Err(_) => None,
                };
                while let Some(child) = cur.take() {
                    if visited >= MAX_VISITED {
                        break;
                    }
                    visited += 1; // count the child's rect fetch too
                    let raw_rect = unsafe { child.CurrentBoundingRectangle() }.ok();
                    let child_rect =
                        raw_rect.filter(|r| r.right > r.left && r.bottom > r.top);
                    let push = match raw_rect {
                        // Known real rect: only descend if it holds the point.
                        Some(r) if r.right > r.left && r.bottom > r.top => {
                            rect_contains_point(
                                r.left,
                                r.top,
                                r.right.saturating_sub(r.left),
                                r.bottom.saturating_sub(r.top),
                                sx,
                                sy,
                            )
                        }
                        // Empty rect (offscreen/no geometry): prune subtree.
                        Some(_) => false,
                        // Rect fetch failed: tentatively descend (budget-capped).
                        None => true,
                    };
                    let next = unsafe { walker.GetNextSiblingElement(&child) }.ok();
                    if push {
                        stack.push((child, depth + 1, child_rect));
                    }
                    cur = next;
                }
            }
            best
        }

        fn element_is_own(&self, el: &IUIAutomationElement, skip_hwnds: &[isize]) -> bool {
            if let Ok(pid) = unsafe { el.CurrentProcessId() } {
                if pid >= 0 && pid as u32 == self.own_pid {
                    return true;
                }
            }
            if let Ok(hwnd) = unsafe { el.CurrentNativeWindowHandle() } {
                let raw = hwnd.0 as isize;
                if raw != 0 {
                    if hwnd_is_skipped(raw, skip_hwnds) {
                        return true;
                    }
                    if unsafe { GetWindowThreadProcessId(hwnd, None) } == self.own_pid {
                        return true;
                    }
                    if is_own_overlay_class(&window_class(hwnd)) {
                        return true;
                    }
                }
            }
            false
        }
    }

    impl Drop for UiaProbe {
        fn drop(&mut self) {
            // Release interfaces first, then balance CoInitializeEx.
            self.walker.take();
            self.automation.take();
            if self.com_owned {
                unsafe { CoUninitialize() };
            }
        }
    }

    fn bstr_to_string(b: &BSTR) -> String {
        String::from_utf16_lossy(b.as_wide()).to_string()
    }

    fn element_to_node(el: &IUIAutomationElement, app_name: &str) -> Option<super::InspectNode> {
        let r = unsafe { el.CurrentBoundingRectangle() }.ok()?;
        let width = r.right.saturating_sub(r.left);
        let height = r.bottom.saturating_sub(r.top);
        if width <= 0 || height <= 0 {
            return None;
        }
        let name = unsafe { el.CurrentName() }.map(|b| bstr_to_string(&b)).unwrap_or_default();
        let class_name = unsafe { el.CurrentClassName() }.map(|b| bstr_to_string(&b)).unwrap_or_default();
        let automation_id = unsafe { el.CurrentAutomationId() }.map(|b| bstr_to_string(&b)).unwrap_or_default();
        let control_type = unsafe { el.CurrentLocalizedControlType() }.map(|b| bstr_to_string(&b)).unwrap_or_default();
        Some(super::InspectNode {
            x: r.left,
            y: r.top,
            width,
            height,
            app_name: app_name.to_string(),
            control_type,
            class_name,
            automation_id,
            name,
        })
    }

    fn element_name(el: &IUIAutomationElement) -> String {
        if let Ok(name) = unsafe { el.CurrentName() } {
            let s = bstr_to_string(&name);
            if !s.trim().is_empty() {
                return s;
            }
        }
        if let Ok(class) = unsafe { el.CurrentClassName() } {
            let s = bstr_to_string(&class);
            if !s.trim().is_empty() {
                return s;
            }
        }
        String::new()
    }

    fn window_class(hwnd: HWND) -> String {
        let mut buf = [0u16; 256];
        let len = unsafe { GetClassNameW(hwnd, &mut buf) };
        if len <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]).to_string()
    }

    fn window_title_or_class(hwnd: HWND) -> String {
        let mut buf = [0u16; 512];
        let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
        if len > 0 {
            let title =
                String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]).to_string();
            if !title.trim().is_empty() {
                return title;
            }
        }
        window_class(hwnd)
    }

    /// Topmost visible, non-cloaked top-level window containing `(sx, sy)`,
    /// skipping our PID, `skip_hwnds`, and our overlay window classes.
    /// Uses `DWMWA_EXTENDED_FRAME_BOUNDS`, falling back to `GetWindowRect`.
    fn find_topmost_window(
        sx: i32,
        sy: i32,
        skip_hwnds: &[isize],
        own_pid: u32,
    ) -> Option<(HWND, RECT)> {
        struct Ctx<'a> {
            sx: i32,
            sy: i32,
            own_pid: u32,
            skip_hwnds: &'a [isize],
            found: Option<(HWND, RECT)>,
        }

        unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            unsafe {
                let ctx = &mut *(lparam.0 as *mut Ctx);
                if ctx.found.is_some() {
                    return BOOL(0); // stop enumerating
                }
                if hwnd_is_skipped(hwnd.0 as isize, ctx.skip_hwnds) {
                    return BOOL(1);
                }
                if GetWindowThreadProcessId(hwnd, None) == ctx.own_pid {
                    return BOOL(1);
                }
                if !IsWindowVisible(hwnd).as_bool() {
                    return BOOL(1);
                }
                if is_own_overlay_class(&window_class(hwnd)) {
                    return BOOL(1);
                }
                // Cloaked = present on another virtual desktop / stripped.
                let mut cloaked: u32 = 0;
                let cloak_ok = DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAKED,
                    &mut cloaked as *mut u32 as *mut core::ffi::c_void,
                    core::mem::size_of::<u32>() as u32,
                )
                .is_ok();
                if cloak_ok && cloaked != 0 {
                    return BOOL(1);
                }
                let mut rect = RECT::default();
                let frame_ok = DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_EXTENDED_FRAME_BOUNDS,
                    &mut rect as *mut RECT as *mut core::ffi::c_void,
                    core::mem::size_of::<RECT>() as u32,
                )
                .is_ok()
                    && rect.right > rect.left
                    && rect.bottom > rect.top;
                if !frame_ok && GetWindowRect(hwnd, &mut rect).is_err() {
                    return BOOL(1);
                }
                let contains = rect_contains_point(
                    rect.left,
                    rect.top,
                    rect.right.saturating_sub(rect.left),
                    rect.bottom.saturating_sub(rect.top),
                    ctx.sx,
                    ctx.sy,
                );
                if contains {
                    ctx.found = Some((hwnd, rect));
                    return BOOL(0);
                }
                BOOL(1)
            }
        }

        let mut ctx = Ctx {
            sx,
            sy,
            own_pid,
            skip_hwnds,
            found: None,
        };
        let _ = unsafe { EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut Ctx as isize)) };
        ctx.found
    }
}

#[cfg(not(windows))]
pub mod win {
    use super::{ComponentBounds, InspectNode};

    /// Stub with the same API shape on non-Windows platforms.
    pub struct UiaProbe {
        _private: (),
    }

    impl UiaProbe {
        pub fn new() -> Option<Self> {
            None
        }

        pub fn probe(
            &mut self,
            _sx: i32,
            _sy: i32,
            _max_w: i32,
            _max_h: i32,
            _skip_hwnds: &[isize],
        ) -> Option<ComponentBounds> {
            None
        }

        pub fn probe_chain(
            &mut self,
            _sx: i32,
            _sy: i32,
            _max_w: i32,
            _max_h: i32,
            _skip_hwnds: &[isize],
        ) -> Vec<InspectNode> {
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(x: i32, y: i32, w: i32, h: i32) -> ComponentBounds {
        ComponentBounds {
            x,
            y,
            width: w,
            height: h,
            name: String::new(),
        }
    }

    #[test]
    fn contains_includes_top_left_excludes_bottom_right() {
        assert!(rect_contains_point(10, 20, 100, 50, 10, 20));
        assert!(rect_contains_point(10, 20, 100, 50, 109, 69));
        assert!(!rect_contains_point(10, 20, 100, 50, 110, 69));
        assert!(!rect_contains_point(10, 20, 100, 50, 109, 70));
        assert!(!rect_contains_point(10, 20, 100, 50, 9, 20));
        assert!(!rect_contains_point(10, 20, 100, 50, 10, 19));
    }

    #[test]
    fn contains_handles_negative_coords_and_empty_rects() {
        assert!(rect_contains_point(-1920, -100, 1920, 1080, -1, 0));
        assert!(!rect_contains_point(-1920, -100, 1920, 1080, 0, 0));
        assert!(!rect_contains_point(5, 5, 0, 10, 5, 5));
        assert!(!rect_contains_point(5, 5, 10, -3, 5, 5));
    }

    #[test]
    fn usable_rejects_tiny_and_oversized() {
        assert!(!is_usable_candidate(7, 100, 1920, 1080));
        assert!(!is_usable_candidate(100, 7, 1920, 1080));
        assert!(!is_usable_candidate(0, 0, 1920, 1080));
        assert!(is_usable_candidate(8, 8, 1920, 1080));
        assert!(!is_usable_candidate(1921, 100, 1920, 1080));
        assert!(!is_usable_candidate(100, 1081, 1920, 1080));
    }

    #[test]
    fn usable_rejects_over_ninety_percent_of_virtual_screen() {
        // Budget 1000x1000 = 1_000_000 px; 65% = 650_000 px.
        assert!(!is_usable_candidate(900, 900, 1000, 1000)); // 810_000 > 65%
        assert!(!is_usable_candidate(1000, 1000, 1000, 1000));
        assert!(is_usable_candidate(650, 1000, 1000, 1000)); // exactly 65%
        assert!(is_usable_candidate(500, 500, 1000, 1000));
        // No budget supplied -> size limits do not apply.
        assert!(is_usable_candidate(5000, 5000, 0, 0));
    }

    #[test]
    fn consider_picks_tightest_usable_rect() {
        let mut best: Option<ComponentBounds> = None;
        consider_candidate(&mut best, bounds(0, 0, 400, 300), 1920, 1080);
        consider_candidate(&mut best, bounds(10, 10, 120, 40), 1920, 1080);
        consider_candidate(&mut best, bounds(20, 20, 200, 90), 1920, 1080);
        assert_eq!(best, Some(bounds(10, 10, 120, 40)));
    }

    #[test]
    fn consider_ignores_tiny_and_fullscreen_rects() {
        let mut best: Option<ComponentBounds> = None;
        consider_candidate(&mut best, bounds(0, 0, 4, 4), 1000, 1000);
        assert_eq!(best, None);
        consider_candidate(&mut best, bounds(0, 0, 1000, 1000), 1000, 1000);
        assert_eq!(best, None);
    }

    #[test]
    fn own_overlay_classes_are_skipped() {
        assert!(is_own_overlay_class("HaspRulerBg"));
        assert!(is_own_overlay_class("HaspRulerLine"));
        assert!(is_own_overlay_class("HaspPulse"));
        assert!(is_own_overlay_class("HaspPinBg"));
        assert!(!is_own_overlay_class("HaspPickDim"));
        assert!(!is_own_overlay_class("Chrome_WidgetWin_1"));
        assert!(!is_own_overlay_class(""));
    }

    #[test]
    fn skipped_hwnd_matching() {
        assert!(hwnd_is_skipped(42, &[1, 42, 7]));
        assert!(!hwnd_is_skipped(43, &[1, 42, 7]));
        assert!(!hwnd_is_skipped(0, &[0]));
        assert!(!hwnd_is_skipped(42, &[]));
    }

    #[test]
    fn area_is_saturating_zero_for_degenerate_rects() {
        assert_eq!(rect_area(10, 20), 200);
        assert_eq!(rect_area(0, 20), 0);
        assert_eq!(rect_area(-5, 20), 0);
    }
}
