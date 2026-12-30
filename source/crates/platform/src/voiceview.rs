//! Utility: the app can show the microphone of a call next to the keys it shows on the screen. It has a window for that only
//! while it wants to know, and hears one small number from us: when the window appears, and whenever the number changes.
use crate::util::{hwnd, id};
use windows::core::w;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;

/// What the app tells us with when its window came or went.
pub fn ask() -> u32 {
    unsafe { RegisterWindowMessageW(w!("UtilityVoiceAsk")) }
}
/// The window that wants to know, if there is one.
pub fn viewer() -> Option<isize> {
    unsafe { FindWindowExW(Some(HWND_MESSAGE), None, w!("UtilityVoiceView"), None) }.ok().map(id)
}
/// `false`: the window is gone.
pub fn say(to: isize, state: u8) -> bool {
    unsafe { PostMessageW(Some(hwnd(to)), RegisterWindowMessageW(w!("UtilityVoiceState")), WPARAM(state as usize), LPARAM(0)).is_ok() }
}
