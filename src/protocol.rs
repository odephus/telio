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
pub struct BatteryDetails {
    pub temperature: Option<i16>,
    pub source: Option<Source>,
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
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Telemetry {
    pub battery: Option<u8>,
    pub details: BatteryDetails,
    pub power: Option<Power>,
    pub saver: bool,
    pub ringer: Option<Ringer>,
    pub dnd: Option<bool>,
    pub volumes: [Option<u8>; 4],
}

impl Telemetry {
    fn parse(frame: &[u8], details: BatteryDetails) -> Option<Self> {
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
        })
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
    line: [u8; 64],
    length: usize,
    details: BatteryDetails,
}

impl Default for Framer {
    fn default() -> Self {
        Self {
            line: [0; 64],
            length: 0,
            details: BatteryDetails::default(),
        }
    }
}

impl Framer {
    pub fn push(&mut self, byte: u8) -> Option<Telemetry> {
        if byte == b'\n' {
            let length = std::mem::take(&mut self.length);
            let previous_details = std::mem::take(&mut self.details);
            let line = self.line.get(..length)?;
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            if let Some(extension) = line.strip_prefix(b"TELIO/P|") {
                self.details = BatteryDetails::parse(extension).unwrap_or_default();
                return None;
            }
            return Telemetry::parse(line, previous_details);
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
                source: Some(Source::Wireless)
            }
        );
        assert_eq!(frames[1].details, BatteryDetails::default());
        assert_eq!(frames[2].details, BatteryDetails::default());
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
