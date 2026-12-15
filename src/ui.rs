mod input;
mod paint;
mod settings;
mod tray;
mod updates;

use crate::battery::{Reading, Sample};
use crate::bluetooth::{
    Connection, Device, Failure, FindCommand, Snapshot, Status, paired_devices,
};
use crate::phone_update::PhoneUpdateStatus;
use crate::protocol::{
    Accessory, BatteryDetails, Finder, PhoneInfo, Power, Ringer, Source, Telemetry,
};
use settings::{MiniLine, Settings, Shortcut, Updates};
use std::cell::Cell;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tray::Tray;
use updates::{ResultState, Updater};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::{Dwm::*, Gdi::*};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::{
    HiDpi::*,
    Input::KeyboardAndMouse::*,
    Shell::{NIN_BALLOONUSERCLICK, NIN_SELECT, ShellExecuteW},
    WindowsAndMessaging::*,
};
use windows_sys::core::w;

const WIDTH: i32 = 380;
const HEIGHT: i32 = 613;
const MINI_WIDTH: i32 = 352;
const MINI_HEIGHT: i32 = 54;
const LINK_CHANGED: u32 = WM_APP + 1;
const TRAY_EVENT: u32 = WM_APP + 2;
const UPDATE_EVENT: u32 = WM_APP + 3;
const AGE_TIMER: usize = 1;
const FULLSCREEN_TIMER: usize = 2;
const UPDATE_TIMER: usize = 3;
const GLOBAL_KEY: i32 = 1;
const WM_MOUSELEAVE: u32 = 0x02A3;
const NIN_KEYSELECT: u32 = NIN_SELECT + 1;
const DEVICE_MENU_BASE: usize = 100;
const MENU_SETTINGS: usize = 1;
const MENU_DISCONNECT: usize = 2;
const MENU_PIN: usize = 3;
const MENU_LAYOUT: usize = 4;
const MENU_SHOW: usize = 5;
const MENU_HIDE: usize = 6;
const MENU_EXIT: usize = 7;
const MENU_CUSTOM_LIMIT: usize = 8;
const MENU_TARGET: usize = 10;
const MENU_FULLSCREEN: usize = 11;
const MENU_SHORTCUT: usize = 12;
const MENU_FIND: usize = 13;
const MENU_SILENCE: usize = 14;
const MENU_DIAGNOSTICS: usize = 15;
const MENU_ACCESSORIES: usize = 16;
const MENU_FORGET: usize = 17;
const MENU_MINI_BASE: usize = 20;
const MENU_CHECK_UPDATE: usize = 30;
const MENU_UPDATE_OFF: usize = 31;
const MENU_UPDATE_STABLE: usize = 32;
const MENU_UPDATE_ROLLING: usize = 33;
const MENU_UPDATE_PHONE: usize = 34;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Layout,
    Pin,
    Minimize,
    Close,
    Devices,
}

impl Action {
    fn bounds(self, mini: bool) -> Option<[i32; 4]> {
        match (self, mini) {
            (Self::Layout, true) => Some([269, 11, 301, 43]),
            (Self::Devices, true) => Some([306, 11, 338, 43]),
            (Self::Layout, false) => Some([222, 17, 254, 49]),
            (Self::Pin, false) => Some([256, 17, 288, 49]),
            (Self::Minimize, false) => Some([290, 17, 322, 49]),
            (Self::Close, false) => Some([324, 17, 356, 49]),
            (Self::Devices, false) => Some([224, 560, 360, 596]),
            _ => None,
        }
    }
}

fn action_at(mini: bool, x: i32, y: i32) -> Option<Action> {
    [
        Action::Layout,
        Action::Pin,
        Action::Minimize,
        Action::Close,
        Action::Devices,
    ]
    .into_iter()
    .find(|&action| {
        action
            .bounds(mini)
            .is_some_and(|[left, top, right, bottom]| {
                (left..right).contains(&x) && (top..bottom).contains(&y)
            })
    })
}

struct Widget {
    dpi: Cell<u32>,
    settings: Cell<Settings>,
    remember: bool,
    demo: Cell<bool>,
    hover: Cell<Option<Action>>,
    pressed: Cell<Option<Action>>,
    connection: Arc<Connection>,
    taskbar_created: u32,
    tray: Tray,
    age_timer: Cell<bool>,
    full_hidden: Cell<bool>,
    full_override: Cell<bool>,
    graph_hover: Cell<Option<i32>>,
    missing_phone: Cell<bool>,
    active_shortcut: Cell<Option<Shortcut>>,
    updates: Updater,
    phone_requested: Cell<bool>,
    phone_check_prompt: Cell<bool>,
}

impl Widget {
    fn save(&self, settings: Settings) {
        self.settings.set(settings);
        if self.remember {
            settings.save();
        }
    }

