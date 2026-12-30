//! Global hotkey RAII registration wrapping `hasp_core::hotkey_spec`.
pub use hasp_core::hotkey_spec::*;

#[cfg(windows)]
pub use platform::HotkeyRegistration;

#[cfg(windows)]
mod platform {
    use super::{Hotkey, HotkeyError};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        HOT_KEY_MODIFIERS, RegisterHotKey, UnregisterHotKey,
    };

    pub struct HotkeyRegistration {
        hwnd: HWND,
        id: i32,
        #[allow(dead_code)]
        pub hotkey: Hotkey,
        active: bool,
    }

    impl HotkeyRegistration {
        pub fn register(hwnd: HWND, id: i32, hotkey: Hotkey) -> Result<Self, HotkeyError> {
            unsafe {
                RegisterHotKey(hwnd, id, HOT_KEY_MODIFIERS(hotkey.win_modifiers()), hotkey.vk)
            }
            .map_err(|e| HotkeyError::from_code(e.code().0 as u32))?;
            Ok(Self { hwnd, id, hotkey, active: true })
        }

        pub fn unregister(&mut self) {
            if self.active {
                unsafe { let _ = UnregisterHotKey(self.hwnd, self.id); }
                self.active = false;
            }
        }
    }

    impl Drop for HotkeyRegistration {
        fn drop(&mut self) {
            self.unregister();
        }
    }
}
