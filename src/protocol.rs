use crate::phone_update::PhoneUpdate;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    Unplugged,
    Charging,
    Full,
    Plugged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ringer {
    Silent,
    Vibrate,
    Audible,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Battery,
    Mains,
    Usb,
    Wireless,
    Dock,
    External,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Finder {
    #[default]
    Disabled,
    Ready,
    Ringing,
    Muted,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Accessory {
    name: [u8; 32],
    len: u8,
    pub level: Option<u8>,
}

impl Accessory {
    pub fn new(name: &str, level: Option<u8>) -> Self {
        let mut accessory = Self {
            level,
            ..Self::default()
        };
        let length = name.floor_char_boundary(name.len().min(accessory.name.len()));
        accessory.name[..length].copy_from_slice(&name.as_bytes()[..length]);
        accessory.len = length as u8;
        accessory
    }

    pub fn name(&self) -> &str {
        std::str::from_utf8(&self.name[..self.len.into()]).unwrap_or("")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PhoneInfo {
    pub screen: Option<bool>,
    pub network: u8,
    pub route: u8,
    pub headphones: bool,
    pub finder: Finder,
    pub accessories: [Accessory; 4],
    pub update: Option<PhoneUpdate>,
    pub volume_control: bool,
    pub volume_rejected: bool,
}

impl PhoneInfo {
    fn parse(line: &[u8]) -> Option<Self> {
        let mut fields = std::str::from_utf8(line).ok()?.split('|');
        let screen = match fields.next()? {
            "0" => Some(false),
            "1" => Some(true),
            "-1" => None,
            _ => return None,
        };
        let network = fields.next()?.parse::<u8>().ok()?.min(5);
        let route = fields.next()?.parse::<u8>().ok()?.min(4);
        let headphones = flag(fields.next()?.parse().ok()?)?;
        let finder = match fields.next()? {
            "0" => Finder::Disabled,
            "1" => Finder::Ready,
            "2" => Finder::Ringing,
            "3" => Finder::Muted,
            _ => return None,
        };
        if fields.next().is_some() {
            return None;
        }
        Some(Self {
            screen,
            network,
            route,
            headphones,
            finder,
            ..Self::default()
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BatteryDetails {
    pub temperature: Option<i16>,
    pub source: Option<Source>,
    pub remaining_minutes: Option<u16>,
}

impl BatteryDetails {
    fn parse(line: &[u8]) -> Option<Self> {
        let (temperature, source) = std::str::from_utf8(line).ok()?.split_once('|')?;
        let temperature = match temperature {
            "?" => None,
            value => Some(
                value
                    .parse::<i16>()
                    .ok()
                    .filter(|n| (-500..=1250).contains(n))?,
            ),
        };
        let source = match source.parse::<i32>().ok()? {
            -1 => None,
            0 => Some(Source::Battery),
            1 => Some(Source::Mains),
            2 => Some(Source::Usb),
            4 => Some(Source::Wireless),
            8 => Some(Source::Dock),
            3.. => Some(Source::External),
            _ => return None,
        };
        Some(Self {
            temperature,
            source,
            remaining_minutes: None,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Telemetry {
    pub battery: Option<u8>,
    pub details: BatteryDetails,
    pub power: Option<Power>,
    pub saver: bool,
    pub ringer: Option<Ringer>,
    pub dnd: Option<bool>,
    pub volumes: [Option<u8>; 4],
    pub phone: PhoneInfo,
}

impl Telemetry {
    fn parse(frame: &[u8], details: BatteryDetails, phone: PhoneInfo) -> Option<Self> {
        let mut fields = std::str::from_utf8(frame).ok()?.split('|');
        if fields.next()? != "TELIO/1" {
            return None;
        }
        let mut number = || fields.next()?.parse::<i16>().ok();
        let battery = percent(number()?)?;
        let power = match number()? {
            -1 => None,
            0 => Some(Power::Unplugged),
            1 => Some(Power::Charging),
            2 => Some(Power::Full),
            3 => Some(Power::Plugged),
            _ => return None,
        };
        let saver = flag(number()?)?;
        let ringer = match number()? {
            -1 => None,
            0 => Some(Ringer::Silent),
            1 => Some(Ringer::Vibrate),
            2 => Some(Ringer::Audible),
            _ => return None,
        };
        let dnd = match number()? {
            -1 => None,
            other => Some(flag(other)?),
        };
        let mut volumes = [None; 4];
        for volume in &mut volumes {
            *volume = percent(number()?)?;
        }
        if fields.next().is_some() {
            return None;
        }
        Some(Self {
            battery,
            details,
            power,
            saver,
            ringer,
            dnd,
            volumes,
            phone,
        })
    }

    pub fn plugged(self) -> Option<bool> {
        if let Some(source) = self.details.source {
            return Some(source != Source::Battery);
        }
        self.power.map(|power| power != Power::Unplugged)
    }
}

fn percent(value: i16) -> Option<Option<u8>> {
    match value {
        -1 => Some(None),
        0..=100 => Some(Some(value as u8)),
        _ => None,
    }
}

fn flag(value: i16) -> Option<bool> {
    match value {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

pub struct Framer {
    line: [u8; 112],
    length: usize,
    details: BatteryDetails,
    phone: PhoneInfo,
}

impl Default for Framer {
    fn default() -> Self {
        Self {
            line: [0; 112],
            length: 0,
            details: BatteryDetails::default(),
            phone: PhoneInfo::default(),
        }
    }
}

impl Framer {
    pub fn push(&mut self, byte: u8) -> Option<Telemetry> {
        if byte == b'\n' {
            let length = std::mem::take(&mut self.length);
            let Some(line) = self.line.get(..length) else {
                self.details = BatteryDetails::default();
                self.phone = PhoneInfo::default();
                return None;
            };
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            if let Some(extension) = line.strip_prefix(b"TELIO/P|") {
                self.details = BatteryDetails {
                    remaining_minutes: self.details.remaining_minutes,
                    ..BatteryDetails::parse(extension).unwrap_or_default()
                };
                return None;
            }
            if let Some(extension) = line.strip_prefix(b"TELIO/I|") {
                self.phone = PhoneInfo {
                    volume_control: self.phone.volume_control,
                    volume_rejected: self.phone.volume_rejected,
                    ..PhoneInfo::parse(extension).unwrap_or_default()
                };
                return None;
            }
            if let Some(extension) = line.strip_prefix(b"TELIO/U|") {
                self.phone.update = PhoneUpdate::parse(extension);
                return None;
            }
            if let Some(extension) = line.strip_prefix(b"TELIO/E|") {
                self.details.remaining_minutes = std::str::from_utf8(extension)
                    .ok()
                    .and_then(|minutes| minutes.parse().ok())
                    .filter(|minutes| (1..=1440).contains(minutes));
                return None;
            }
            if let Some(extension) = line.strip_prefix(b"TELIO/V|") {
                self.phone.volume_control = matches!(extension, b"1|0" | b"1|1");
                self.phone.volume_rejected = matches!(extension, b"0|1" | b"1|1");
                return None;
            }
            if let Some(extension) = line.strip_prefix(b"TELIO/A|") {
                if let Some((level, name)) = std::str::from_utf8(extension)
                    .ok()
                    .and_then(|line| line.split_once('|'))
                    && let Some(level) = level.parse().ok().and_then(percent)
                    && !name.is_empty()
                    && !name.contains(|c: char| c.is_control() || c == '|')
                    && let Some(slot) = self
                        .phone
                        .accessories
                        .iter_mut()
                        .find(|entry| entry.len == 0)
                {
                    *slot = Accessory::new(name, level);
                }
                return None;
            }
            return Telemetry::parse(
                line,
                std::mem::take(&mut self.details),
                std::mem::take(&mut self.phone),
            );
        }
        if let Some(slot) = self.line.get_mut(self.length) {
            *slot = byte;
        }
        self.length = (self.length + 1).min(self.line.len() + 1);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_partial_and_consecutive_phone_frames() {
        let mut framer = Framer::default();
        let first: Vec<_> = b"TELIO/1|76|1|0|1|0|"
            .iter()
            .filter_map(|&byte| framer.push(byte))
            .collect();
        assert!(first.is_empty());

        let readings: Vec<_> = b"64|42|28|80\nTELIO/1|100|2|1|0|-1|-1|0|100|33\r\n"
            .iter()
            .filter_map(|&byte| framer.push(byte))
            .collect();
        assert_eq!(readings.len(), 2);
        assert_eq!(
            readings[0],
            Telemetry {
                battery: Some(76),
                details: BatteryDetails::default(),
                power: Some(Power::Charging),
                saver: false,
                ringer: Some(Ringer::Vibrate),
                dnd: Some(false),
                volumes: [Some(64), Some(42), Some(28), Some(80)],
                phone: PhoneInfo::default(),
            }
        );
        assert_eq!(readings[1].power, Some(Power::Full));
        assert_eq!(readings[1].dnd, None);
        assert_eq!(readings[1].volumes, [None, Some(0), Some(100), Some(33)]);
    }

    #[test]
    fn pairs_each_optional_extension_with_only_the_next_frame() {
        let mut framer = Framer::default();
        let stream = b"TELIO/P|-42|4\nTELIO/1|76|1|0|1|0|1|2|3|4\nTELIO/1|76|1|0|1|0|1|2|3|4\nTELIO/P|2000|2\nTELIO/1|76|1|0|1|0|1|2|3|4\n";
        let frames: Vec<_> = stream
            .iter()
            .filter_map(|&byte| framer.push(byte))
            .collect();
        assert_eq!(frames.len(), 3);
        assert_eq!(
            frames[0].details,
            BatteryDetails {
                temperature: Some(-42),
                source: Some(Source::Wireless),
                remaining_minutes: None,
            }
        );
        assert_eq!(frames[1].details, BatteryDetails::default());
        assert_eq!(frames[2].details, BatteryDetails::default());
    }

    #[test]
    fn phone_state_and_accessories_are_bounded_and_do_not_leak_to_old_frames() {
        let mut framer = Framer::default();
        let stream = "TELIO/I|1|2|2|1|1\nTELIO/A|64|Kablosuz kulaklık\nTELIO/A|-1|Saat\nTELIO/A|144|Hatalı\nTELIO/1|76|1|0|1|0|1|2|3|4\nTELIO/1|75|0|0|1|0|1|2|3|4\n";
        let readings: Vec<_> = stream
            .bytes()
            .filter_map(|byte| framer.push(byte))
            .collect();
        assert_eq!(readings.len(), 2);
        assert_eq!(readings[0].phone.screen, Some(true));
        assert_eq!(readings[0].phone.finder, Finder::Ready);
        assert_eq!(readings[0].phone.accessories[0].name(), "Kablosuz kulaklık");
        assert_eq!(readings[0].phone.accessories[0].level, Some(64));
        assert_eq!(readings[0].phone.accessories[1].level, None);
        assert_eq!(readings[0].phone.accessories[2], Accessory::default());
        assert_eq!(readings[1].phone, PhoneInfo::default());
    }

    #[test]
    fn phone_update_capability_is_read_alongside_legacy_telemetry() {
        let mut framer = Framer::default();
        let stream = b"TELIO/I|1|2|2|1|1\nTELIO/U|1.3.0|1.3.1|2\nTELIO/1|76|1|0|1|0|1|2|3|4\nTELIO/1|75|0|0|1|0|1|2|3|4\n";
        let readings: Vec<_> = stream
            .iter()
            .filter_map(|&byte| framer.push(byte))
            .collect();
        let update = readings[0].phone.update.unwrap();
        assert_eq!(update.status, crate::phone_update::PhoneUpdateStatus::Ready);
        assert_eq!(readings[0].battery, Some(76));
        assert!(readings[1].phone.update.is_none());
    }

    #[test]
    fn charge_estimate_and_volume_permission_are_optional_per_reading() {
        let mut framer = Framer::default();
        let stream = b"TELIO/V|1|0\nTELIO/E|72\nTELIO/I|1|2|2|1|1\nTELIO/P|310|1\nTELIO/1|76|1|0|1|0|1|2|3|4\nTELIO/V|0|1\nTELIO/E|2000\nTELIO/1|76|1|0|1|0|1|2|3|4\nTELIO/1|75|0|0|1|0|1|2|3|4\n";
        let readings: Vec<_> = stream
            .iter()
            .filter_map(|&byte| framer.push(byte))
            .collect();
        assert_eq!(readings.len(), 3);
        assert_eq!(readings[0].details.remaining_minutes, Some(72));
        assert!(readings[0].phone.volume_control);
        assert!(!readings[0].phone.volume_rejected);
        assert_eq!(readings[1].details.remaining_minutes, None);
        assert!(!readings[1].phone.volume_control);
        assert!(readings[1].phone.volume_rejected);
        assert_eq!(readings[2].phone, PhoneInfo::default());
    }

    #[test]
    fn rejects_invalid_frames_and_recovers_after_overflow() {
        let mut framer = Framer::default();
        for frame in [
            b"TELIO/2|76|1|0|1|0|1|2|3|4\n".as_slice(),
            b"TELIO/1|101|1|0|1|0|1|2|3|4\n",
            b"TELIO/1|76|1|9|1|0|1|2|3|4\n",
            b"TELIO/1|76|1|0|1|0|1|2|3|4|5\n",
            b"TELIO/1|76|1|0|1|0|1|2|3\n",
        ] {
            assert!(frame.iter().all(|&byte| framer.push(byte).is_none()));
        }
        assert!([b'x'; 200].iter().all(|&byte| framer.push(byte).is_none()));
        assert!(
            b"TELIO/1|76|1|0|1|0|1|2|3|4\n"
                .iter()
                .all(|&byte| framer.push(byte).is_none())
        );
        assert!(
            b"TELIO/1|-1|-1|0|-1|-1|-1|-1|-1|-1\n"
                .iter()
                .filter_map(|&byte| framer.push(byte))
                .next()
                .is_some()
        );
    }
}