    fn snapshot(&self, now: Instant, graph: bool) -> Snapshot {
        if !self.demo.get() {
            return self.connection.snapshot(now, graph);
        }
        let data = Telemetry {
            battery: Some(76),
            details: BatteryDetails {
                temperature: Some(315),
                source: Some(Source::Usb),
            },
            power: Some(Power::Charging),
            saver: false,
            ringer: Some(Ringer::Vibrate),
            dnd: Some(false),
            volumes: [Some(64), Some(42), Some(28), Some(80)],
            phone: PhoneInfo {
                screen: Some(true),
                network: 2,
                route: 2,
                headphones: true,
                finder: Finder::Ready,
                update: None,
                accessories: [
                    Accessory::new("Kablosuz kulaklık", Some(64)),
                    Accessory::new("Saat", Some(82)),
                    Accessory::default(),
                    Accessory::default(),
                ],
            },
        };
        let graph = if graph {
            [
                (60, 82),
                (52, 80),
                (43, 77),
                (32, 73),
                (24, 70),
                (16, 72),
                (9, 74),
                (0, 76),
            ]
            .into_iter()
            .filter_map(|(minutes, level)| {
                Some(Sample {
                    at: now.checked_sub(Duration::from_secs(minutes * 60))?,
                    level,
                    starts_segment: false,
                    event: if minutes == 24 {
                        Some(crate::battery::Event::Plugged)
                    } else {
                        None
                    },
                })
            })
            .collect()
        } else {
            Vec::new()
        };
        Snapshot {
            device: Some(Device {
                name: "Örnek Android".into(),
                address: 0,
            }),
            status: Status::Live,
            latest: Some(Reading { at: now, data }),
            graph,
            summary: Some(crate::battery::ChargeSummary {
                elapsed: Duration::from_secs(42 * 60),
                start: 24,
                end: 81,
                partial: false,
            }),
            failure: None,
            apk_sending: false,
        }
    }
}

pub fn run(demo: bool) {
    if open(demo).is_err() {
        unsafe {
            MessageBoxW(
                null_mut(),
                w!("Telio penceresi başlatılamadı."),
                w!("Telio"),
                MB_OK | MB_ICONERROR,
            )
        };
    }
}

