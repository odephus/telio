use super::language::{is_english, t, tf};
use super::settings::MiniLine;
use super::{
    Action, Widget, charge_eta_label, power_label, reading_age, scale, status_label, volume_labels,
    wide,
};
use crate::battery::{Event, HISTORY_WINDOW, Sample};
use crate::bluetooth::Status;
use crate::protocol::{PhoneInfo, Power, Ringer, Source, Telemetry};
use std::ptr::null_mut;
use std::time::Instant;
use windows_sys::Win32::Foundation::{COLORREF, HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows_sys::core::w;

const BACK: COLORREF = rgb(12, 17, 27);
const SURFACE: COLORREF = rgb(20, 29, 44);
const BATTERY: COLORREF = rgb(19, 35, 44);
const EDGE: COLORREF = rgb(41, 54, 73);
const TRACK: COLORREF = rgb(45, 60, 80);
const TEXT: COLORREF = rgb(237, 243, 252);
const MUTED: COLORREF = rgb(159, 176, 200);
const MINT: COLORREF = rgb(128, 234, 198);
const BLUE: COLORREF = rgb(160, 178, 255);
const GOLD: COLORREF = rgb(255, 191, 122);
const GREEN_DARK: COLORREF = rgb(29, 59, 56);
const INK: COLORREF = rgb(12, 25, 29);

#[derive(Clone, Copy)]
enum Font {
    Small,
    Normal,
    Strong,
    Title,
    Battery,
}

pub(super) fn draw(window: HWND, target: HDC, widget: &Widget) {
    unsafe {
        let mut client = RECT::default();
        GetClientRect(window, &mut client);
        let buffer = CreateCompatibleDC(target);
        let bitmap = CreateCompatibleBitmap(target, client.right, client.bottom);
        if buffer.is_null() || bitmap.is_null() {
            render(&Canvas::new(target, widget.dpi.get()), widget, &client);
        } else {
            let previous = SelectObject(buffer, bitmap);
            render(&Canvas::new(buffer, widget.dpi.get()), widget, &client);
            BitBlt(
                target,
                0,
                0,
                client.right,
                client.bottom,
                buffer,
                0,
                0,
                SRCCOPY,
            );
            SelectObject(buffer, previous);
        }
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        if !buffer.is_null() {
            DeleteDC(buffer);
        }
    }
}

fn render(canvas: &Canvas, widget: &Widget, client: &RECT) {
    canvas.fill(client, BACK);
    let now = Instant::now();
    let settings = widget.settings.get();
    let view = widget.snapshot(now, !settings.mini);
    let status = view.status;
    let demo = widget.demo.get();
    let data = view.latest.map(|reading| reading.data);
    let indicator = match status {
        Status::Live if demo => BLUE,
        Status::Live => MINT,
        Status::Idle => MUTED,
        _ => GOLD,
    };
    let stale = status != Status::Live && view.latest.is_some();
    let badge = if demo { "Demo" } else { status_label(status) };
    let level = data.and_then(|value| value.battery);
    let battery_color = match level {
        Some(_) if stale => MUTED,
        Some(level) if level <= settings.limit.unwrap_or(20) => GOLD,
        Some(_) => MINT,
        None => MUTED,
    };
    let age = view.latest.map(|reading| reading_age(now, reading.at));
    let ringer = ringer_label(data);
    if settings.mini {
        let text = match (status, age.as_ref()) {
            (Status::Live, _) => {
                let prefix = if demo { "Demo" } else { mini_power(data) };
                format!("{prefix} · {}", mini_detail(settings.mini_line, data))
            }
            (_, Some(age)) => tf!("Son ölçüm {age}", "Last reading {age}"),
            (Status::Idle, None) => t("Telefon seçilmedi", "No phone selected").into(),
            _ => badge.into(),
        };
        draw_mini(canvas, widget, level, battery_color, indicator, &text);
        return;
    }

    let phone = view
        .device
        .as_ref()
        .map_or(t("Telefon seçilmedi", "No phone selected"), |device| {
            device.name.as_str()
        });
    let footer = if demo {
        t("Örnek telefon verileri", "Sample phone data").into()
    } else if let Some(age) = age {
        tf!("Son ölçüm {age}", "Last reading {age}")
    } else {
        match status {
            Status::Idle if widget.missing_phone.get() => t(
                "Hatırlanan telefon eşleşmiş görünmüyor.",
                "Pair your remembered phone again.",
            ),
            Status::Idle => t("Eşleştirilmiş telefonunu seç.", "Choose your paired phone."),
            Status::Connecting => t(
                "Bluetooth bağlantısı kuruluyor…",
                "Connecting over Bluetooth…",
            ),
            Status::Waiting => t(
                "Telefon verileri bekleniyor…",
                "Waiting for phone readings…",
            ),
            Status::Retrying => t(
                "Ayrıntı için bağlantı teşhisini aç.",
                "Open diagnostics for details.",
            ),
            Status::Live => t("Bluetooth üzerinden güncel", "Up to date over Bluetooth"),
        }
        .into()
    };

    draw_logo(canvas, 20, 19);
    canvas.text([64, 16, 213, 41], "Telio", Font::Title, TEXT, DT_LEFT);
    canvas.text([65, 40, 213, 56], phone, Font::Small, MUTED, DT_LEFT);
    draw_controls(canvas, widget);

    canvas.round([20, 72, 360, 189], 15, BATTERY, Some(EDGE));
    canvas.text(
        [35, 84, 155, 104],
        t("Pil durumu", "Battery status"),
        Font::Strong,
        TEXT,
        DT_LEFT,
    );
    canvas.round([218, 83, 345, 108], 12, SURFACE, None);
    canvas.round([228, 93, 234, 99], 6, indicator, None);
    canvas.text([241, 84, 340, 107], badge, Font::Small, indicator, DT_LEFT);
    canvas.text(
        [33, 101, 215, 156],
        &percent(level),
        Font::Battery,
        battery_color,
        DT_LEFT,
    );
    let power = power_label(data);
    let source = data
        .and_then(|value| value.details.source)
        .and_then(source_label);
    let charging = match source {
        Some(source) => format!("{power} · {source}"),
        None => power.into(),
    };
    canvas.text([36, 152, 246, 174], &charging, Font::Small, MUTED, DT_LEFT);
    if let Some(reading) = data {
        let saving = if reading.saver {
            t("Pil tasarrufu açık", "Battery saver on")
        } else {
            t("Pil tasarrufu kapalı", "Battery saver off")
        };
        canvas.text(
            [36, 171, 246, 185],
            saving,
            Font::Small,
            if reading.saver { GOLD } else { MUTED },
            DT_LEFT,
        );
    }
    let temperature = data
        .and_then(|reading| reading.details.temperature)
        .map_or_else(
            || t("Pil sıcaklığı —", "Battery temp. —").to_owned(),
            |value| {
                format!(
                    "{}  {}",
                    t("Pil sıcaklığı", "Battery temp."),
                    temperature_text(value)
                )
            },
        );
    canvas.text(
        [206, 152, 342, 174],
        &temperature,
        Font::Small,
        MUTED,
        DT_RIGHT,
    );
    canvas.round([256, 121, 337, 150], 8, BATTERY, Some(TRACK));
    canvas.round([338, 130, 342, 141], 4, TRACK, None);
    if let Some(level) = level {
        let right = 261 + (71 * i32::from(level) / 100);
        if right > 261 {
            canvas.round([261, 125, right, 146], 5, battery_color, None);
        }
    }

    canvas.text(
        [20, 201, 180, 226],
        t("Ses durumu", "Sound status"),
        Font::Strong,
        TEXT,
        DT_LEFT,
    );
    canvas.round([258, 201, 360, 226], 12, SURFACE, Some(EDGE));
    canvas.text(
        [262, 201, 356, 226],
        ringer,
        Font::Small,
        if data.is_some() { BLUE } else { MUTED },
        DT_CENTER,
    );
    if view.status == Status::Live
        && data.is_some_and(|reading| reading.power == Some(Power::Charging))
    {
        let estimate = view.remaining_minutes.map_or_else(
            || t("Süre hesaplanıyor…", "Estimating time…").into(),
            charge_eta_label,
        );
        canvas.text([197, 170, 343, 185], &estimate, Font::Small, MINT, DT_RIGHT);
    }

    let volumes = data.map_or([None; 4], |value| value.volumes);
    for (index, (label, level)) in volume_labels().into_iter().zip(volumes).enumerate() {
        let x = [20, 195][index % 2];
        let y = [234, 297][index / 2];
        canvas.round([x, y, x + 165, y + 55], 11, SURFACE, Some(EDGE));
        canvas.text(
            [x + 12, y + 8, x + 112, y + 29],
            label,
            Font::Normal,
            MUTED,
            DT_LEFT,
        );
        canvas.text(
            [x + 111, y + 8, x + 153, y + 29],
            &percent(level),
            Font::Strong,
            TEXT,
            DT_RIGHT,
        );
        canvas.round([x + 12, y + 36, x + 153, y + 42], 6, TRACK, None);
        if let Some(value) = level.filter(|&p| p != 0) {
            let length = (141 * i32::from(value) / 100).max(2);
            canvas.round([x + 12, y + 36, x + 12 + length, y + 42], 6, BLUE, None);
        }
    }
    let dnd = match data.and_then(|value| value.dnd) {
        Some(true) => t("Rahatsız Etmeyin açık", "Do Not Disturb on"),
        Some(false) => t("Rahatsız Etmeyin kapalı", "Do Not Disturb off"),
        None => t("Rahatsız Etmeyin · —", "Do Not Disturb · —"),
    };
    canvas.text([21, 353, 360, 376], dnd, Font::Small, MUTED, DT_LEFT);
    draw_phone(
        canvas,
        data.map_or_else(PhoneInfo::default, |reading| reading.phone),
    );
    draw_history(canvas, &view.graph, now, widget.graph_hover.get());
    canvas.round([21, 569, 28, 576], 7, indicator, None);
    if let Some(summary) = view.summary {
        let minutes = summary.elapsed.as_secs() / 60;
        let duration = if minutes < 1 {
            t("<1 dk", "<1 min").into()
        } else if minutes < 60 {
            tf!("{minutes} dk", "{minutes} min")
        } else {
            tf!("{} sa {} dk", "{} hr {} min", minutes / 60, minutes % 60)
        };
        let qualifier = if summary.partial {
            t("gözlenen", "observed")
        } else {
            t("şarj", "charge")
        };
        canvas.text([35, 562, 213, 581], &footer, Font::Small, MUTED, DT_LEFT);
        canvas.text(
            [35, 580, 218, 599],
            &tf!(
                "{duration} {qualifier} · %{} → %{}",
                "{duration} {qualifier} · {}% → {}%",
                summary.start,
                summary.end
            ),
            Font::Small,
            MINT,
            DT_LEFT,
        );
    } else {
        canvas.wrapped_text([35, 559, 210, 595], &footer, MUTED);
    }

    let button = if widget.hover.get() == Some(Action::Devices) {
        rgb(168, 255, 224)
    } else {
        MINT
    };
    canvas.round(Action::Devices.bounds(false).unwrap(), 10, button, None);
    canvas.text(
        [237, 560, 337, 596],
        if view.device.is_some() && !demo {
            t("Cihazlar", "Devices")
        } else {
            t("Telefon seç", "Pick phone")
        },
        Font::Strong,
        INK,
        DT_LEFT,
    );
    canvas.line(&[(338, 576), (343, 581), (348, 576)], INK);
}

fn draw_phone(canvas: &Canvas, phone: PhoneInfo) {
    canvas.round([20, 380, 360, 455], 12, SURFACE, Some(EDGE));
    canvas.text(
        [33, 386, 207, 405],
        t("Telefon durumu", "Phone status"),
        Font::Strong,
        TEXT,
        DT_LEFT,
    );
    canvas.text(
        [215, 386, 347, 405],
        network_label(phone),
        Font::Small,
        BLUE,
        DT_RIGHT,
    );
    canvas.text(
        [33, 408, 347, 426],
        &format!("{}  ·  {}", screen_label(phone), route_label(phone)),
        Font::Small,
        MUTED,
        DT_LEFT,
    );
    let items = phone
        .accessories
        .iter()
        .filter(|entry| !entry.name().is_empty())
        .take(2)
        .map(|entry| format!("{} {}", entry.name(), percent(entry.level)))
        .collect::<Vec<_>>()
        .join("  ·  ");
    let row = if items.is_empty() {
        if phone.headphones {
            t(
                "Bluetooth ses cihazı bağlı",
                "Bluetooth audio device connected",
            )
        } else {
            t("Bluetooth aksesuarı · —", "Bluetooth accessories · —")
        }
    } else {
        &items
    };
    canvas.text([33, 429, 347, 448], row, Font::Small, MINT, DT_LEFT);
}

fn screen_label(phone: PhoneInfo) -> &'static str {
    match phone.screen {
        Some(true) => t("Ekran açık", "Screen on"),
        Some(false) => t("Ekran kapalı", "Screen off"),
        None => t("Ekran · —", "Screen · —"),
    }
}

