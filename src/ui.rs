mod paint;
mod settings;
mod tray;

use crate::battery::{LIMITS, Reading, Sample};
use crate::bluetooth::{Connection, Device, Snapshot, Status, paired_devices};
use crate::protocol::{BatteryDetails, Power, Ringer, Source, Telemetry};
use settings::Settings;
use std::cell::Cell;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tray::Tray;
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
const HEIGHT: i32 = 532;
const MINI_WIDTH: i32 = 352;
const MINI_HEIGHT: i32 = 54;
const LINK_CHANGED: u32 = WM_APP + 1;
const TRAY_EVENT: u32 = WM_APP + 2;
const AGE_TIMER: usize = 1;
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
const MENU_LIMIT_BASE: usize = 10;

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
            (Self::Devices, false) => Some([224, 479, 360, 515]),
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
            TRAY_EVENT => match (lparam & 0xffff) as u32 {
                NIN_SELECT | NIN_KEYSELECT | NIN_BALLOONUSERCLICK | WM_LBUTTONUP => show(window),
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
                DestroyWindow(window);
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

fn sync(window: HWND, widget: &Widget) {
    let now = Instant::now();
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
    if widget.tray.registered()
        && let Some(level) = widget.connection.take_alert()
    {
        widget.tray.low_battery(window, name, level);
    }
    if unsafe { IsWindowVisible(window) != 0 && IsIconic(window) == 0 } {
        redraw(window);
    }
}

fn show_menu(window: HWND, widget: &Widget, tray_point: Option<POINT>) {
    let devices = paired_devices();
    let active = widget.connection.snapshot(Instant::now(), false).device;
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
        let battery_menu = CreatePopupMenu();
        if !battery_menu.is_null() {
            for (index, limit) in LIMITS.into_iter().enumerate() {
                let label = limit.map_or_else(|| "Kapalı".to_owned(), |level| format!("%{level}"));
                let flags = if limit == settings.limit {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                };
                AppendMenuW(
                    battery_menu,
                    MF_STRING | flags,
                    MENU_LIMIT_BASE + index,
                    wide(&label).as_ptr(),
                );
            }
            if AppendMenuW(
                menu,
                MF_POPUP | MF_STRING,
                battery_menu as usize,
                w!("Düşük pil uyarısı"),
            ) == 0
            {
                DestroyMenu(battery_menu);
            }
        }
        if tray_point.is_some() {
            AppendMenuW(menu, MF_STRING, MENU_EXIT, w!("Telio’yu kapat"));
        } else if widget.tray.registered() {
            AppendMenuW(menu, MF_STRING, MENU_HIDE, w!("Tepsiye gizle"));
        }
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
                    show(window);
                }
                activate(window, widget, Action::Layout);
            }
            MENU_SHOW => show(window),
            MENU_HIDE if widget.tray.registered() => {
                ShowWindow(window, SW_HIDE);
            }
            MENU_EXIT => {
                DestroyWindow(window);
                return;
            }
            id if (MENU_LIMIT_BASE..MENU_LIMIT_BASE + LIMITS.len()).contains(&id) => {
                let mut settings = settings;
                let limit = LIMITS[id - MENU_LIMIT_BASE];
                if limit != settings.limit {
                    settings.limit = limit;
                    widget.save(settings);
                    widget.connection.set_alert_limit(limit);
                }
            }
            id if id >= DEVICE_MENU_BASE => {
                if let Some(device) = devices.get(id - DEVICE_MENU_BASE) {
                    widget.demo.set(false);
                    widget.connection.select(Some(device.clone()));
                }
            }
            _ => (),
        }
        sync(window, widget);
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
