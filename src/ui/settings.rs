use crate::battery::LIMITS;
use std::fs;
use std::io::Read;
use std::path::PathBuf;

#[derive(Clone, Copy)]
pub(super) struct Settings {
    pub mini: bool,
    pub pinned: bool,
    pub limit: Option<u8>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mini: false,
            pinned: true,
            limit: Some(20),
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
        if file.take(256).read_to_string(&mut text).is_err() {
            return settings;
        }
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            match (key, value) {
                ("mini", "true" | "false") => settings.mini = value == "true",
                ("pinned", "true" | "false") => settings.pinned = value == "true",
                ("low-battery", "off") => settings.limit = None,
                ("low-battery", value) => {
                    if let Ok(limit) = value.parse::<u8>()
                        && LIMITS.contains(&Some(limit))
                    {
                        settings.limit = Some(limit);
                    }
                }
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
            "mini={}\npinned={}\nlow-battery={limit}\n",
            self.mini, self.pinned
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