fn network_label(phone: PhoneInfo) -> &'static str {
    match phone.network {
        1 => t("Ağ kapalı", "Network off"),
        2 => "Wi-Fi",
        3 => t("Mobil veri", "Mobile data"),
        4 => "Ethernet",
        5 => t("Diğer ağ", "Other network"),
        _ => t("Ağ · —", "Network · —"),
    }
}

fn route_label(phone: PhoneInfo) -> &'static str {
    match phone.route {
        1 => t("Hoparlör", "Speaker"),
        2 => t("Bluetooth ses", "Bluetooth audio"),
        3 => t("Kablolu ses", "Wired audio"),
        4 => t("Diğer ses çıkışı", "Other audio output"),
        _ if phone.headphones => t("Bluetooth bağlı", "Bluetooth connected"),
        _ => t("Ses çıkışı · —", "Audio output · —"),
    }
}

fn mini_detail(line: MiniLine, data: Option<Telemetry>) -> String {
    let phone = data.map_or_else(PhoneInfo::default, |reading| reading.phone);
    match line {
        MiniLine::Ringer => ringer_label(data).into(),
        MiniLine::Temperature => data
            .and_then(|value| value.details.temperature)
            .map_or_else(
                || t("Sıcaklık · —", "Temperature · —").into(),
                temperature_text,
            ),
        MiniLine::Source => data
            .and_then(|value| value.details.source)
            .map_or(t("Kaynak · —", "Source · —"), |source| match source {
                Source::Battery => t("Pil", "Battery"),
                Source::External => t("Harici güç", "External power"),
                other => source_label(other).unwrap_or(t("Kaynak · —", "Source · —")),
            })
            .into(),
        MiniLine::Screen => screen_label(phone).into(),
        MiniLine::Network => network_label(phone).into(),
        MiniLine::Audio => route_label(phone).into(),
    }
}

