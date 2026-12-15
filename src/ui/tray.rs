use super::TRAY_EVENT;
use std::cell::{Cell, RefCell};
use std::mem::size_of;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HINSTANCE, HWND};
use windows_sys::Win32::UI::{Shell::*, WindowsAndMessaging::*};

pub(super) struct Tray {
    icon: HICON,
    registered: Cell<bool>,
    tip: RefCell<String>,
}

impl Tray {
    pub fn new(instance: HINSTANCE) -> Self {
        Self {
            icon: make_icon(instance),
            registered: Cell::new(false),
            tip: RefCell::new(String::new()),
        }
    }

    pub fn icon(&self) -> HICON {
        if self.icon.is_null() {
            unsafe { LoadIconW(null_mut(), IDI_APPLICATION) }
        } else {
            self.icon
        }
    }

    pub fn registered(&self) -> bool {
        self.registered.get()
    }

    pub fn add(&self, window: HWND) {
        let mut icon = entry(window);
        icon.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
        icon.uCallbackMessage = TRAY_EVENT;
        icon.hIcon = self.icon();
        copy_utf16("Telio", &mut icon.szTip);
        self.tip.borrow_mut().clear();
        unsafe {
            self.registered.set(Shell_NotifyIconW(NIM_ADD, &icon) != 0);
            if self.registered.get() {
                icon.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                Shell_NotifyIconW(NIM_SETVERSION, &icon);
            }
        }
    }

    pub fn remove(&self, window: HWND) {
        if self.registered.replace(false) {
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &entry(window));
            }
        }
    }

    pub fn update(&self, window: HWND, tooltip: String) {
        if !self.registered.get() || *self.tip.borrow() == tooltip {
            return;
        }
        let mut icon = entry(window);
        icon.uFlags = NIF_TIP | NIF_SHOWTIP;
        copy_utf16(&tooltip, &mut icon.szTip);
        if unsafe { Shell_NotifyIconW(NIM_MODIFY, &icon) } != 0 {
            *self.tip.borrow_mut() = tooltip;
        }
    }

    pub fn low_battery(&self, window: HWND, name: &str, level: u8) {
        if !self.registered.get() {
            return;
        }
        let mut icon = entry(window);
        icon.uFlags = NIF_INFO;
        icon.dwInfoFlags = NIIF_INFO | NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
        copy_utf16("Telio · Düşük pil", &mut icon.szInfoTitle);
        copy_utf16(&format!("Pil seviyesi %{level} · {name}"), &mut icon.szInfo);
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &icon);
        }
    }

    pub fn return_focus(&self, window: HWND) {
        if self.registered.get() {
            unsafe {
                Shell_NotifyIconW(NIM_SETFOCUS, &entry(window));
            }
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        if !self.icon.is_null() {
            unsafe {
                DestroyIcon(self.icon);
            }
        }
    }
}

fn entry(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: 1,
        ..Default::default()
    }
}

fn copy_utf16(text: &str, output: &mut [u16]) {
    let capacity = output.len().saturating_sub(1);
    let mut offset = 0;
    for character in text.chars() {
        let end = offset + character.len_utf16();
        if end > capacity {
            break;
        }
        character.encode_utf16(&mut output[offset..end]);
        offset = end;
    }
}

fn make_icon(instance: HINSTANCE) -> HICON {
    let pixels = [
        "................",
        "..############..",
        ".##############.",
        ".#######*######.",
        ".######**######.",
        ".#####***######.",
        ".####****######.",
        ".###********###.",
        ".#######***####.",
        ".######***#####.",
        ".######**######.",
        ".#####**#######.",
        ".#####*########.",
        ".##############.",
        "..############..",
        "................",
    ];
    let mut mask = [0xffu8; 32];
    let mut colors = [0u32; 256];
    for (y, row) in pixels.iter().enumerate() {
        for (x, byte) in row.bytes().enumerate() {
            colors[y * 16 + x] = match byte {
                b'*' => 0xff80_eac6,
                b'#' => 0xff1d_3b38,
                _ => continue,
            };
            mask[y * 2 + x / 8] &= !(0x80 >> (x % 8));
        }
    }
    unsafe {
        CreateIcon(
            instance,
            16,
            16,
            1,
            32,
            mask.as_ptr(),
            colors.as_ptr().cast(),
        )
    }
}
