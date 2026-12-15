use std::fs::File;
use std::io::{self, Read};
use std::path::PathBuf;

pub const MAX_APK_SIZE: u64 = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ReleaseVersion([u32; 4]);

impl ReleaseVersion {
    pub fn parse(text: &str) -> Option<Self> {
        fn number(text: &str) -> Option<u32> {
            if text.is_empty() || text.len() > 6 || !text.bytes().all(|byte| byte.is_ascii_digit())
            {
                return None;
            }
            text.parse().ok()
        }
        let text = text.strip_prefix('v').unwrap_or(text);
        let (base, rank) = if let Some((base, suffix)) = text.split_once('-') {
            let (channel, sequence) = suffix.split_once('.')?;
            let rank = match channel {
                "preview" => 0,
                "rc" => 1_000_000,
                _ => return None,
            };
            (base, rank + number(sequence)?)
        } else {
            (text, u32::MAX)
        };
        let mut parts = base.split('.');
        let numbers = [
            number(parts.next()?)?,
            number(parts.next()?)?,
            number(parts.next()?)?,
            rank,
        ];
        if parts.next().is_some() {
            return None;
        }
        Some(Self(numbers))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhoneUpdateStatus {
    Idle,
    Receiving,
    Ready,
    Rejected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhoneUpdate {
    pub installed: ReleaseVersion,
    pub candidate: Option<ReleaseVersion>,
    pub status: PhoneUpdateStatus,
}

impl PhoneUpdate {
    pub fn parse(line: &[u8]) -> Option<Self> {
        let mut fields = std::str::from_utf8(line).ok()?.split('|');
        let installed = ReleaseVersion::parse(fields.next()?)?;
        let candidate = match fields.next()? {
            "-" => None,
            value => Some(ReleaseVersion::parse(value)?),
        };
        let status = match fields.next()? {
            "0" => PhoneUpdateStatus::Idle,
            "1" => PhoneUpdateStatus::Receiving,
            "2" => PhoneUpdateStatus::Ready,
            "3" => PhoneUpdateStatus::Rejected,
            _ => return None,
        };
        if fields.next().is_some() || (candidate.is_none() != (status == PhoneUpdateStatus::Idle)) {
            return None;
        }
        Some(Self {
            installed,
            candidate,
            status,
        })
    }

    pub fn wants(self, version: ReleaseVersion, retry: bool) -> bool {
        if version <= self.installed || self.status == PhoneUpdateStatus::Receiving {
            return false;
        }
        match self.status {
            PhoneUpdateStatus::Ready => self.candidate.is_none_or(|ready| ready < version),
            PhoneUpdateStatus::Rejected => retry || self.candidate != Some(version),
            _ => true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhonePackage {
    pub tag: String,
    pub version: ReleaseVersion,
    pub sha256: String,
    path: PathBuf,
}

impl PhonePackage {
    pub fn cached(tag: &str, sha256: &str, updates: PathBuf) -> Option<Self> {
        let version = ReleaseVersion::parse(tag)?;
        if sha256.len() != 64 || !sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        let path = updates.join(format!("android-{tag}.apk"));
        Some(Self {
            tag: tag.into(),
            version,
            sha256: sha256.to_ascii_lowercase(),
            path,
        })
    }
}

pub struct ApkTransfer {
    file: File,
    header: Vec<u8>,
    offset: usize,
    data: [u8; 4096],
    length: usize,
    remaining: u64,
}

impl ApkTransfer {
    pub fn open(package: &PhonePackage) -> io::Result<Self> {
        let file = File::open(&package.path)?;
        let size = file.metadata()?.len();
        if !(1..=MAX_APK_SIZE).contains(&size) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid APK size",
            ));
        }
        let tag = package.tag.strip_prefix('v').unwrap_or(&package.tag);
        let header = format!("TELIO/APK|{tag}|{size}|{}\n", package.sha256).into_bytes();
        Ok(Self {
            file,
            header,
            offset: 0,
            data: [0; 4096],
            length: 0,
            remaining: size,
        })
    }

    pub fn part(&mut self) -> io::Result<&[u8]> {
        if !self.header.is_empty() {
            return Ok(&self.header[self.offset..]);
        }
        if self.offset == self.length && self.remaining != 0 {
            self.length = self.remaining.min(self.data.len() as u64) as usize;
            self.file.read_exact(&mut self.data[..self.length])?;
            self.remaining -= self.length as u64;
            self.offset = 0;
        }
        Ok(&self.data[self.offset..self.length])
    }

    pub fn sent(&mut self, count: usize) {
        self.offset += count;
        if !self.header.is_empty() && self.offset == self.header.len() {
            self.header.clear();
            self.offset = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avoids_downgrades_and_duplicate_delivery() {
        let installed = PhoneUpdate::parse(b"1.3.0|-|0").unwrap();
        let next = ReleaseVersion::parse("v1.3.1").unwrap();
        assert!(installed.wants(next, false));
        assert!(!installed.wants(ReleaseVersion::parse("1.3.0-rc.4").unwrap(), true));
        assert!(
            !PhoneUpdate::parse(b"1.3.0|1.3.1|2")
                .unwrap()
                .wants(next, true)
        );
        assert!(
            !PhoneUpdate::parse(b"1.3.0|1.3.1|3")
                .unwrap()
                .wants(next, false)
        );
        assert!(
            PhoneUpdate::parse(b"1.3.0|1.3.1|3")
                .unwrap()
                .wants(next, true)
        );
        assert!(PhoneUpdate::parse(b"1.3.0|-|2").is_none());
    }

    #[test]
    fn transfer_preserves_payload_across_short_writes() {
        let path = std::env::temp_dir().join(format!("telio-wire-{}.apk", std::process::id()));
        let payload: Vec<_> = (0..10003).map(|index| (index % 256) as u8).collect();
        std::fs::write(&path, &payload).unwrap();
        let sha256 = "9".repeat(64);
        let package = PhonePackage {
            tag: "v1.3.1".into(),
            version: ReleaseVersion::parse("1.3.1").unwrap(),
            sha256: sha256.clone(),
            path: path.clone(),
        };
        let mut transfer = ApkTransfer::open(&package).unwrap();
        let mut received = Vec::new();
        loop {
            let part = transfer.part().unwrap();
            if part.is_empty() {
                break;
            }
            let count = part.len().min(37);
            received.extend_from_slice(&part[..count]);
            transfer.sent(count);
        }
        drop(transfer);
        std::fs::remove_file(path).unwrap();
        let header = format!("TELIO/APK|1.3.1|10003|{sha256}\n");
        assert!(received.starts_with(header.as_bytes()));
        assert_eq!(&received[header.len()..], payload);
    }
}