fn draw_logo(canvas: &Canvas, x: i32, y: i32) {
    canvas.round([x, y, x + 34, y + 34], 10, GREEN_DARK, None);
    let points =
        [(19, 6), (9, 19), (16, 19), (15, 28), (26, 14), (19, 14)].map(|(a, b)| (x + a, y + b));
    canvas.polygon(&points, MINT);
}

fn draw_mini(
    canvas: &Canvas,
    widget: &Widget,
    level: Option<u8>,
    battery_color: COLORREF,
    indicator: COLORREF,
    text: &str,
) {
    draw_logo(canvas, 11, 10);
    canvas.text(
        [54, 10, 111, 44],
        &percent(level),
        Font::Title,
        battery_color,
        DT_LEFT,
    );
    canvas.round([114, 24, 120, 30], 6, indicator, None);
    canvas.text([127, 10, 263, 44], text, Font::Small, TEXT, DT_LEFT);
    let layout = Action::Layout.bounds(true).unwrap();
    let menu = Action::Devices.bounds(true).unwrap();
    for (action, bounds) in [(Action::Layout, layout), (Action::Devices, menu)] {
        if widget.hover.get() == Some(action) {
            canvas.round(bounds, 9, SURFACE, None);
        }
    }
    canvas.line(
        &[(279, 32), (279, 21), (290, 21), (290, 32), (279, 32)],
        MUTED,
    );
    canvas.line(&[(279, 25), (290, 25)], MUTED);
    for x in [315, 321, 327] {
        canvas.round([x, 26, x + 3, 29], 3, MUTED, None);
    }
}

