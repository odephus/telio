use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

static ENGLISH: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Language {
    #[default]
    System,
    Turkish,
    English,
}

impl Language {
    pub const ALL: [Self; 3] = [Self::System, Self::Turkish, Self::English];

    pub fn parse(value: &str) -> Self {
        match value {
            "tr" => Self::Turkish,
            "en" => Self::English,
            _ => Self::System,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Turkish => "tr",
            Self::English => "en",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::System => t("Sistem dili", "System language"),
            Self::Turkish => "Türkçe",
            Self::English => "English",
        }
    }

    pub fn apply(self) {
        let english = match self {
            Self::Turkish => false,
            Self::English => true,
            // Compare the primary language so any Turkish regional variant uses Turkish labels.
            Self::System => unsafe { GetUserDefaultUILanguage() & 0x03ff != 0x001f },
        };
        ENGLISH.store(english, Ordering::Relaxed);
    }
}

pub(super) fn is_english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub(super) fn t(turkish: &'static str, english: &'static str) -> &'static str {
    if is_english() { english } else { turkish }
}

macro_rules! tf {
    ($tr:literal, $en:literal $(, $args:expr)* $(,)?) => {
        if $crate::ui::language::is_english() {
            format!($en $(, $args)*)
        } else {
            format!($tr $(, $args)*)
        }
    };
}

pub(super) use tf;
