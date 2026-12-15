use super::settings::Updates;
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
pub(super) struct Updater(Arc<Mutex<(ResultState, bool)>>);

impl Updater {
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new((ResultState::Idle, false))))
    }

    pub fn state(&self) -> ResultState {
        self.0.lock().unwrap().0.clone()
    }

    pub fn take_manual(&self) -> bool {
        std::mem::take(&mut self.0.lock().unwrap().1)
    }

    pub fn check(&self, channel: Updates, manual: bool, notify: impl FnOnce() + Send + 'static) {
        let mut state = self.0.lock().unwrap();
        if matches!(state.0, ResultState::Checking) {
            state.1 |= manual;
            return;
        }
        *state = (ResultState::Checking, manual);
        drop(state);
        let updater = self.clone();
        if std::thread::Builder::new()
            .name("telio-updates".into())
            .spawn(move || {
                let result = check(channel);
                updater.0.lock().unwrap().0 = result;
                notify();
            })
            .is_err()
        {
            self.0.lock().unwrap().0 =
                ResultState::Failed("Güncelleme kontrolü başlatılamadı.".into());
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

fn check(channel: Updates) -> ResultState {
    let result = powershell(include_str!("../../scripts/check-release.ps1"))
        .env("TELIO_CURRENT_VERSION", env!("CARGO_PKG_VERSION"))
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
        return ResultState::Failed("Windows PowerShell çalıştırılamadı.".into());
    };
    if !result.status.success() {
        return ResultState::Failed(
            String::from_utf8_lossy(&result.stderr)
                .trim()
                .chars()
                .take(300)
                .collect(),
        );
    }
    let output = String::from_utf8_lossy(&result.stdout);
    let mut fields = output.trim().split('|');
    match (fields.next(), fields.next(), fields.next(), fields.next()) {
        (Some("CURRENT"), None, None, None) => ResultState::Current,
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
        _ => ResultState::Failed("GitHub sürüm yanıtı okunamadı.".into()),
    }
}