fn draw_history(canvas: &Canvas, graph: &[Sample], now: Instant, cursor: Option<i32>) {
    canvas.round([20, 463, 360, 548], 12, SURFACE, Some(EDGE));
    canvas.text(
        [33, 470, 146, 493],
        t("Son 1 saat", "Last hour"),
        Font::Strong,
        TEXT,
        DT_LEFT,
    );
    let [first, .., last] = graph else {
        let message = if graph.is_empty() {
            t(
                "Ölçümler geldikçe grafik oluşur.",
                "The graph fills in as readings arrive.",
            )
        } else {
            t("İlk pil ölçümü alındı.", "First battery reading received.")
        };
        canvas.text([33, 501, 346, 533], message, Font::Small, MUTED, DT_LEFT);
        return;
    };
    let change = i16::from(last.level) - i16::from(first.level);
    let seconds = last.at.duration_since(first.at).as_secs();
    let duration = if seconds < 60 {
        tf!("{seconds} sn", "{seconds}s")
    } else {
        tf!("{} dk", "{} min", seconds / 60)
    };
    let summary = if change == 0 {
        tf!("Sabit · {duration}", "Steady · {duration}")
    } else {
        tf!(
            "{change:+} puan · {duration}",
            "{change:+} points · {duration}"
        )
    };
    canvas.text(
        [151, 470, 347, 493],
        &summary,
        Font::Small,
        if change < 0 { BLUE } else { MINT },
        DT_RIGHT,
    );
    for y in [499, 514, 529] {
        canvas.line(&[(34, y), (346, y)], EDGE);
    }
    let minimum = i32::from(graph.iter().map(|point| point.level).min().unwrap());
    let maximum = i32::from(graph.iter().map(|point| point.level).max().unwrap());
    let low = (minimum - 3).max(0);
    let high = (maximum + 3).max(low + 6).min(100);
    let low = low.min(high - 6);
    let mut path = Vec::with_capacity(graph.len());
    let mut nearest: Option<(Sample, i32, i32)> = None;
    for sample in graph {
        if sample.starts_segment {
            draw_segment(canvas, &path);
            path.clear();
        }
        let age = now
            .duration_since(sample.at)
            .as_secs()
            .min(HISTORY_WINDOW.as_secs());
        let x = 345 - (310 * age / HISTORY_WINDOW.as_secs()) as i32;
        let y = 529 - ((i32::from(sample.level) - low) * 30 / (high - low));
        path.push((x, y));
        if let Some(event) = sample.event {
            let color = match event {
                Event::Plugged => MINT,
                Event::Unplugged => BLUE,
                Event::Disconnected => GOLD,
            };
            canvas.round([x - 3, y - 3, x + 3, y + 3], 6, color, None);
        }
        if let Some(cursor) = cursor
            && nearest
                .is_none_or(|(_, nearest_x, _)| (x - cursor).abs() < (nearest_x - cursor).abs())
        {
            nearest = Some((*sample, x, y));
        }
    }
    draw_segment(canvas, &path);
    if let Some(&(x, y)) = path.last() {
        canvas.round([x - 3, y - 3, x + 3, y + 3], 6, MINT, None);
    }
    canvas.text(
        [34, 531, 120, 546],
        t("60 dk önce", "60 min ago"),
        Font::Small,
        MUTED,
        DT_LEFT,
    );
    canvas.text(
        [260, 531, 345, 546],
        t("Şimdi", "Now"),
        Font::Small,
        MUTED,
        DT_RIGHT,
    );
    if let Some((sample, x, y)) = nearest {
        canvas.line(&[(x, 497), (x, 532)], BLUE);
        canvas.round([x - 3, y - 3, x + 3, y + 3], 6, TEXT, None);
        let label = match sample.event {
            Some(Event::Plugged) => t(" · Şarja takıldı", " · Plugged in"),
            Some(Event::Unplugged) => t(" · Şarjdan çıkarıldı", " · Unplugged"),
            Some(Event::Disconnected) => t(" · Bağlantı koptu", " · Disconnected"),
            None => "",
        };
        let left = (x - 82).clamp(28, 158);
        canvas.round([left, 480, left + 192, 501], 7, BACK, Some(EDGE));
        canvas.text(
            [left + 7, 480, left + 185, 501],
            &tf!(
                "{}  ·  %{}{label}",
                "{}  ·  {}%{label}",
                local_time(now, sample.at),
                sample.level
            ),
            Font::Small,
            TEXT,
            DT_LEFT,
        );
    }
}