fn open(demo: bool) -> Result<(), ()> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(null());
        let tray = Tray::new(instance);
        let class = WNDCLASSW {
            hInstance: instance,
            lpfnWndProc: Some(window_proc),
            lpszClassName: w!("TelioWidget"),
            hIcon: tray.icon(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(());
        }
        let settings = Settings::load();
        let dpi = GetDpiForSystem().max(96);
        let (width, height) = size(settings.mini, dpi);
        let mut area = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut area as *mut RECT).cast(), 0);
        let window = CreateWindowExW(
            WS_EX_APPWINDOW | if settings.pinned { WS_EX_TOPMOST } else { 0 },
            class.lpszClassName,
            w!("Telio"),
            WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX,
            (area.right - width - scale(24, dpi)).max(area.left),
            (area.bottom - height - scale(24, dpi)).max(area.top),
            width,
            height,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if window.is_null() {
            return Err(());
        }
        let window_dpi = GetDpiForWindow(window).max(96);
        if window_dpi != dpi {
            let (width, height) = size(settings.mini, window_dpi);
            let margin = scale(24, window_dpi);
            SetWindowPos(
                window,
                null_mut(),
                (area.right - width - margin).max(area.left),
                (area.bottom - height - margin).max(area.top),
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        let window_id = window as usize;
        let conn = Connection::start(move || {
            PostMessageW(window_id as HWND, LINK_CHANGED, 0, 0);
        })
        .map_err(|_| ())?;
        conn.set_alert_limit(settings.limit);
        conn.set_target(settings.target);
        let widget = Widget {
            dpi: Cell::new(window_dpi),
            settings: Cell::new(settings),
            remember: !demo,
            demo: Cell::new(demo),
            hover: Cell::new(None),
            pressed: Cell::new(None),
            connection: conn,
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            tray,
            age_timer: Cell::new(false),
            full_hidden: Cell::new(false),
            full_override: Cell::new(false),
            graph_hover: Cell::new(None),
            missing_phone: Cell::new(false),
            active_shortcut: Cell::new(None),
            updates: Updater::new(),
            phone_requested: Cell::new(false),
            phone_check_prompt: Cell::new(false),
        };
        let corner = DWMWCP_ROUND;
        DwmSetWindowAttribute(
            window,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&corner as *const i32).cast(),
            size_of::<i32>() as u32,
        );
        SetWindowLongPtrW(window, GWLP_USERDATA, (&widget as *const Widget) as isize);
        ShowWindow(window, SW_SHOWNORMAL);
        widget.tray.add(window);
        register_shortcut(window, &widget, settings.shortcut);
        set_fullscreen_timer(window, &widget);
        if !demo {
            start_scheduled_updates(window, &widget);
        }
        if !demo && let Some(address) = settings.last_phone {
            let device = paired_devices()
                .into_iter()
                .find(|device| device.address == address);
            widget.missing_phone.set(device.is_none());
            if device.is_some() {
                widget.connection.select(device);
            }
        }
        sync(window, &widget);
        let mut message = MSG::default();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        if IsWindow(window) != 0 {
            widget.tray.remove(window);
            SetWindowLongPtrW(window, GWLP_USERDATA, 0);
            DestroyWindow(window);
        }
    }
    Ok(())
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let ptr = GetWindowLongPtrW(window, GWLP_USERDATA) as *const Widget;
        let Some(widget) = ptr.as_ref() else {
            return DefWindowProcW(window, message, wparam, lparam);
        };
        let dpi = widget.dpi.get();
        let mini = widget.settings.get().mini;
        match message {
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(window, &mut paint);
                if !dc.is_null() {
                    paint::draw(window, dc, widget);
                }
                EndPaint(window, &paint);
            }
            WM_PRINTCLIENT => {
                let dc = wparam as HDC;
                if !dc.is_null() {
                    paint::draw(window, dc, widget);
                }
            }
            LINK_CHANGED => sync(window, widget),
            WM_TIMER if wparam == AGE_TIMER => sync(window, widget),
            WM_TIMER if wparam == FULLSCREEN_TIMER => fullscreen_tick(window, widget),
            WM_TIMER if wparam == UPDATE_TIMER => check_update(window, widget, false),
            UPDATE_EVENT => {
                sync(window, widget);
                if widget.phone_check_prompt.replace(false) {
                    info(
                        window,
                        "Telefon güncellemesi",
                        &phone_update_message(widget),
                    );
                }
                if widget.updates.take_manual() {
                    update_prompt(window, widget);
                }
            }
            WM_CLOSE => hide(window, widget),
            WM_HOTKEY if wparam == GLOBAL_KEY as usize => {
                if IsWindowVisible(window) != 0 && IsIconic(window) == 0 {
                    hide(window, widget);
                } else {
                    show_manual(window, widget);
                }
            }
            TRAY_EVENT => match (lparam & 0xffff) as u32 {
                NIN_SELECT | NIN_KEYSELECT | NIN_BALLOONUSERCLICK | WM_LBUTTONUP => {
                    show_manual(window, widget)
                }
                WM_CONTEXTMENU => {
                    let (x, y) = xy(wparam as LPARAM);
                    show_menu(window, widget, Some(POINT { x, y }));
                }
                _ => (),
            },
            event if event != 0 && event == widget.taskbar_created => {
                widget.tray.add(window);
                if !widget.tray.registered() && IsWindowVisible(window) == 0 {
                    show(window);
                }
                sync(window, widget);
            }
            WM_DPICHANGED => {
                widget.dpi.set((wparam & 0xffff) as u32);
                let placement = &*(lparam as *const RECT);
                let (width, height) = size(mini, widget.dpi.get());
                SetWindowPos(
                    window,
                    null_mut(),
                    placement.left,
                    placement.top,
                    width,
                    height,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                redraw(window);
            }
            WM_NCHITTEST => {
                let (x, y) = xy(lparam);
                let mut position = POINT { x, y };
                ScreenToClient(window, &mut position);
                let (x, y) = (unscale(position.x, dpi), unscale(position.y, dpi));
                let (width, header) = if mini {
                    (MINI_WIDTH, MINI_HEIGHT)
                } else {
                    (WIDTH, 64)
                };
                if (0..width).contains(&x)
                    && (0..header).contains(&y)
                    && action_at(mini, x, y).is_none()
                {
                    return HTCAPTION as LRESULT;
                }
                return HTCLIENT as LRESULT;
            }
            WM_MOUSEMOVE => {
                let (x, y) = xy(lparam);
                let hover = action_at(mini, unscale(x, dpi), unscale(y, dpi));
                if widget.hover.replace(hover) != hover {
                    redraw(window);
                }
                let x = unscale(x, dpi);
                let y = unscale(y, dpi);
                let graph =
                    (!mini && (34..=346).contains(&x) && (477..=529).contains(&y)).then_some(x);
                if widget.graph_hover.replace(graph) != graph {
                    redraw(window);
                }
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: window,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut track);
                if hover.is_some() {
                    SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                }
            }
            WM_MOUSELEAVE => {
                widget.hover.set(None);
                widget.graph_hover.set(None);
                redraw(window);
            }
            WM_LBUTTONDOWN => {
                let (x, y) = xy(lparam);
                let pressed = action_at(mini, unscale(x, dpi), unscale(y, dpi));
                widget.pressed.set(pressed);
                if pressed.is_some() {
                    SetCapture(window);
                }
            }
            WM_CAPTURECHANGED => widget.pressed.set(None),
            WM_LBUTTONUP => {
                let (x, y) = xy(lparam);
                if let Some(pressed) = widget.pressed.take() {
                    ReleaseCapture();
                    if Some(pressed) == action_at(mini, unscale(x, dpi), unscale(y, dpi)) {
                        activate(window, widget, pressed);
                    }
                }
            }
            WM_CONTEXTMENU => activate(window, widget, Action::Devices),
            WM_KEYDOWN => match wparam as u16 {
                VK_RETURN | VK_SPACE => activate(window, widget, Action::Devices),
                VK_F2 => activate(window, widget, Action::Pin),
                VK_F3 => activate(window, widget, Action::Layout),
                _ => return DefWindowProcW(window, message, wparam, lparam),
            },
            WM_DESTROY => {
                KillTimer(window, AGE_TIMER);
                KillTimer(window, FULLSCREEN_TIMER);
                KillTimer(window, UPDATE_TIMER);
                UnregisterHotKey(window, GLOBAL_KEY);
                widget.tray.remove(window);
                widget.connection.select(None);
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
        0
    }
}

