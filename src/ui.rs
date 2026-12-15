mod input;
mod language;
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
use language::{Language, t, tf};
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
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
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
const FULLSCREEN_SETTLE_TIMER: usize = 4;
const FULLSCREEN_SETTLE_MS: u32 = 350;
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
const MENU_START_IN_TRAY: usize = 18;
const MENU_FILE_TRANSFER: usize = 19;
const MENU_MINI_BASE: usize = 20;
const MENU_CHECK_UPDATE: usize = 30;
const MENU_UPDATE_OFF: usize = 31;
const MENU_UPDATE_STABLE: usize = 32;
const MENU_UPDATE_ROLLING: usize = 33;
const MENU_UPDATE_PHONE: usize = 34;
const MENU_LANGUAGE_BASE: usize = 40;
const MENU_VOLUME_BASE: usize = 50;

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

#[derive(Clone, Copy, PartialEq, Eq)]
struct Foreground {
    window: HWND,
    fullscreen: bool,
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
    full_candidate: Cell<Option<(Foreground, Instant)>>,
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
                remaining_minutes: Some(41),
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
                volume_control: false,
                volume_rejected: false,
                accessories: [
                    Accessory::new(t("Kablosuz kulaklık", "Wireless headphones"), Some(64)),
                    Accessory::new(t("Saat", "Watch"), Some(82)),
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
                name: t("Örnek Android", "Sample Android").into(),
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
            remaining_minutes: data.details.remaining_minutes,
            failure: None,
            apk_sending: false,
        }
    }
}

pub fn run(demo: bool) {
    let settings = Settings::load();
    settings.language.apply();
    if open(demo, settings).is_err() {
        unsafe {
            MessageBoxW(
                null_mut(),
                wide(t(
                    "Telio penceresi başlatılamadı.",
                    "Could not open the Telio widget.",
                ))
                .as_ptr(),
                w!("Telio"),
                MB_OK | MB_ICONERROR,
            )
        };
    }
}

fn open(demo: bool, settings: Settings) -> Result<(), ()> {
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
        let dpi = GetDpiForSystem().max(96);
        let area = startup_work_area(settings.anchor);
        let [x, y, width, height] = startup_bounds(settings, area, dpi);
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW | if settings.pinned { WS_EX_TOPMOST } else { 0 },
            class.lpszClassName,
            w!("Telio"),
            WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX,
            x,
            y,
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
            let [x, y, width, height] = startup_bounds(settings, area, window_dpi);
            SetWindowPos(
                window,
                null_mut(),
                x,
                y,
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
            full_candidate: Cell::new(None),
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
        register_tray(window, &widget);
        if demo || !settings.start_in_tray || !widget.tray.registered() {
            reveal(window, SW_SHOWNORMAL);
        }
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
            WM_TIMER if wparam == FULLSCREEN_SETTLE_TIMER => {
                KillTimer(window, FULLSCREEN_SETTLE_TIMER);
                fullscreen_tick(window, widget);
            }
            WM_TIMER if wparam == UPDATE_TIMER => check_update(window, widget, false),
            UPDATE_EVENT => {
                sync(window, widget);
                if widget.phone_check_prompt.replace(false) {
                    info(
                        window,
                        t("Telefon güncellemesi", "Phone update"),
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
                register_tray(window, widget);
                if !widget.tray.registered() && IsWindowVisible(window) == 0 {
                    widget.full_hidden.set(false);
                    reset_fullscreen_candidate(window, widget);
                    reveal(window, SW_SHOWNOACTIVATE);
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
            WM_EXITSIZEMOVE => {
                let mut settings = widget.settings.get();
                if let Some(anchor) = window_anchor(window)
                    && settings.anchor != Some(anchor)
                {
                    settings.anchor = Some(anchor);
                    widget.save(settings);
                }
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
                widget.settings.set(settings);
                widget.hover.set(None);
                resize(window, settings.mini, widget.dpi.get());
                if settings.anchor.is_some() {
                    settings.anchor = window_anchor(window).or(settings.anchor);
                }
                widget.save(settings);
                redraw(window);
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
            Action::Minimize | Action::Close => hide(window, widget),
            Action::Devices => show_menu(window, widget, None),
        }
    }
}

fn work_area(monitor: HMONITOR) -> Option<RECT> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    (unsafe { GetMonitorInfoW(monitor, &mut info) } != 0).then_some(info.rcWork)
}

fn startup_work_area(anchor: Option<(i32, i32)>) -> RECT {
    unsafe {
        if let Some((x, y)) = anchor
            && let Some(area) =
                work_area(MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST))
        {
            return area;
        }
        let mut area = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut area as *mut RECT).cast(), 0);
        area
    }
}