fn local_time(now: Instant, at: Instant) -> String {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::{
        SystemInformation::GetSystemTimeAsFileTime,
        Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
    };
    unsafe {
        let mut file = FILETIME::default();
        GetSystemTimeAsFileTime(&mut file);
        let ticks = (u64::from(file.dwHighDateTime) << 32) | u64::from(file.dwLowDateTime);
        let ticks = ticks.saturating_sub(now.duration_since(at).as_secs() * 10_000_000);
        let file = FILETIME {
            dwLowDateTime: ticks as u32,
            dwHighDateTime: (ticks >> 32) as u32,
        };
        let mut utc = SYSTEMTIME::default();
        let mut local = SYSTEMTIME::default();
        if FileTimeToSystemTime(&file, &mut utc) != 0
            && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) != 0
        {
            return format!("{:02}:{:02}", local.wHour, local.wMinute);
        }
    }
    "—".into()
}

fn draw_segment(canvas: &Canvas, path: &[(i32, i32)]) {
    match path {
        [(x, y)] => canvas.round([x - 2, y - 2, x + 2, y + 2], 4, MINT, None),
        [_, _, ..] => canvas.line(path, MINT),
        [] => (),
    }
}

fn ringer_label(data: Option<Telemetry>) -> &'static str {
    match data.and_then(|value| value.ringer) {
        Some(Ringer::Silent) => t("Sessiz", "Silent"),
        Some(Ringer::Vibrate) => t("Titreşim", "Vibrate"),
        Some(Ringer::Audible) => t("Sesli", "Ring"),
        None => "—",
    }
}