fn activate(window: HWND, widget: &Widget, action: Action) {
    unsafe {
        match action {
            Action::Layout => {
                let mut settings = widget.settings.get();
                settings.mini = !settings.mini;
                widget.save(settings);
                widget.hover.set(None);
                resize(window, widget);
            }
            Action::Pin => {
                let mut settings = widget.settings.get();
                settings.pinned = !settings.pinned;
                widget.save(settings);
                SetWindowPos(
                    window,
                    if settings.pinned {
                        HWND_TOPMOST
                    } else {
                        HWND_NOTOPMOST
                    },
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                redraw(window);
            }
            Action::Minimize => {
                ShowWindow(window, SW_MINIMIZE);
            }
            Action::Close => {
                hide(window, widget);
            }
            Action::Devices => show_menu(window, widget, None),
        }
    }
}

fn resize(window: HWND, widget: &Widget) {
    unsafe {
        let mut rect = RECT::default();
        if GetWindowRect(window, &mut rect) == 0 {
            return;
        }
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let (width, height) = size(widget.settings.get().mini, widget.dpi.get());
        let mut x = rect.right - width;
        let mut y = rect.bottom - height;
        if GetMonitorInfoW(monitor, &mut info) != 0 {
            x = x.clamp(
                info.rcWork.left,
                (info.rcWork.right - width).max(info.rcWork.left),
            );
            y = y.clamp(
                info.rcWork.top,
                (info.rcWork.bottom - height).max(info.rcWork.top),
            );
        }
        SetWindowPos(
            window,
            null_mut(),
            x,
            y,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        redraw(window);
    }
}

fn show(window: HWND) {
    unsafe {
        if IsIconic(window) != 0 {
            ShowWindow(window, SW_RESTORE);
        } else {
            ShowWindow(window, SW_SHOW);
        }
        SetForegroundWindow(window);
        redraw(window);
    }
}

fn show_manual(window: HWND, widget: &Widget) {
    if widget.full_hidden.replace(false) {
        widget.full_override.set(true);
    }
    show(window);
}

fn hide(window: HWND, widget: &Widget) {
    widget.full_hidden.set(false);
    unsafe {
        ShowWindow(
            window,
            if widget.tray.registered() {
                SW_HIDE
            } else {
                SW_MINIMIZE
            },
        );
    }
}

fn register_shortcut(window: HWND, widget: &Widget, shortcut: Option<Shortcut>) -> bool {
    let previous = widget.active_shortcut.get();
    unsafe {
        UnregisterHotKey(window, GLOBAL_KEY);
        if let Some(shortcut) = shortcut
            && RegisterHotKey(
                window,
                GLOBAL_KEY,
                shortcut.mods | MOD_NOREPEAT,
                shortcut.key,
            ) == 0
        {
            if let Some(previous) = previous {
                RegisterHotKey(
                    window,
                    GLOBAL_KEY,
                    previous.mods | MOD_NOREPEAT,
                    previous.key,
                );
            }
            return false;
        }
    }
    widget.active_shortcut.set(shortcut);
    true
}

fn set_fullscreen_timer(window: HWND, widget: &Widget) {
    unsafe {
        if widget.settings.get().fullscreen {
            SetTimer(window, FULLSCREEN_TIMER, 1100, None);
        } else {
            KillTimer(window, FULLSCREEN_TIMER);
        }
    }
    fullscreen_tick(window, widget);
}

fn fullscreen_tick(window: HWND, widget: &Widget) {
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground == window {
            return;
        }
        let mut owner = 0;
        GetWindowThreadProcessId(foreground, &mut owner);
        if owner == std::process::id() {
            return;
        }
        let mut bounds = RECT::default();
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let screen = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        let fullscreen = widget.settings.get().fullscreen
            && !foreground.is_null()
            && MonitorFromWindow(foreground, MONITOR_DEFAULTTONEAREST) == screen
            && GetMonitorInfoW(screen, &mut monitor) != 0
            && (DwmGetWindowAttribute(
                foreground,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                (&mut bounds as *mut RECT).cast(),
                size_of::<RECT>() as u32,
            ) == 0
                || GetWindowRect(foreground, &mut bounds) != 0)
            && !(IsZoomed(foreground) != 0
                && GetWindowLongW(foreground, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION)
            && bounds.left <= monitor.rcMonitor.left
            && bounds.top <= monitor.rcMonitor.top
            && bounds.right >= monitor.rcMonitor.right
            && bounds.bottom >= monitor.rcMonitor.bottom;
        if fullscreen {
            if !widget.full_override.get() && IsWindowVisible(window) != 0 && IsIconic(window) == 0
            {
                widget.full_hidden.set(true);
                ShowWindow(window, SW_HIDE);
            }
        } else {
            widget.full_override.set(false);
            if widget.full_hidden.replace(false) {
                ShowWindow(window, SW_SHOWNOACTIVATE);
            }
        }
    }
}

fn start_scheduled_updates(window: HWND, widget: &Widget) {
    unsafe {
        KillTimer(window, UPDATE_TIMER);
    }
    if widget.settings.get().updates != Updates::Off {
        unsafe {
            SetTimer(window, UPDATE_TIMER, 6 * 60 * 60 * 1000, None);
        }
        check_update(window, widget, false);
    }
}

fn check_update(window: HWND, widget: &Widget, manual: bool) {
    let hwnd = window as usize;
    widget
        .updates
        .check(widget.settings.get().updates, manual, move || unsafe {
            PostMessageW(hwnd as HWND, UPDATE_EVENT, 0, 0);
        });
}

fn update_prompt(window: HWND, widget: &Widget) {
    match widget.updates.state() {
        ResultState::Current => info(
            window,
            "Güncellemeler",
            "Bu kanalda daha yeni bir Windows sürümü bulunamadı. APK durumunu Telefon güncellemesi menüsünden görebilirsin.",
        ),
        ResultState::Failed(error) => info(window, "Güncelleme kontrolü", &error),
        ResultState::Ready { tag, .. } => {
            let accepted = unsafe {
                MessageBoxW(window, wide(&format!("Telio {tag} indirildi ve doğrulandı. Şimdi yeniden başlatıp uygulayalım mı?")).as_ptr(),
                w!("Telio güncellemesi"), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES
            };
            if accepted {
                if widget.updates.install() {
                    unsafe {
                        DestroyWindow(window);
                    }
                } else {
                    info(
                        window,
                        "Telio güncellemesi",
                        "Güncelleme başlatılamadı. Yeniden denetleyebilirsin.",
                    );
                }
            }
        }
        _ => (),
    }
}

fn append_update_menu(menu: HMENU, widget: &Widget, settings: Settings) {
    unsafe {
        let updates_menu = CreatePopupMenu();
        if updates_menu.is_null() {
            return;
        }
        let (flags, action) = match widget.updates.state() {
            ResultState::Checking => (MF_STRING | MF_GRAYED, w!("Güncelleme denetleniyor…")),
            ResultState::Ready { .. } => (MF_STRING, w!("İndirilen güncellemeyi uygula…")),
            _ => (MF_STRING, w!("Güncellemeleri denetle")),
        };
        AppendMenuW(updates_menu, flags, MENU_CHECK_UPDATE, action);
        AppendMenuW(
            updates_menu,
            MF_STRING,
            MENU_UPDATE_PHONE,
            w!("Telefon güncellemesi…"),
        );
        AppendMenuW(updates_menu, MF_SEPARATOR, 0, null());
        for (channel, id, label) in [
            (Updates::Off, MENU_UPDATE_OFF, w!("Otomatik denetim kapalı")),
            (Updates::Stable, MENU_UPDATE_STABLE, w!("Kararlı kanal")),
            (
                Updates::Rolling,
                MENU_UPDATE_ROLLING,
                w!("Rolling / deneme kanalı"),
            ),
        ] {
            AppendMenuW(
                updates_menu,
                MF_STRING
                    | if settings.updates == channel {
                        MF_CHECKED
                    } else {
                        MF_UNCHECKED
                    },
                id,
                label,
            );
        }
        if AppendMenuW(
            menu,
            MF_POPUP,
            updates_menu as usize,
            w!("GitHub güncellemeleri"),
        ) == 0
        {
            DestroyMenu(updates_menu);
        }
    }
}

fn sync(window: HWND, widget: &Widget) {
    let now = Instant::now();
    offer_phone_update(widget);
    let view = widget.snapshot(now, false);
    let stale = view.status != Status::Live && view.latest.is_some();
    if stale && !widget.age_timer.get() {
        widget
            .age_timer
            .set(unsafe { SetTimer(window, AGE_TIMER, 15_000, None) } != 0);
    } else if !stale && widget.age_timer.replace(false) {
        unsafe {
            KillTimer(window, AGE_TIMER);
        }
    }
    let name = view
        .device
        .as_ref()
        .map_or("Telefon seçilmedi", |device| device.name.as_str());
    if let Some(device) = &view.device
        && view.status == Status::Live
        && !widget.demo.get()
    {
        let mut settings = widget.settings.get();
        if settings.last_phone != Some(device.address) {
            settings.last_phone = Some(device.address);
            widget.save(settings);
        }
    }
    let tip = match view.latest {
        Some(reading) => {
            let battery = reading
                .data
                .battery
                .map_or_else(|| "Pil —".to_owned(), |level| format!("%{level}"));
            let status = if stale {
                format!("Son ölçüm {}", reading_age(now, reading.at))
            } else {
                power_label(Some(reading.data)).into()
            };
            format!("Telio · {battery} · {status}\n{name}")
        }
        None => format!("Telio · {}\n{name}", status_label(view.status)),
    };
    widget.tray.update(window, tip);
    widget.tray.set_battery(
        window,
        view.latest.and_then(|reading| reading.data.battery),
        view.status == Status::Live
            && view
                .latest
                .is_some_and(|reading| reading.data.plugged() == Some(true)),
    );
    if widget.tray.registered()
        && let Some(notice) = widget.connection.take_alert()
    {
        widget.tray.notification(window, name, notice);
    }
    if unsafe { IsWindowVisible(window) != 0 && IsIconic(window) == 0 } {
        redraw(window);
    }
}

fn offer_phone_update(widget: &Widget) {
    let manual = widget.phone_requested.get();
    let channel = widget.settings.get().updates;
    if widget.demo.get() || (!manual && channel == Updates::Off) {
        return;
    }
    if let Some(package) = widget.updates.phone(channel)
        && widget.connection.offer_apk(package, manual)
    {
        widget.phone_requested.set(false);
    }
}

fn phone_update_message(widget: &Widget) -> String {
    if widget.demo.get() {
        return "Telefon güncellemesi için eşleştirilmiş telefonunu seç.".into();
    }
    let current = widget.snapshot(Instant::now(), false);
    if current.apk_sending {
        return "APK Bluetooth üzerinden telefona gönderiliyor.".into();
    }
    let phone = current.latest.and_then(|reading| reading.data.phone.update);
    if current.status == Status::Live && phone.is_none() {
        return "Telefondaki bu sürüm güncelleme almayı desteklemiyor. Güncelleyiciyi içeren APK’yı bir kez elle kur.".into();
    }
    if current.status == Status::Live
        && let Some(phone) = phone
    {
        match phone.status {
            PhoneUpdateStatus::Receiving => return "Telefon APK’yı alıyor.".into(),
            PhoneUpdateStatus::Ready => return "APK telefonda hazır. Android’deki Telio bildiriminden Güncelle’ye basabilirsin.".into(),
            PhoneUpdateStatus::Rejected => return "Telefon paketi kabul etmedi. Telio sürümünü kontrol edip birkaç saniye sonra tekrar dene.".into(),
            PhoneUpdateStatus::Idle => (),
        }
    }
    if let Some(package) = widget.updates.phone(widget.settings.get().updates) {
        if current.status == Status::Live
            && phone.is_some_and(|phone| phone.installed >= package.version)
        {
            return "Telefonda bu kanalın güncel APK’sı kurulu.".into();
        }
        return format!(
            "{} APK’sı doğrulandı. Uyumlu ve eşleştirilmiş telefon bağlandığında aktarılacak.",
            package.tag
        );
    }
    if let Some(error) = widget.updates.phone_error() {
        return error;
    }
    "Bu kanalda indirilebilir bir Android APK’sı bulunamadı.".into()
}

fn request_phone_update(window: HWND, widget: &Widget) {
    let view = widget.snapshot(Instant::now(), false);
    let phone = view.latest.and_then(|reading| reading.data.phone.update);
    if widget.demo.get() || (view.status == Status::Live && phone.is_none()) {
        info(
            window,
            "Telefon güncellemesi",
            &phone_update_message(widget),
        );
        return;
    }
    widget.phone_requested.set(true);
    if let Some(package) = widget.updates.phone(widget.settings.get().updates) {
        if view.status == Status::Live
            && phone.is_some_and(|phone| {
                phone.installed >= package.version
                    || (phone.status == PhoneUpdateStatus::Ready
                        && phone
                            .candidate
                            .is_some_and(|candidate| candidate >= package.version))
            })
        {
            widget.phone_requested.set(false);
        }
        sync(window, widget);
        info(
            window,
            "Telefon güncellemesi",
            &phone_update_message(widget),
        );
    } else {
        widget.phone_check_prompt.set(true);
        check_update(window, widget, false);
    }
}

fn show_menu(window: HWND, widget: &Widget, tray_point: Option<POINT>) {
    let devices = paired_devices();
    let view = widget.connection.snapshot(Instant::now(), false);
    let active = &view.device;
    let settings = widget.settings.get();
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        if tray_point.is_some() {
            if IsWindowVisible(window) == 0 || IsIconic(window) != 0 {
                AppendMenuW(menu, MF_STRING, MENU_SHOW, w!("Widget’ı göster"));
            } else {
                AppendMenuW(menu, MF_STRING, MENU_HIDE, w!("Tepsiye gizle"));
            }
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
        }
        if devices.is_empty() {
            AppendMenuW(
                menu,
                MF_STRING | MF_GRAYED,
                0,
                w!("Eşleştirilmiş cihaz yok"),
            );
        }
        for (index, device) in devices.iter().enumerate() {
            let name = device.name.replace('&', "&&");
            let duplicate = devices.iter().any(|other| {
                other.address != device.address && other.name.eq_ignore_ascii_case(&device.name)
            });
            let label = if duplicate {
                format!("{name} · {:04X}", device.address & 0xffff)
            } else {
                name
            };
            let flags = if active
                .as_ref()
                .is_some_and(|current| current.address == device.address)
            {
                MF_CHECKED
            } else {
                MF_UNCHECKED
            };
            AppendMenuW(
                menu,
                MF_STRING | flags,
                DEVICE_MENU_BASE + index,
                wide(&label).as_ptr(),
            );
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, MENU_SETTINGS, w!("Bluetooth ayarları…"));
        if active.is_some() {
            AppendMenuW(menu, MF_STRING, MENU_DISCONNECT, w!("Bağlantıyı kes"));
        }
        AppendMenuW(menu, MF_STRING, MENU_DIAGNOSTICS, w!("Bağlantı teşhisi…"));
        if settings.last_phone.is_some() {
            AppendMenuW(menu, MF_STRING, MENU_FORGET, w!("Hatırlanan telefonu unut"));
        }
        let finder = view
            .latest
            .map_or(Finder::Disabled, |reading| reading.data.phone.finder);
        if view.status == Status::Live && finder == Finder::Ringing {
            AppendMenuW(menu, MF_STRING, MENU_SILENCE, w!("Bulma sesini durdur"));
        } else {
            let flags = if view.status == Status::Live && finder == Finder::Ready {
                MF_STRING
            } else {
                MF_STRING | MF_GRAYED
            };
            AppendMenuW(menu, flags, MENU_FIND, w!("Telefonu çaldır"));
        }
        AppendMenuW(
            menu,
            MF_STRING,
            MENU_ACCESSORIES,
            w!("Bluetooth aksesuarları…"),
        );
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        let pin = if settings.pinned {
            MF_CHECKED
        } else {
            MF_UNCHECKED
        };
        AppendMenuW(menu, MF_STRING | pin, MENU_PIN, w!("Her zaman üstte"));
        let layout = if settings.mini {
            MF_CHECKED
        } else {
            MF_UNCHECKED
        };
        AppendMenuW(menu, MF_STRING | layout, MENU_LAYOUT, w!("Mini mod\tF3"));
        let mini_menu = CreatePopupMenu();
        if !mini_menu.is_null() {
            for (index, line) in MiniLine::ALL.into_iter().enumerate() {
                let checked = if line == settings.mini_line {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                };
                AppendMenuW(
                    mini_menu,
                    MF_STRING | checked,
                    MENU_MINI_BASE + index,
                    wide(line.label()).as_ptr(),
                );
            }
            if AppendMenuW(menu, MF_POPUP, mini_menu as usize, w!("Mini modda göster")) == 0 {
                DestroyMenu(mini_menu);
            }
        }
        let limit = settings
            .limit
            .map_or_else(|| "Kapalı".into(), |level| format!("%{level}"));
        let target = settings
            .target
            .map_or_else(|| "Kapalı".into(), |level| format!("%{level}"));
        let key = settings
            .shortcut
            .map_or_else(|| "Kapalı".into(), Shortcut::label);
        AppendMenuW(
            menu,
            MF_STRING,
            MENU_CUSTOM_LIMIT,
            wide(&format!("Düşük pil uyarısı ({limit})…")).as_ptr(),
        );
        AppendMenuW(
            menu,
            MF_STRING,
            MENU_TARGET,
            wide(&format!("Şarj hedefi ({target})…")).as_ptr(),
        );
        AppendMenuW(
            menu,
            MF_STRING,
            MENU_SHORTCUT,
            wide(&format!("Global kısayol ({key})…")).as_ptr(),
        );
        AppendMenuW(
            menu,
            MF_STRING
                | if settings.fullscreen {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                },
            MENU_FULLSCREEN,
            w!("Tam ekranda gizle"),
        );
        append_update_menu(menu, widget, settings);
        if tray_point.is_none() && widget.tray.registered() {
            AppendMenuW(menu, MF_STRING, MENU_HIDE, w!("Tepsiye gizle"));
        }
        AppendMenuW(menu, MF_STRING, MENU_EXIT, w!("Telio’dan çık"));
        let point = if let Some(point) = tray_point {
            point
        } else {
            let [_, _, right, bottom] = Action::Devices.bounds(settings.mini).unwrap();
            let mut point = POINT {
                x: scale(right, widget.dpi.get()),
                y: scale(bottom + 1, widget.dpi.get()),
            };
            ClientToScreen(window, &mut point);
            point
        };
        SetForegroundWindow(window);
        let id = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTALIGN | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            0,
            window,
            null(),
        ) as usize;
        DestroyMenu(menu);
        PostMessageW(window, WM_NULL, 0, 0);
        if tray_point.is_some() {
            widget.tray.return_focus(window);
        }
        widget.hover.set(None);
        match id {
            MENU_SETTINGS => {
                ShellExecuteW(
                    window,
                    null(),
                    w!("ms-settings:bluetooth"),
                    null(),
                    null(),
                    SW_SHOWNORMAL,
                );
            }
            MENU_DISCONNECT => widget.connection.select(None),
            MENU_PIN => activate(window, widget, Action::Pin),
            MENU_LAYOUT => {
                if IsWindowVisible(window) == 0 || IsIconic(window) != 0 {
                    show_manual(window, widget);
                }
                activate(window, widget, Action::Layout);
            }
            MENU_SHOW => show_manual(window, widget),
            MENU_HIDE => hide(window, widget),
            MENU_EXIT => {
                DestroyWindow(window);
                return;
            }
            MENU_CUSTOM_LIMIT | MENU_TARGET => {
                let low = id == MENU_CUSTOM_LIMIT;
                let current = if low { settings.limit } else { settings.target };
                if let Some(value) = choose_percent(
                    window,
                    if low {
                        "Düşük pil uyarısı"
                    } else {
                        "Şarj hedefi"
                    },
                    current,
                    if low { 99 } else { 100 },
                ) {
                    let mut settings = widget.settings.get();
                    if low {
                        settings.limit = value;
                        widget.connection.set_alert_limit(value);
                    } else {
                        settings.target = value;
                        widget.connection.set_target(value);
                    }
                    widget.save(settings);
                }
            }
            MENU_SHORTCUT => {
                let current = settings.shortcut.map_or_else(String::new, Shortcut::label);
                if let Some(value) = input::ask(
                    window,
                    "Global kısayol",
                    "Örnek: Ctrl+Alt+T · boş bırakmak kapatır",
                    &current,
                ) {
                    let mut settings = widget.settings.get();
                    let parsed = if value.trim().is_empty() {
                        Some(None)
                    } else {
                        Shortcut::parse(&value).map(Some)
                    };
                    match parsed {
                        Some(key) if register_shortcut(window, widget, key) => {
                            settings.shortcut = key;
                            widget.save(settings);
                        }
                        Some(_) => info(
                            window,
                            "Global kısayol",
                            "Bu kısayol Windows veya başka bir uygulama tarafından kullanılıyor.",
                        ),
                        None => info(
                            window,
                            "Global kısayol",
                            "Ctrl, Alt veya Win ile bir harf, rakam veya F tuşu gir.",
                        ),
                    }
                }
            }
            MENU_FULLSCREEN => {
                let mut settings = widget.settings.get();
                settings.fullscreen = !settings.fullscreen;
                widget.save(settings);
                set_fullscreen_timer(window, widget);
            }
            MENU_FORGET => {
                let mut settings = widget.settings.get();
                settings.last_phone = None;
                widget.save(settings);
                widget.missing_phone.set(false);
                widget.connection.select(None);
            }
            MENU_FIND => {
                widget.connection.find(FindCommand::Play);
            }
            MENU_SILENCE => {
                widget.connection.find(FindCommand::Stop);
            }
            MENU_DIAGNOSTICS => info(window, "Bluetooth bağlantısı", &diagnostic(widget, &view)),
            MENU_ACCESSORIES => {
                let lines = widget
                    .snapshot(Instant::now(), false)
                    .latest
                    .map(|reading| {
                        reading
                            .data
                            .phone
                            .accessories
                            .iter()
                            .filter(|entry| !entry.name().is_empty())
                            .map(|entry| {
                                format!(
                                    "{} · {}",
                                    entry.name(),
                                    entry.level.map_or_else(
                                        || "Pil bilgisi yok".into(),
                                        |level| format!("%{level}")
                                    )
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_default();
                info(
                    window,
                    "Bluetooth aksesuarları",
                    if lines.is_empty() {
                        "Telefon bağlı bir aksesuar bildirmedi."
                    } else {
                        &lines
                    },
                );
            }
            MENU_UPDATE_PHONE => request_phone_update(window, widget),
            MENU_CHECK_UPDATE => {
                if matches!(widget.updates.state(), ResultState::Ready { .. }) {
                    update_prompt(window, widget);
                } else {
                    check_update(window, widget, true);
                }
            }
            MENU_UPDATE_OFF | MENU_UPDATE_STABLE | MENU_UPDATE_ROLLING => {
                let mut settings = widget.settings.get();
                settings.updates = match id {
                    MENU_UPDATE_STABLE => Updates::Stable,
                    MENU_UPDATE_ROLLING => Updates::Rolling,
                    _ => Updates::Off,
                };
                widget.save(settings);
                start_scheduled_updates(window, widget);
            }
            id if (MENU_MINI_BASE..MENU_MINI_BASE + MiniLine::ALL.len()).contains(&id) => {
                let mut settings = widget.settings.get();
                settings.mini_line = MiniLine::ALL[id - MENU_MINI_BASE];
                widget.save(settings);
            }
            id if id >= DEVICE_MENU_BASE => {
                if let Some(device) = devices.get(id - DEVICE_MENU_BASE) {
                    widget.demo.set(false);
                    widget.missing_phone.set(false);
                    widget.connection.select(Some(device.clone()));
                }
            }
            _ => (),
        }
        if IsWindow(window) != 0 {
            sync(window, widget);
        }
    }
}

fn choose_percent(window: HWND, title: &str, current: Option<u8>, max: u8) -> Option<Option<u8>> {
    let mut value = current.map_or_else(String::new, |v| v.to_string());
    let label = format!("Yüzde (1–{max}) · boş bırakmak kapatır");
    loop {
        value = input::ask(window, title, &label, &value)?;
        if value.trim().is_empty() {
            return Some(None);
        }
        if let Ok(level) = value.trim().parse::<u8>()
            && (1..=max).contains(&level)
        {
            return Some(Some(level));
        }
        info(
            window,
            title,
            &format!("1 ile {max} arasında bir tam sayı gir."),
        );
    }
}

fn info(window: HWND, title: &str, message: &str) {
    unsafe {
        MessageBoxW(
            window,
            wide(message).as_ptr(),
            wide(title).as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

fn diagnostic(widget: &Widget, view: &Snapshot) -> String {
    let phase = match (view.status, view.failure) {
        (Status::Idle, _) if widget.missing_phone.get() => {
            "Hatırlanan telefon Windows’un eşleştirilmiş listesinde yok."
        }
        (Status::Idle, _) => {
            "Henüz telefon seçilmedi. Windows Bluetooth ayarlarından eşleştir, ardından Telio menüsünden seç."
        }
        (Status::Live, _) => "Eşleştirme ve Bluetooth bağlantısı tamam. Android’den veri geliyor.",
        (Status::Waiting, _) | (_, Some(Failure::Data)) => {
            "Bluetooth bağlantısı kuruldu. Android’den geçerli Telio verisi bekleniyor."
        }
        (_, Some(Failure::Adapter(_))) => {
            "Windows Bluetooth altyapısı başlatılamadı. Adaptörü kontrol et."
        }
        (_, Some(Failure::Connection(_))) => {
            "Telefon eşleşmiş. Bluetooth bağlantısı kurulamadı. Telefonda Telio paylaşımının açık olduğunu kontrol et."
        }
        (_, Some(Failure::Disconnected)) => "Bluetooth bağlantısı kesildi. Telio yeniden deniyor.",
        _ => "Telefon eşleşmiş. Bluetooth bağlantısı kuruluyor.",
    };
    match view.failure {
        Some(Failure::Adapter(Some(code)) | Failure::Connection(Some(code))) => {
            format!("{phase}\n\nWindows hata kodu: {code}")
        }
        _ => phase.into(),
    }
}

fn status_label(status: Status) -> &'static str {
    match status {
        Status::Idle => "Çevrimdışı",
        Status::Connecting => "Bağlanıyor",
        Status::Waiting => "Veri bekleniyor",
        Status::Live => "Bağlı",
        Status::Retrying => "Yeniden deniyor",
    }
}

fn power_label(data: Option<Telemetry>) -> &'static str {
    match data.and_then(|reading| reading.power) {
        Some(Power::Unplugged) => "Pille çalışıyor",
        Some(Power::Charging) => "Şarj oluyor",
        Some(Power::Full) => "Pil dolu",
        Some(Power::Plugged) => "Güce bağlı",
        None => "Pil bilgisi bekleniyor",
    }
}

fn reading_age(now: Instant, at: Instant) -> String {
    match now.duration_since(at).as_secs() {
        0..=5 => "az önce".to_owned(),
        seconds @ 6..=59 => format!("{seconds} sn önce"),
        seconds @ 60..=3599 => format!("{} dk önce", seconds / 60),
        seconds => format!("{} sa önce", seconds / 3600),
    }
}

fn redraw(window: HWND) {
    unsafe { InvalidateRect(window, null(), 0) };
}

fn scale(value: i32, dpi: u32) -> i32 {
    (value * dpi as i32 + 48) / 96
}
fn size(mini: bool, dpi: u32) -> (i32, i32) {
    let (width, height) = if mini {
        (MINI_WIDTH, MINI_HEIGHT)
    } else {
        (WIDTH, HEIGHT)
    };
    (scale(width, dpi), scale(height, dpi))
}
fn unscale(value: i32, dpi: u32) -> i32 {
    value * 96 / dpi as i32
}
fn xy(value: LPARAM) -> (i32, i32) {
    (value as i16 as i32, (value >> 16) as i16 as i32)
}
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}
