use super::language::{is_english, t};
use super::settings::Updates;
use crate::phone_update::PhonePackage;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub(super) enum ResultState {
    Idle,
    Checking,
    Current,
    Ready { tag: String, hash: String },
    Failed(String),
}

#[derive(Clone)]
pub(super) struct Updater(Arc<Mutex<UpdateCheck>>);

struct UpdateCheck {
    windows: ResultState,
    phone: Option<PhonePackage>,
    phone_error: Option<String>,
    manual: bool,
    channel: Updates,
    generation: u64,
}

impl Updater {
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new(UpdateCheck {
            windows: ResultState::Idle,
            phone: None,
            phone_error: None,
            manual: false,
            channel: Updates::Stable,
            generation: 0,
        })))
    }

    pub fn state(&self) -> ResultState {
        self.0.lock().unwrap().windows.clone()
    }

    pub fn take_manual(&self) -> bool {
        std::mem::take(&mut self.0.lock().unwrap().manual)
    }

    pub fn phone(&self, channel: Updates) -> Option<PhonePackage> {
        let state = self.0.lock().unwrap();
        if state.channel == effective(channel) {
            state.phone.clone()
        } else {
            None
        }
    }

    pub fn phone_error(&self) -> Option<String> {
        self.0.lock().unwrap().phone_error.clone()
    }

    pub fn check(&self, channel: Updates, manual: bool, notify: impl FnOnce() + Send + 'static) {
        let channel = effective(channel);
        let mut state = self.0.lock().unwrap();
        if state.channel == channel && matches!(state.windows, ResultState::Checking) {
            state.manual |= manual;
            return;
        }
        let generation = state.generation.wrapping_add(1);
        *state = UpdateCheck {
            windows: ResultState::Checking,
            phone: None,
            phone_error: None,
            manual,
            channel,
            generation,
        };
        drop(state);
        let updater = self.clone();
        if std::thread::Builder::new()
            .name("telio-updates".into())
            .spawn(move || {
                let mut result = check(channel);
                {
                    let mut state = updater.0.lock().unwrap();
                    if state.generation != generation {
                        return;
                    }
                    result.manual = state.manual;
                    result.generation = generation;
                    result.channel = channel;
                    *state = result;
                }
                notify();
            })
            .is_err()
        {
            self.0.lock().unwrap().windows = ResultState::Failed(
                t(
                    "Güncelleme kontrolü başlatılamadı.",
                    "Couldn’t start checking for updates.",
                )
                .into(),
            );
        }
    }

    pub fn install(&self) -> bool {
        let ResultState::Ready { tag, hash } = self.state() else {
            return false;
        };
        let (Ok(current), Some(local)) =
            (std::env::current_exe(), std::env::var_os("LOCALAPPDATA"))
        else {
            return false;
        };
        let pending = PathBuf::from(local)
            .join("Telio")
            .join("updates")
            .join(format!("{tag}.exe"));
        if !pending.is_file() {
            return false;
        }
        powershell(include_str!("../../scripts/apply-release.ps1"))
            .env("TELIO_INSTALL_TARGET", current)
            .env("TELIO_INSTALL_SOURCE", pending)
            .env("TELIO_INSTALL_PID", std::process::id().to_string())
            .env("TELIO_INSTALL_DIGEST", hash)
            .spawn()
            .is_ok()
    }
}

fn effective(channel: Updates) -> Updates {
    if channel == Updates::Off {
        Updates::Stable
    } else {
        channel
    }
}

fn powershell(script: &str) -> Command {
    let mut process = Command::new("powershell.exe");
    process
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            script,
        ])
        .creation_flags(0x0800_0000);
    process
}

fn check(channel: Updates) -> UpdateCheck {
    let result = powershell(include_str!("../../scripts/check-release.ps1"))
        .env("TELIO_CURRENT_VERSION", env!("CARGO_PKG_VERSION"))
        .env("TELIO_UI_LANGUAGE", if is_english() { "en" } else { "tr" })
        .env("TELIO_CHECK_ANDROID", "1")
        .env(
            "TELIO_UPDATE_CHANNEL",
            if channel == Updates::Rolling {
                "rolling"
            } else {
                "stable"
            },
        )
        .output();
    let Ok(result) = result else {
        return parse_result(
            "",
            Some(t(
                "Windows PowerShell çalıştırılamadı.",
                "Couldn’t start Windows PowerShell.",
            )),
        );
    };
    if !result.status.success() {
        return parse_result("", Some(&String::from_utf8_lossy(&result.stderr)));
    }
    parse_result(&String::from_utf8_lossy(&result.stdout), None)
}

fn update_fields(line: &str) -> (Option<&str>, Option<&str>, Option<&str>, Option<&str>) {
    let mut fields = line.split('|');
    (fields.next(), fields.next(), fields.next(), fields.next())
}

fn parse_result(output: &str, error: Option<&str>) -> UpdateCheck {
    let bounded = |message: &str| message.trim().chars().take(300).collect::<String>();
    let mut result = UpdateCheck {
        windows: ResultState::Failed(bounded(error.unwrap_or(t(
            "GitHub sürüm yanıtı okunamadı.",
            "Couldn’t read the GitHub release response.",
        )))),
        phone: None,
        phone_error: error.map(bounded),
        manual: false,
        channel: Updates::Stable,
        generation: 0,
    };
    let directory = std::env::var_os("LOCALAPPDATA")
        .map(|path| PathBuf::from(path).join("Telio").join("updates"));
    for line in output.lines() {
        match update_fields(line) {
            (Some("APK"), Some(tag), Some(hash), None) => {
                result.phone = directory
                    .clone()
                    .and_then(|dir| PhonePackage::cached(tag, hash, dir));
            }
            (Some("APKERROR"), Some(message), None, None) => {
                result.phone_error = Some(bounded(message))
            }
            (Some("CURRENT" | "READY" | "WINERROR"), _, _, _) => {
                result.windows = parse_windows(line)
            }
            _ => (),
        }
    }
    result
}

fn parse_windows(line: &str) -> ResultState {
    match update_fields(line) {
        (Some("CURRENT"), None, None, None) => ResultState::Current,
        (Some("WINERROR"), Some(message), None, None) => {
            ResultState::Failed(message.chars().take(300).collect())
        }
        (Some("READY"), Some(tag), Some(hash), None)
            if !tag.is_empty()
                && tag
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
                && hash.len() == 64
                && hash.bytes().all(|c| c.is_ascii_hexdigit()) =>
        {
            ResultState::Ready {
                tag: tag.into(),
                hash: hash.into(),
            }
        }
        _ => ResultState::Failed(
            t(
                "GitHub sürüm yanıtı okunamadı.",
                "Couldn’t read the GitHub release response.",
            )
            .into(),
        ),
    }
}