fn source_label(source: Source) -> Option<&'static str> {
    match source {
        Source::Battery | Source::External => None,
        Source::Mains => Some(t("Adaptör", "Adapter")),
        Source::Usb => Some("USB"),
        Source::Wireless => Some(t("Kablosuz", "Wireless")),
        Source::Dock => Some(t("İstasyon", "Dock")),
    }
}

fn mini_power(data: Option<Telemetry>) -> &'static str {
    if let Some(data) = data {
        match data.power {
            Some(Power::Unplugged) => t("Pilde", "On battery"),
            Some(Power::Charging) => t("Şarjda", "Charging"),
            Some(Power::Full) => t("Pil dolu", "Fully charged"),
            Some(Power::Plugged) => t("Güce bağlı", "Plugged in"),
            None => t("Bağlı", "Connected"),
        }
    } else {
        t("Bekliyor", "Waiting")
    }
}

fn draw_controls(canvas: &Canvas, widget: &Widget) {
    let hover = widget.hover.get();
    let pinned = widget.settings.get().pinned;
    for action in [Action::Layout, Action::Pin, Action::Minimize, Action::Close] {
        if hover == Some(action) || (action == Action::Pin && pinned) {
            let fill = match action {
                Action::Close => rgb(88, 43, 55),
                Action::Pin if pinned => GREEN_DARK,
                _ => SURFACE,
            };
            canvas.round(action.bounds(false).unwrap(), 9, fill, None);
        }
    }
    canvas.line(
        &[(230, 28), (244, 28), (244, 38), (230, 38), (230, 28)],
        MUTED,
    );
    canvas.line(&[(230, 31), (244, 31)], MUTED);
    let pin_color = if pinned { MINT } else { MUTED };
    canvas.line(&[(267, 26), (277, 26)], pin_color);
    canvas.line(
        &[
            (269, 26),
            (269, 31),
            (266, 35),
            (278, 35),
            (275, 31),
            (275, 26),
        ],
        pin_color,
    );
    canvas.line(&[(272, 35), (272, 42)], pin_color);
    canvas.line(&[(300, 35), (311, 35)], MUTED);
    canvas.line(&[(334, 28), (345, 39)], MUTED);
    canvas.line(&[(345, 28), (334, 39)], MUTED);
}

fn percent(value: Option<u8>) -> String {
    value.map_or_else(|| "—".to_owned(), |level| format!("{level}%"))
}

fn temperature_text(tenths: i16) -> String {
    let text = format!("{:.1} °C", f32::from(tenths) / 10.0);
    if is_english() {
        text
    } else {
        text.replace('.', ",")
    }
}

struct Canvas {
    dc: HDC,
    dpi: u32,
    fonts: [HFONT; 5],
}

impl Canvas {
    fn new(dc: HDC, dpi: u32) -> Self {
        let fonts =
            [(12, 400), (14, 400), (14, 600), (22, 700), (43, 600)].map(|(size, weight)| unsafe {
                CreateFontW(
                    -scale(size, dpi),
                    0,
                    0,
                    0,
                    weight,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET.into(),
                    0,
                    0,
                    CLEARTYPE_QUALITY.into(),
                    0,
                    w!("Segoe UI"),
                )
            });
        Self { dc, dpi, fonts }
    }