fn fit_position(area: RECT, (x, y): (i32, i32), (width, height): (i32, i32)) -> (i32, i32) {
    (
        x.clamp(area.left, (area.right - width).max(area.left)),
        y.clamp(area.top, (area.bottom - height).max(area.top)),
    )
}

fn startup_bounds(settings: Settings, area: RECT, dpi: u32) -> [i32; 4] {
    let (width, height) = size(settings.mini, dpi);
    let margin = scale(24, dpi);
    let position = settings.anchor.map_or(
        (area.right - width - margin, area.bottom - height - margin),
        // Use the last pixel inside the widget so an edge matches its own monitor.
        |(x, y)| (x.saturating_sub(width - 1), y.saturating_sub(height - 1)),
    );
    let (x, y) = fit_position(area, position, (width, height));
    [x, y, width, height]
}

fn window_anchor(window: HWND) -> Option<(i32, i32)> {
    let mut rect = RECT::default();
    (unsafe { IsIconic(window) == 0 && GetWindowRect(window, &mut rect) != 0 })
        .then_some((rect.right - 1, rect.bottom - 1))
}

fn resize(window: HWND, mini: bool, dpi: u32) {
    unsafe {
        let Some((right, bottom)) = window_anchor(window) else {
            return;
        };
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        let (width, height) = size(mini, dpi);
        let position = (right + 1 - width, bottom + 1 - height);
        let (x, y) = work_area(monitor).map_or(position, |area| {
            fit_position(area, position, (width, height))
        });
        SetWindowPos(
            window,
            null_mut(),
            x,
            y,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

fn reveal(window: HWND, command: SHOW_WINDOW_CMD) {
    unsafe {
        ShowWindow(window, command);
        // A launcher can override the first ShowWindow call through STARTUPINFO.
        if IsIconic(window) != 0 {
            ShowWindow(window, SW_RESTORE);
        } else if IsWindowVisible(window) == 0 {
            ShowWindow(window, command);
        }
    }
}

fn show(window: HWND) {
    unsafe {
        reveal(
            window,
            if IsIconic(window) != 0 {
                SW_RESTORE
            } else {
                SW_SHOW
            },
        );
        SetForegroundWindow(window);
        redraw(window);
    }
}

fn show_manual(window: HWND, widget: &Widget) {
    reset_fullscreen_candidate(window, widget);
    if widget.full_hidden.replace(false) {
        widget.full_override.set(true);
    }
    show(window);
}

fn hide(window: HWND, widget: &Widget) {
    reset_fullscreen_candidate(window, widget);
    widget.full_hidden.set(false);
    unsafe {
        if IsWindowVisible(window) == 0 {
            return;
        }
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

fn register_tray(window: HWND, widget: &Widget) {
    widget.tray.add(window);
    unsafe {
        let previous = GetWindowLongW(window, GWL_EXSTYLE) as u32;
        let style = previous & !(WS_EX_APPWINDOW | WS_EX_TOOLWINDOW)
            | if widget.tray.registered() {
                WS_EX_TOOLWINDOW
            } else {
                WS_EX_APPWINDOW
            };
        if style == previous {
            return;
        }
        let visible = IsWindowVisible(window) != 0;
        let minimized = IsIconic(window) != 0;
        if visible {
            ShowWindow(window, SW_HIDE);
        }
        SetWindowLongW(window, GWL_EXSTYLE, style as i32);
        SetWindowPos(
            window,
            null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        if visible && !minimized {
            ShowWindow(window, SW_SHOWNOACTIVATE);
        }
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
            fullscreen_tick(window, widget);
        } else {
            KillTimer(window, FULLSCREEN_TIMER);
            reset_fullscreen_candidate(window, widget);
            restore_after_fullscreen(window, widget);
        }
    }
}

fn reset_fullscreen_candidate(window: HWND, widget: &Widget) {
    if widget.full_candidate.take().is_some() {
        unsafe { KillTimer(window, FULLSCREEN_SETTLE_TIMER) };
    }
}

fn restore_after_fullscreen(window: HWND, widget: &Widget) {
    widget.full_override.set(false);
    if widget.full_hidden.replace(false) {
        unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
    }
}

fn foreground_sample(window: HWND) -> Option<Foreground> {
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.is_null() || foreground == window || GetAsyncKeyState(i32::from(VK_MENU)) < 0
        {
            return None;
        }
        let mut owner = 0;
        GetWindowThreadProcessId(foreground, &mut owner);
        if owner == 0 || owner == std::process::id() {
            return None;
        }
        let mut name = [0; 48];
        let len = GetClassNameW(foreground, name.as_mut_ptr(), name.len() as i32);
        if len == 0 {
            return None;
        }
        let has_class = |class: &str| {
            name[..len as usize]
                .iter()
                .copied()
                .eq(class.encode_utf16())
        };
        // The shell can take focus while the user is still choosing a window.
        if [
            "#32768",
            "#32771",
            "ForegroundStaging",
            "MultitaskingViewFrame",
            "Shell_SecondaryTrayWnd",
            "Shell_TrayWnd",
            "TaskListThumbnailWnd",
            "TaskSwitcherWnd",
            "ThumbnailDeviceHelperWnd",
            "XamlExplorerHostIslandWindow",
        ]
        .into_iter()
        .any(has_class)
        {
            return None;
        }
        let mut sample = Foreground {
            window: foreground,
            fullscreen: false,
        };
        if foreground == GetShellWindow()
            || foreground == GetDesktopWindow()
            || has_class("Progman")
            || has_class("WorkerW")
        {
            return Some(sample);
        }
        if IsWindowVisible(foreground) == 0 || IsIconic(foreground) != 0 {
            return None;
        }
        let screen = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        if MonitorFromWindow(foreground, MONITOR_DEFAULTTONEAREST) != screen
            || (IsZoomed(foreground) != 0
                && GetWindowLongW(foreground, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION)
        {
            return Some(sample);
        }
        let mut bounds = RECT::default();
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(screen, &mut monitor) == 0
            || (DwmGetWindowAttribute(
                foreground,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                (&mut bounds as *mut RECT).cast(),
                size_of::<RECT>() as u32,
            ) != 0
                && GetWindowRect(foreground, &mut bounds) == 0)
        {
            return None;
        }
        sample.fullscreen = bounds.left <= monitor.rcMonitor.left
            && bounds.top <= monitor.rcMonitor.top
            && bounds.right >= monitor.rcMonitor.right
            && bounds.bottom >= monitor.rcMonitor.bottom;
        Some(sample)
    }
}

fn fullscreen_tick(window: HWND, widget: &Widget) {
    if !widget.settings.get().fullscreen {
        return;
    }
    let Some(sample) = foreground_sample(window) else {
        reset_fullscreen_candidate(window, widget);
        return;
    };
    let would_change = if sample.fullscreen {
        !widget.full_override.get()
            && unsafe { IsWindowVisible(window) != 0 && IsIconic(window) == 0 }
    } else {
        widget.full_hidden.get() || widget.full_override.get()
    };
    if !would_change {
        reset_fullscreen_candidate(window, widget);
        return;
    }
    // Keep visibility steady until the same foreground window has settled.
    let now = Instant::now();
    let settle = Duration::from_millis(u64::from(FULLSCREEN_SETTLE_MS));
    let since = match widget.full_candidate.get() {
        Some((previous, since)) if previous == sample => since,
        _ => {
            widget.full_candidate.set(Some((sample, now)));
            now
        }
    };
    let remaining = settle.saturating_sub(now.duration_since(since));
    if !remaining.is_zero() {
        unsafe {
            SetTimer(
                window,
                FULLSCREEN_SETTLE_TIMER,
                (remaining.as_millis() as u32).max(10),
                None,
            )
        };
        return;
    }
    reset_fullscreen_candidate(window, widget);
    if sample.fullscreen {
        widget.full_hidden.set(true);
        unsafe { ShowWindow(window, SW_HIDE) };
    } else {
        restore_after_fullscreen(window, widget);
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
            t("Güncellemeler", "Updates"),
            t(
                "Bu kanalda daha yeni bir Windows sürümü bulunamadı. APK durumunu Telefon güncellemesi menüsünden görebilirsin.",
                "This channel has no newer Windows version. Check the APK under Phone update.",
            ),
        ),
        ResultState::Failed(error) => info(
            window,
            t("Güncelleme kontrolü", "Check for updates"),
            &error,
        ),
        ResultState::Ready { tag, .. } => {
            let accepted = unsafe {
                MessageBoxW(window, wide(&tf!("Telio {tag} indirildi ve doğrulandı. Şimdi yeniden başlatıp uygulayalım mı?", "Telio {tag} was downloaded and verified. Restart to install it now?")).as_ptr(),
                wide(t("Telio güncellemesi", "Telio update")).as_ptr(), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES
            };
            if accepted {
                if widget.updates.install() {
                    unsafe {
                        DestroyWindow(window);
                    }
                } else {
                    info(
                        window,
                        t("Telio güncellemesi", "Telio update"),
                        t(
                            "Güncelleme başlatılamadı. Yeniden denetleyebilirsin.",
                            "The update couldn’t start. You can check again.",
                        ),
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
            ResultState::Checking => (
                MF_STRING | MF_GRAYED,
                t("Güncelleme denetleniyor…", "Checking for updates…"),
            ),
            ResultState::Ready { .. } => (
                MF_STRING,
                t(
                    "İndirilen güncellemeyi uygula…",
                    "Install downloaded update…",
                ),
            ),
            _ => (MF_STRING, t("Güncellemeleri denetle", "Check for updates")),
        };
        AppendMenuW(
            updates_menu,
            flags,
            MENU_CHECK_UPDATE,
            wide(action).as_ptr(),
        );
        AppendMenuW(
            updates_menu,
            MF_STRING,
            MENU_UPDATE_PHONE,
            wide(t("Telefon güncellemesi…", "Phone update…")).as_ptr(),
        );
        AppendMenuW(updates_menu, MF_SEPARATOR, 0, null());
        for (channel, id, label) in [
            (
                Updates::Off,
                MENU_UPDATE_OFF,
                t("Otomatik denetim kapalı", "Automatic checks off"),
            ),
            (
                Updates::Stable,
                MENU_UPDATE_STABLE,
                t("Kararlı kanal", "Stable channel"),
            ),
            (
                Updates::Rolling,
                MENU_UPDATE_ROLLING,
                t("Rolling / deneme kanalı", "Rolling / preview channel"),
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
                wide(label).as_ptr(),
            );
        }
        if AppendMenuW(
            menu,
            MF_POPUP,
            updates_menu as usize,
            wide(t("GitHub güncellemeleri", "GitHub updates")).as_ptr(),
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
        .map_or(t("Telefon seçilmedi", "No phone selected"), |device| {
            device.name.as_str()
        });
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
            let battery = reading.data.battery.map_or_else(
                || t("Pil —", "Battery —").to_owned(),
                |level| format!("%{level}"),
            );
            let status = if stale {
                tf!(
                    "Son ölçüm {}",
                    "Last reading {}",
                    reading_age(now, reading.at)
                )
            } else {
                power_label(Some(reading.data)).into()
            };
            let estimate = view.remaining_minutes.map_or_else(String::new, |minutes| {
                format!(" · {}", charge_eta_label(minutes))
            });
            format!("Telio · {battery} · {status}{estimate}\n{name}")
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
        return t(
            "Telefon güncellemesi için eşleştirilmiş telefonunu seç.",
            "Select your paired phone to update it.",
        )
        .into();
    }
    let current = widget.snapshot(Instant::now(), false);
    if current.apk_sending {
        return t(
            "APK Bluetooth üzerinden telefona gönderiliyor.",
            "Sending the APK to your phone over Bluetooth.",
        )
        .into();
    }
    let phone = current.latest.and_then(|reading| reading.data.phone.update);
    if current.status == Status::Live && phone.is_none() {
        return t("Telefondaki bu sürüm güncelleme almayı desteklemiyor. Güncelleyiciyi içeren APK’yı bir kez elle kur.", "Install the first APK with phone updates manually to enable future updates.").into();
    }
    if current.status == Status::Live
        && let Some(phone) = phone
    {
        match phone.status {
            PhoneUpdateStatus::Receiving => return t("Telefon APK’yı alıyor.", "The phone is receiving the APK.").into(),
            PhoneUpdateStatus::Ready => return t("APK telefonda hazır. Android’deki Telio bildiriminden Güncelle’ye basabilirsin.", "The APK is ready on your phone. Tap Update in the Telio notification.").into(),
            PhoneUpdateStatus::Rejected => return t("Telefon paketi kabul etmedi. Telio sürümünü kontrol edip birkaç saniye sonra tekrar dene.", "The phone rejected the package. Check your Telio version and try again in a few seconds.").into(),
            PhoneUpdateStatus::Idle => (),
        }
    }
    if let Some(package) = widget.updates.phone(widget.settings.get().updates) {
        if current.status == Status::Live
            && phone.is_some_and(|phone| phone.installed >= package.version)
        {
            return t(
                "Telefonda bu kanalın güncel APK’sı kurulu.",
                "The latest APK from this channel is already installed.",
            )
            .into();
        }
        return tf!(
            "{} APK’sı doğrulandı. Uyumlu ve eşleştirilmiş telefon bağlandığında aktarılacak.",
            "APK {} is verified. It will be sent when a compatible paired phone connects.",
            package.tag
        );
    }
    if let Some(error) = widget.updates.phone_error() {
        return error;
    }
    t(
        "Bu kanalda indirilebilir bir Android APK’sı bulunamadı.",
        "This channel has no Android APK to download.",
    )
    .into()
}

fn request_phone_update(window: HWND, widget: &Widget) {
    let view = widget.snapshot(Instant::now(), false);
    let phone = view.latest.and_then(|reading| reading.data.phone.update);
    if widget.demo.get() || (view.status == Status::Live && phone.is_none()) {
        info(
            window,
            t("Telefon güncellemesi", "Phone update"),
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
            t("Telefon güncellemesi", "Phone update"),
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
                AppendMenuW(
                    menu,
                    MF_STRING,
                    MENU_SHOW,
                    wide(t("Widget’ı göster", "Show widget")).as_ptr(),
                );
            } else {
                AppendMenuW(
                    menu,
                    MF_STRING,
                    MENU_HIDE,
                    wide(t("Tepsiye gizle", "Hide to tray")).as_ptr(),
                );
            }
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
        }
        if devices.is_empty() {
            AppendMenuW(
                menu,
                MF_STRING | MF_GRAYED,
                0,
                wide(t("Eşleştirilmiş cihaz yok", "No paired devices")).as_ptr(),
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
        AppendMenuW(
            menu,
            MF_STRING,
            MENU_SETTINGS,
            wide(t("Bluetooth ayarları…", "Bluetooth settings…")).as_ptr(),
        );
        AppendMenuW(
            menu,
            MF_STRING,
            MENU_FILE_TRANSFER,
            wide(t("Bluetooth dosya aktarımı…", "Bluetooth file transfer…")).as_ptr(),
        );
        if active.is_some() {
            AppendMenuW(
                menu,
                MF_STRING,
                MENU_DISCONNECT,
                wide(t("Bağlantıyı kes", "Disconnect")).as_ptr(),
            );
        }
        AppendMenuW(
            menu,
            MF_STRING,
            MENU_DIAGNOSTICS,
            wide(t("Bağlantı teşhisi…", "Connection diagnostics…")).as_ptr(),
        );
        if settings.last_phone.is_some() {
            AppendMenuW(
                menu,
                MF_STRING,
                MENU_FORGET,
                wide(t("Hatırlanan telefonu unut", "Forget remembered phone")).as_ptr(),
            );
        }
        append_volume_menu(menu, &view);
        let finder = view
            .latest
            .map_or(Finder::Disabled, |reading| reading.data.phone.finder);
        if view.status == Status::Live && finder == Finder::Ringing {
            AppendMenuW(
                menu,
                MF_STRING,
                MENU_SILENCE,
                wide(t("Bulma sesini durdur", "Yes, found it")).as_ptr(),
            );
        } else {
            let flags = if view.status == Status::Live && finder == Finder::Ready {
                MF_STRING
            } else {
                MF_STRING | MF_GRAYED
            };
            AppendMenuW(
                menu,
                flags,
                MENU_FIND,
                wide(t("Telefonu çaldır", "Ring phone")).as_ptr(),
            );
        }
        AppendMenuW(
            menu,
            MF_STRING,
            MENU_ACCESSORIES,
            wide(t("Bluetooth aksesuarları…", "Bluetooth accessories…")).as_ptr(),
        );
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        let pin = if settings.pinned {
            MF_CHECKED
        } else {
            MF_UNCHECKED
        };
        AppendMenuW(
            menu,
            MF_STRING | pin,
            MENU_PIN,
            wide(t("Her zaman üstte", "Always on top")).as_ptr(),
        );
        let layout = if settings.mini {
            MF_CHECKED
        } else {
            MF_UNCHECKED
        };
        AppendMenuW(
            menu,
            MF_STRING | layout,
            MENU_LAYOUT,
            wide(t("Mini mod\tF3", "Compact mode\tF3")).as_ptr(),
        );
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
            if AppendMenuW(
                menu,
                MF_POPUP,
                mini_menu as usize,
                wide(t("Mini modda göster", "Show in compact mode")).as_ptr(),
            ) == 0
            {
                DestroyMenu(mini_menu);
            }
        }
        let limit = settings
            .limit
            .map_or_else(|| t("Kapalı", "Off").into(), |level| format!("%{level}"));
        let target = settings
            .target
            .map_or_else(|| t("Kapalı", "Off").into(), |level| format!("%{level}"));
        let key = settings
            .shortcut
            .map_or_else(|| t("Kapalı", "Off").into(), Shortcut::label);
        AppendMenuW(
            menu,
            MF_STRING,
            MENU_CUSTOM_LIMIT,
            wide(&tf!(
                "Düşük pil uyarısı ({limit})…",
                "Low battery alert ({limit})…"
            ))
            .as_ptr(),
        );
        AppendMenuW(
            menu,
            MF_STRING,
            MENU_TARGET,
            wide(&tf!("Şarj hedefi ({target})…", "Charge target ({target})…")).as_ptr(),
        );
        AppendMenuW(
            menu,
            MF_STRING,
            MENU_SHORTCUT,
            wide(&tf!("Global kısayol ({key})…", "Global shortcut ({key})…")).as_ptr(),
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
            wide(t("Tam ekranda gizle", "Hide in full screen")).as_ptr(),
        );
        AppendMenuW(
            menu,
            MF_STRING
                | if settings.start_in_tray {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                },
            MENU_START_IN_TRAY,
            wide(t("Açılışta tepside başlat", "Start in system tray")).as_ptr(),
        );
        append_update_menu(menu, widget, settings);
        let languages = CreatePopupMenu();
        if !languages.is_null() {
            for (index, language) in Language::ALL.into_iter().enumerate() {
                let checked = if language == settings.language {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                };
                AppendMenuW(
                    languages,
                    MF_STRING | checked,
                    MENU_LANGUAGE_BASE + index,
                    wide(language.label()).as_ptr(),
                );
            }
            if AppendMenuW(
                menu,
                MF_POPUP | MF_STRING,
                languages as usize,
                wide(t("Dil", "Language")).as_ptr(),
            ) == 0
            {
                DestroyMenu(languages);
            }
        }
        if tray_point.is_none() && widget.tray.registered() {
            AppendMenuW(
                menu,
                MF_STRING,
                MENU_HIDE,
                wide(t("Tepsiye gizle", "Hide to tray")).as_ptr(),
            );
        }
        AppendMenuW(
            menu,
            MF_STRING,
            MENU_EXIT,
            wide(t("Telio’dan çık", "Exit Telio")).as_ptr(),
        );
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
            MENU_FILE_TRANSFER => open_file_transfer(window),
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
                        t("Düşük pil uyarısı", "Low battery alert")
                    } else {
                        t("Şarj hedefi", "Charge target")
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
                    t("Global kısayol", "Global shortcut"),
                    t(
                        "Örnek: Ctrl+Alt+T · boş bırakmak kapatır",
                        "Example: Ctrl+Alt+T · leave blank to turn off",
                    ),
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
                            t("Global kısayol", "Global shortcut"),
                            t(
                                "Bu kısayol Windows veya başka bir uygulama tarafından kullanılıyor.",
                                "Windows or another app is using this shortcut.",
                            ),
                        ),
                        None => info(
                            window,
                            t("Global kısayol", "Global shortcut"),
                            t(
                                "Ctrl, Alt veya Win ile bir harf, rakam veya F tuşu gir.",
                                "Enter Ctrl, Alt or Win plus a letter, number or F key.",
                            ),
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
            MENU_START_IN_TRAY => {
                let mut settings = widget.settings.get();
                settings.start_in_tray = !settings.start_in_tray;
                widget.save(settings);
            }
            id if (MENU_VOLUME_BASE..MENU_VOLUME_BASE + 4).contains(&id) => {
                choose_phone_volume(window, widget, &view, id - MENU_VOLUME_BASE);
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
            MENU_DIAGNOSTICS => info(
                window,
                t("Bluetooth bağlantısı", "Bluetooth connection"),
                &diagnostic(widget, &view),
            ),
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
                                        || t("Pil bilgisi yok", "No battery reading").into(),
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
                    t("Bluetooth aksesuarları", "Bluetooth accessories"),
                    if lines.is_empty() {
                        t(
                            "Telefon bağlı bir aksesuar bildirmedi.",
                            "The phone reported no connected accessories.",
                        )
                    } else {
                        &lines
                    },
                );
            }
            MENU_UPDATE_PHONE => request_phone_update(window, widget),
            id if (MENU_LANGUAGE_BASE..MENU_LANGUAGE_BASE + Language::ALL.len()).contains(&id) => {
                let mut settings = widget.settings.get();
                settings.language = Language::ALL[id - MENU_LANGUAGE_BASE];
                settings.language.apply();
                widget.save(settings);
            }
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

fn volume_labels() -> [&'static str; 4] {
    [
        t("Medya", "Media"),
        t("Zil", "Ringtone"),
        t("Bildirim", "Notifications"),
        t("Alarm", "Alarm"),
    ]
}

fn append_volume_menu(menu: HMENU, view: &Snapshot) {
    let Some(reading) = view.latest.filter(|_| view.status == Status::Live) else {
        return;
    };
    unsafe {
        if !reading.data.phone.volume_control || view.apk_sending {
            let label = if view.apk_sending {
                t(
                    "Telefon sesi · APK aktarılıyor",
                    "Phone volume · APK transfer in progress",
                )
            } else {
                t(
                    "Telefon sesi · telefonda izin ver",
                    "Phone volume · allow on phone",
                )
            };
            AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, wide(label).as_ptr());
            return;
        }
        let submenu = CreatePopupMenu();
        if submenu.is_null() {
            return;
        }
        for (index, (name, level)) in volume_labels()
            .into_iter()
            .zip(reading.data.volumes)
            .enumerate()
        {
            let label =
                level.map_or_else(|| format!("{name}…"), |level| format!("{name} ({level}%)…"));
            AppendMenuW(
                menu,
                MF_STRING,
                MENU_VOLUME_BASE + index,
                wide(&label).as_ptr(),
            );
        }
        if AppendMenuW(
            menu,
            MF_POPUP | MF_STRING,
            submenu as usize,
            wide(t("Telefon sesi", "Phone volume")).as_ptr(),
        ) == 0
        {
            DestroyMenu(submenu);
        }
    }
}

fn choose_phone_volume(window: HWND, widget: &Widget, view: &Snapshot, stream: usize) {
    let title = volume_labels()[stream];
    let current = view
        .latest
        .and_then(|sample| sample.data.volumes[stream])
        .map_or_else(String::new, |level| level.to_string());
    let Some(value) = input::ask(
        window,
        title,
        t("Ses seviyesi (%0–100)", "Volume (0–100%)"),
        &current,
    ) else {
        return;
    };
    let Some(percent) = value
        .trim()
        .parse::<u8>()
        .ok()
        .filter(|&percent| percent <= 100)
    else {
        info(
            window,
            title,
            t(
                "0 ile 100 arasında bir sayı gir.",
                "Enter a number from 0 to 100.",
            ),
        );
        return;
    };
    if !widget.connection.set_volume(stream as u8, percent) {
        info(
            window,
            title,
            t(
                "Ses komutu gönderilemedi. Telefon bağlantısını ve ses iznini kontrol et.",
                "Could not send the volume command. Check the phone connection and volume permission.",
            ),
        );
    }
}

fn open_file_transfer(window: HWND) {
    let mut directory = [0u16; 260];
    let length =
        unsafe { GetSystemDirectoryW(directory.as_mut_ptr(), directory.len() as u32) } as usize;
    if length > 0 && length < directory.len() {
        let executable: Vec<u16> = directory[..length]
            .iter()
            .copied()
            .chain("\\fsquirt.exe".encode_utf16())
            .chain(std::iter::once(0))
            .collect();
        let result = unsafe {
            ShellExecuteW(
                window,
                w!("open"),
                executable.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            )
        };
        if result as usize > 32 {
            return;
        }
    }
    info(
        window,
        t("Bluetooth dosya aktarımı", "Bluetooth file transfer"),
        t(
            "Windows’un Bluetooth dosya aktarımı açılamadı.",
            "Windows Bluetooth File Transfer could not open.",
        ),
    );
}

fn charge_eta_label(minutes: u16) -> String {
    if minutes < 60 {
        tf!("Doluma ~{minutes} dk", "Full in ~{minutes} min")
    } else {
        tf!(
            "Doluma ~{} sa {} dk",
            "Full in ~{} hr {} min",
            minutes / 60,
            minutes % 60
        )
    }
}

fn choose_percent(window: HWND, title: &str, current: Option<u8>, max: u8) -> Option<Option<u8>> {
    let mut value = current.map_or_else(String::new, |v| v.to_string());
    let label = tf!(
        "Yüzde (1–{max}) · boş bırakmak kapatır",
        "Percent (1–{max}) · leave blank to turn off"
    );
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
            &tf!(
                "1 ile {max} arasında bir tam sayı gir.",
                "Enter a whole number from 1 to {max}."
            ),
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
        (Status::Idle, _) if widget.missing_phone.get() => t(
            "Hatırlanan telefon Windows’un eşleştirilmiş listesinde yok.",
            "The remembered phone is missing from the Windows paired devices list.",
        ),
        (Status::Idle, _) => t(
            "Henüz telefon seçilmedi. Windows Bluetooth ayarlarından eşleştir, ardından Telio menüsünden seç.",
            "Pair your phone in Windows Bluetooth settings, then select it in Telio.",
        ),
        (Status::Live, _) => t(
            "Eşleştirme ve Bluetooth bağlantısı tamam. Android’den veri geliyor.",
            "The phone is paired and connected. Telio is receiving Android readings.",
        ),
        (Status::Waiting, _) | (_, Some(Failure::Data)) => t(
            "Bluetooth bağlantısı kuruldu. Android’den geçerli Telio verisi bekleniyor.",
            "Bluetooth connected. Waiting for Telio readings from Android.",
        ),
        (_, Some(Failure::Adapter(_))) => t(
            "Windows Bluetooth altyapısı başlatılamadı. Adaptörü kontrol et.",
            "Windows Bluetooth couldn’t start. Check the adapter.",
        ),
        (_, Some(Failure::Connection(_))) => t(
            "Telefon eşleşmiş. Bluetooth bağlantısı kurulamadı. Telefonda Telio paylaşımının açık olduğunu kontrol et.",
            "The phone is paired. Check that sharing is turned on in Telio on your phone.",
        ),
        (_, Some(Failure::Disconnected)) => t(
            "Bluetooth bağlantısı kesildi. Telio yeniden deniyor.",
            "Bluetooth disconnected. Telio is trying again.",
        ),
        _ => t(
            "Telefon eşleşmiş. Bluetooth bağlantısı kuruluyor.",
            "The phone is paired. Connecting over Bluetooth.",
        ),
    };
    match view.failure {
        Some(Failure::Adapter(Some(code)) | Failure::Connection(Some(code))) => {
            tf!(
                "{phase}\n\nWindows hata kodu: {code}",
                "{phase}\n\nWindows error code: {code}"
            )
        }
        _ => phase.into(),
    }
}

fn status_label(status: Status) -> &'static str {
    match status {
        Status::Idle => t("Çevrimdışı", "Offline"),
        Status::Connecting => t("Bağlanıyor", "Connecting"),
        Status::Waiting => t("Veri bekleniyor", "Waiting for readings"),
        Status::Live => t("Bağlı", "Connected"),
        Status::Retrying => t("Yeniden deniyor", "Retrying"),
    }
}

fn power_label(data: Option<Telemetry>) -> &'static str {
    match data.and_then(|reading| reading.power) {
        Some(Power::Unplugged) => t("Pille çalışıyor", "On battery"),
        Some(Power::Charging) => t("Şarj oluyor", "Charging"),
        Some(Power::Full) => t("Pil dolu", "Fully charged"),
        Some(Power::Plugged) => t("Güce bağlı", "Plugged in"),
        None => t("Pil bilgisi bekleniyor", "Waiting for battery status"),
    }
}

fn reading_age(now: Instant, at: Instant) -> String {
    match now.duration_since(at).as_secs() {
        0..=5 => t("az önce", "just now").to_owned(),
        seconds @ 6..=59 => tf!("{seconds} sn önce", "{seconds}s ago"),
        seconds @ 60..=3599 => tf!("{} dk önce", "{}m ago", seconds / 60),
        seconds => tf!("{} sa önce", "{}h ago", seconds / 3600),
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
