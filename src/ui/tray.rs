use super::TRAY_EVENT;
use super::language::{t, tf};
use crate::bluetooth::Notice;
use std::cell::{Cell, RefCell};
use std::mem::size_of;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HINSTANCE, HWND};
use windows_sys::Win32::UI::{Shell::*, WindowsAndMessaging::*};

pub(super) struct Tray {
    icon: HICON,
    registered: Cell<bool>,
    tip: RefCell<String>,
    battery_icon: Cell<HICON>,
    battery_state: Cell<(Option<u8>, bool)>,
    instance: HINSTANCE,
}

impl Tray {
    pub fn new(instance: HINSTANCE) -> Self {
        Self {
            icon: make_icon(instance, None, false),
            registered: Cell::new(false),
            tip: RefCell::new(String::new()),
            battery_icon: Cell::new(null_mut()),
            battery_state: Cell::new((None, false)),
            instance,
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
        icon.hIcon = if self.battery_icon.get().is_null() {
            self.icon()
        } else {
            self.battery_icon.get()
        };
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

    pub fn set_battery(&self, window: HWND, level: Option<u8>, plugged: bool) {
        let state = (level, plugged);
        if self.battery_state.get() == state {
            return;
        }
        let new_icon = if level.is_some() {
            make_icon(self.instance, level, plugged)
        } else {
            null_mut()
        };
        let mut icon = entry(window);
        icon.uFlags = NIF_ICON;
        icon.hIcon = if new_icon.is_null() {
            self.icon()
        } else {
            new_icon
        };
        if self.registered.get() && unsafe { Shell_NotifyIconW(NIM_MODIFY, &icon) } == 0 {
            if !new_icon.is_null() {
                unsafe {
                    DestroyIcon(new_icon);
                }
            }
            return;
        }
        let previous = self.battery_icon.replace(new_icon);
        self.battery_state.set(state);
        if !previous.is_null() {
            unsafe {
                DestroyIcon(previous);
            }
        }
    }

    pub fn notification(&self, window: HWND, name: &str, notice: Notice) {
        if !self.registered.get() {
            return;
        }
        let mut icon = entry(window);
        icon.uFlags = NIF_INFO;
        icon.dwInfoFlags = NIIF_INFO | NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
        let (title, level) = match notice {
            Notice::Low(level) => (t("Telio · Düşük pil", "Telio · Low battery"), Some(level)),
            Notice::Target(level) => (
                t("Telio · Şarj hedefi doldu", "Telio · Charge target reached"),
                Some(level),
            ),
            Notice::VolumeRejected => (t("Telio · Telefon sesi", "Telio · Phone volume"), None),
        };
        copy_utf16(title, &mut icon.szInfoTitle);
        let message = level.map_or_else(
            || {
                t(
                    "Android ses değişikliğine izin vermedi.",
                    "Android did not allow the volume change.",
                )
                .into()
            },
            |level| {
                tf!(
                    "Pil seviyesi %{level} · {name}",
                    "Battery level {level}% · {name}"
                )
            },
        );
        copy_utf16(&message, &mut icon.szInfo);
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
        if !self.battery_icon.get().is_null() {
            unsafe {
                DestroyIcon(self.battery_icon.get());
            }
        }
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

fn make_icon(instance: HINSTANCE, level: Option<u8>, plugged: bool) -> HICON {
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
                b'*' if level.is_none() => 0xff80_eac6,
                b'*' => 0xff1d_3b38,
                b'#' => 0xff1d_3b38,
                _ => continue,
            };
            mask[y * 2 + x / 8] &= !(0x80 >> (x % 8));
        }
    }
    if let Some(level) = level {
        const DIGITS: [[u8; 5]; 10] = [
            [7, 5, 5, 5, 7],
            [2, 6, 2, 2, 7],
            [7, 1, 7, 4, 7],
            [7, 1, 7, 1, 7],
            [5, 5, 7, 1, 1],
            [7, 4, 7, 1, 7],
            [7, 4, 7, 5, 7],
            [7, 1, 2, 2, 2],
            [7, 5, 7, 5, 7],
            [7, 5, 7, 1, 7],
        ];
        let text = level.to_string();
        let scale = if text.len() == 3 { 1 } else { 2 };
        let width = text.len() * (3 * scale + 1) - 1;
        let left = (16 - width) / 2;
        let top = if scale == 1 { 7 } else { 5 };
        for (index, digit) in text.bytes().enumerate() {
            for (y, row) in DIGITS[usize::from(digit - b'0')].into_iter().enumerate() {
                for x in 0..3 {
                    if row & (4 >> x) != 0 {
                        for dy in 0..scale {
                            for dx in 0..scale {
                                colors[(top + y * scale + dy) * 16
                                    + left
                                    + index * (3 * scale + 1)
                                    + x * scale
                                    + dx] = 0xffe7_fff7;
                            }
                        }
                    }
                }
            }
        }
        if plugged {
            for (x, y) in [
                (12, 1),
                (11, 2),
                (12, 2),
                (11, 3),
                (12, 3),
                (13, 3),
                (12, 4),
                (11, 4),
            ] {
                colors[y * 16 + x] = 0xffff_cb7a;
            }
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