    fn rect(&self, bounds: [i32; 4]) -> RECT {
        let [left, top, right, bottom] = bounds.map(|v| scale(v, self.dpi));
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    fn fill(&self, bounds: &RECT, fill: COLORREF) {
        unsafe {
            let brush = CreateSolidBrush(fill);
            FillRect(self.dc, bounds, brush);
            DeleteObject(brush);
        }
    }

    fn round(&self, bounds: [i32; 4], radius: i32, fill: COLORREF, border: Option<COLORREF>) {
        let r = self.rect(bounds);
        let arc = scale(
            radius.min(bounds[2] - bounds[0]).min(bounds[3] - bounds[1]),
            self.dpi,
        );
        unsafe {
            let brush = CreateSolidBrush(fill);
            let pen = border.map_or_else(
                || GetStockObject(NULL_PEN),
                |color| CreatePen(PS_SOLID, scale(1, self.dpi), color),
            );
            let old_brush = SelectObject(self.dc, brush);
            let old_pen = SelectObject(self.dc, pen);
            RoundRect(self.dc, r.left, r.top, r.right, r.bottom, arc, arc);
            SelectObject(self.dc, old_pen);
            SelectObject(self.dc, old_brush);
            DeleteObject(brush);
            if border.is_some() {
                DeleteObject(pen);
            }
        }
    }

    fn polygon(&self, points: &[(i32, i32)], color: COLORREF) {
        let points: Vec<POINT> = points
            .iter()
            .map(|&(x, y)| POINT {
                x: scale(x, self.dpi),
                y: scale(y, self.dpi),
            })
            .collect();
        unsafe {
            let brush = CreateSolidBrush(color);
            let old_brush = SelectObject(self.dc, brush);
            let old_pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
            Polygon(self.dc, points.as_ptr(), points.len() as i32);
            SelectObject(self.dc, old_pen);
            SelectObject(self.dc, old_brush);
            DeleteObject(brush);
        }
    }

    fn line(&self, points: &[(i32, i32)], color: COLORREF) {
        let Some((&(x, y), rest)) = points.split_first() else {
            return;
        };
        unsafe {
            let pen = CreatePen(PS_SOLID, scale(1, self.dpi), color);
            let old = SelectObject(self.dc, pen);
            MoveToEx(self.dc, scale(x, self.dpi), scale(y, self.dpi), null_mut());
            for &(x, y) in rest {
                LineTo(self.dc, scale(x, self.dpi), scale(y, self.dpi));
            }
            SelectObject(self.dc, old);
            DeleteObject(pen);
        }
    }

    fn text(
        &self,
        bounds: [i32; 4],
        text: &str,
        font: Font,
        color: COLORREF,
        alignment: DRAW_TEXT_FORMAT,
    ) {
        self.draw_text(
            bounds,
            text,
            font,
            color,
            alignment | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
        );
    }

    fn wrapped_text(&self, bounds: [i32; 4], text: &str, color: COLORREF) {
        let mut layout = self.rect(bounds);
        let text_wide = wide(text);
        let height = unsafe {
            let old = SelectObject(self.dc, self.fonts[Font::Small as usize]);
            let height = DrawTextW(
                self.dc,
                text_wide.as_ptr(),
                -1,
                &mut layout,
                DT_WORDBREAK | DT_NOPREFIX | DT_CALCRECT,
            );
            SelectObject(self.dc, old);
            height
        };
        let [left, top, right, bottom] = bounds;
        let top = top + ((bottom - top - height * 96 / self.dpi as i32) / 2).max(0);
        self.draw_text(
            [left, top, right, bottom],
            text,
            Font::Small,
            color,
            DT_WORDBREAK,
        );
    }

    fn draw_text(
        &self,
        bounds: [i32; 4],
        text: &str,
        font: Font,
        color: COLORREF,
        flags: DRAW_TEXT_FORMAT,
    ) {
        let mut rect = self.rect(bounds);
        unsafe {
            let old = SelectObject(self.dc, self.fonts[font as usize]);
            SetBkMode(self.dc, TRANSPARENT as i32);
            SetTextColor(self.dc, color);
            DrawTextW(
                self.dc,
                wide(text).as_ptr(),
                -1,
                &mut rect,
                flags | DT_NOPREFIX,
            );
            SelectObject(self.dc, old);
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        for font in self.fonts {
            if !font.is_null() {
                unsafe {
                    DeleteObject(font);
                }
            }
        }
    }
}

const fn rgb(red: u8, green: u8, blue: u8) -> COLORREF {
    red as u32 | (green as u32) << 8 | (blue as u32) << 16
}
