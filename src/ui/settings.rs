use super::language::Language;
use super::language::t;
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, VK_F1,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum MiniLine {
    Ringer,
    Temperature,
    Source,
    Screen,
    Network,
    Audio,
}

impl MiniLine {
    pub const ALL: [Self; 6] = [
        Self::Ringer,
        Self::Temperature,
        Self::Source,
        Self::Screen,
        Self::Network,
        Self::Audio,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Ringer => t("Zil modu", "Ringer mode"),
            Self::Temperature => t("Pil sıcaklığı", "Battery temperature"),
            Self::Source => t("Şarj kaynağı", "Power source"),
            Self::Screen => t("Ekran durumu", "Screen status"),
            Self::Network => t("Ağ durumu", "Network status"),
            Self::Audio => t("Ses çıkışı", "Audio output"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Updates {
    Off,
    Stable,
    Rolling,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Shortcut {
    pub mods: u32,
    pub key: u32,
}

impl Shortcut {
    pub const DEFAULT: Self = Self {
        mods: MOD_CONTROL | MOD_ALT,
        key: b'T' as u32,
    };

    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.trim().split('+').map(str::trim);
        let key = parts.next_back()?.to_ascii_uppercase();
        let key = match key.as_bytes() {
            [key] if key.is_ascii_alphanumeric() => u32::from(*key),
            [b'F', ..] => {
                u32::from(VK_F1)
                    + key[1..]
                        .parse::<u32>()
                        .ok()
                        .filter(|key| (1..=12).contains(key))?
                    - 1
            }
            _ => return None,
        };
        let mut mods = 0;
        for part in parts {
            let flag = match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => MOD_CONTROL,
                "alt" => MOD_ALT,
                "shift" => MOD_SHIFT,
                "win" => MOD_WIN,
                _ => return None,
            };
            if mods & flag != 0 {
                return None;
            }
            mods |= flag;
        }
        if mods & (MOD_CONTROL | MOD_ALT | MOD_WIN) == 0 {
            return None;
        }
        Some(Self { mods, key })
    }

    pub fn label(self) -> String {
        let mut result = String::new();
        for (flag, name) in [
            (MOD_CONTROL, "Ctrl"),
            (MOD_ALT, "Alt"),
            (MOD_SHIFT, "Shift"),
            (MOD_WIN, "Win"),
        ] {
            if self.mods & flag != 0 {
                result.push_str(name);
                result.push('+');
            }
        }
        if self.key >= u32::from(VK_F1) {
            result.push_str(&format!("F{}", self.key - u32::from(VK_F1) + 1));
        } else if let Some(key) = char::from_u32(self.key) {
            result.push(key);
        }
        result
    }
}

#[derive(Clone, Copy)]
pub(super) struct Settings {
    pub mini: bool,
    pub pinned: bool,
    pub anchor: Option<(i32, i32)>,
    pub start_in_tray: bool,
    pub limit: Option<u8>,
    pub target: Option<u8>,
    pub last_phone: Option<u64>,
    pub mini_line: MiniLine,
    pub fullscreen: bool,
    pub shortcut: Option<Shortcut>,
    pub updates: Updates,
    pub language: Language,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mini: false,
            pinned: true,
            anchor: None,
            start_in_tray: false,
            limit: Some(20),
            target: None,
            last_phone: None,
            mini_line: MiniLine::Ringer,
            fullscreen: true,
            shortcut: Some(Shortcut::DEFAULT),
            updates: Updates::Off,
            language: Language::System,
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        let mut settings = Self::default();
        let Some(path) = path() else {
            return settings;
        };
        let Ok(file) = fs::File::open(path) else {
            return settings;
        };
        let mut text = String::new();
        if file.take(512).read_to_string(&mut text).is_err() {
            return settings;
        }
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            match (key, value) {
                ("mini", "true" | "false") => settings.mini = value == "true",
                ("pinned", "true" | "false") => settings.pinned = value == "true",
                ("anchor", value) => {
                    settings.anchor = value
                        .split_once(',')
                        .and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)))
                }
                ("start-in-tray", "true" | "false") => settings.start_in_tray = value == "true",
                ("low-battery", "off") => settings.limit = None,
                ("low-battery", value) => {
                    if let Ok(limit) = value.parse::<u8>()
                        && (1..=99).contains(&limit)
                    {
                        settings.limit = Some(limit);
                    }
                }
                ("target", value) => {
                    settings.target = value.parse::<u8>().ok().filter(|n| (1..=100).contains(n))
                }
                ("phone", value) => {
                    settings.last_phone = u64::from_str_radix(value, 16)
                        .ok()
                        .filter(|n| (1..=0xffff_ffff_ffff).contains(n))
                }
                ("mini-line", value) => {
                    if let Some(line) = value
                        .parse::<usize>()
                        .ok()
                        .and_then(|i| MiniLine::ALL.get(i))
                    {
                        settings.mini_line = *line;
                    }
                }
                ("fullscreen", "true" | "false") => settings.fullscreen = value == "true",
                ("shortcut", "off") => settings.shortcut = None,
                ("shortcut", value) => {
                    if let Some(shortcut) = Shortcut::parse(value) {
                        settings.shortcut = Some(shortcut);
                    }
                }
                ("updates", "stable") => settings.updates = Updates::Stable,
                ("updates", "rolling") => settings.updates = Updates::Rolling,
                ("language", value) => settings.language = Language::parse(value),
                _ => (),
            }
        }
        settings
    }

    pub fn save(self) {
        let Some(path) = path() else {
            return;
        };
        let Some(parent) = path.parent() else {
            return;
        };
        if fs::create_dir_all(parent).is_err() {
            return;
        }
        let limit = self
            .limit
            .map_or_else(|| "off".to_owned(), |level| level.to_string());
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        let content = format!(
            "mini={}\npinned={}\nanchor={}\nstart-in-tray={}\nlow-battery={limit}\ntarget={}\nphone={}\nmini-line={}\nfullscreen={}\nshortcut={}\nupdates={}\nlanguage={}\n",
            self.mini,
            self.pinned,
            self.anchor
                .map_or_else(String::new, |(x, y)| format!("{x},{y}")),
            self.start_in_tray,
            self.target.map_or_else(|| "off".into(), |v| v.to_string()),
            self.last_phone
                .map_or_else(String::new, |v| format!("{v:012X}")),
            self.mini_line as usize,
            self.fullscreen,
            self.shortcut.map_or_else(|| "off".into(), Shortcut::label),
            match self.updates {
                Updates::Off => "off",
                Updates::Stable => "stable",
                Updates::Rolling => "rolling",
            },
            self.language.key(),
        );
        if fs::write(&temporary, content)
            .and_then(|()| fs::rename(&temporary, path))
            .is_err()
        {
            let _ = fs::remove_file(temporary);
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("Telio")
            .join("settings.ini"),
    )
}
