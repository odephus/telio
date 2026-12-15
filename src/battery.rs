use crate::protocol::{Power, Source, Telemetry};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub const HISTORY_WINDOW: Duration = Duration::from_secs(3600);
const INTERVAL: Duration = Duration::from_secs(60);
const LINK_GAP: Duration = Duration::from_secs(12);
const MAX_SAMPLES: usize = 61;
pub const LIMITS: [Option<u8>; 6] = [None, Some(10), Some(15), Some(20), Some(25), Some(30)];

#[derive(Clone, Copy)]
pub struct Reading {
    pub at: Instant,
    pub data: Telemetry,
}

#[derive(Clone, Copy)]
pub struct Sample {
    pub at: Instant,
    pub level: u8,
    pub starts_segment: bool,
}

#[derive(Default)]
pub struct History {
    pub latest: Option<Reading>,
    samples: VecDeque<Sample>,
    interrupted: bool,
}

impl History {
    pub fn interrupt(&mut self) {
        self.interrupted = true;
    }

    pub fn record(&mut self, reading: Reading) -> bool {
        let previous = self.latest.replace(reading);
        let changed = previous.is_none_or(|previous| previous.data != reading.data);
        let Some(level) = reading.data.battery else {
            return changed;
        };
        let starts_segment = std::mem::take(&mut self.interrupted)
            || previous.is_none_or(|previous| {
                previous.data.battery.is_none()
                    || reading.at.duration_since(previous.at) >= LINK_GAP
            });
        if !starts_segment
            && self
                .samples
                .back()
                .is_some_and(|sample| reading.at.duration_since(sample.at) < INTERVAL)
        {
            return changed;
        }

        while self.samples.len() == MAX_SAMPLES
            || self
                .samples
                .front()
                .is_some_and(|sample| reading.at.duration_since(sample.at) > HISTORY_WINDOW)
        {
            self.samples.pop_front();
        }
        self.samples.push_back(Sample {
            at: reading.at,
            level,
            starts_segment,
        });
        true
    }

    pub fn graph(&self, now: Instant) -> Vec<Sample> {
        let mut graph: Vec<_> = self
            .samples
            .iter()
            .copied()
            .filter(|sample| now.duration_since(sample.at) <= HISTORY_WINDOW)
            .collect();
        if let Some(reading) = self.latest
            && let Some(level) = reading.data.battery
            && now.duration_since(reading.at) <= HISTORY_WINDOW
            && graph.last().is_none_or(|sample| sample.at != reading.at)
        {
            graph.push(Sample {
                at: reading.at,
                level,
                starts_segment: graph.is_empty(),
            });
        }
        graph
    }
}

#[derive(Default)]
pub struct LowBattery {
    limit: Option<u8>,
    notified: bool,
}

impl LowBattery {
    pub fn set_limit(&mut self, limit: Option<u8>) {
        if self.limit != limit {
            self.notified = false;
            self.limit = limit;
        }
    }

    pub fn reset(&mut self) {
        self.notified = false;
    }

    pub fn observe(&mut self, reading: Telemetry) -> Option<u8> {
        let limit = self.limit?;
        let level = reading.battery?;
        if level > limit + 2 {
            self.notified = false;
        }
        let on_battery = reading
            .details
            .source
            .map_or(reading.power == Some(Power::Unplugged), |source| {
                source == Source::Battery
            });
        if !self.notified && on_battery && level <= limit {
            self.notified = true;
            return Some(level);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::BatteryDetails;

    fn data(level: u8, power: Power) -> Telemetry {
        Telemetry {
            battery: Some(level),
            details: BatteryDetails::default(),
            power: Some(power),
            saver: false,
            ringer: None,
            dnd: None,
            volumes: [None; 4],
        }
    }

    #[test]
    fn low_battery_warns_once_and_requires_a_recovery() {
        let mut alert = LowBattery::default();
        alert.set_limit(Some(20));
        assert_eq!(alert.observe(data(20, Power::Charging)), None);
        assert_eq!(alert.observe(data(20, Power::Unplugged)), Some(20));
        assert_eq!(alert.observe(data(22, Power::Unplugged)), None);
        assert_eq!(alert.observe(data(19, Power::Unplugged)), None);
        assert_eq!(alert.observe(data(23, Power::Charging)), None);
        assert_eq!(alert.observe(data(18, Power::Unplugged)), Some(18));
        alert.set_limit(None);
        assert_eq!(alert.observe(data(5, Power::Unplugged)), None);
    }

    #[test]
    fn history_keeps_freshness_without_recording_every_heartbeat() {
        let start = Instant::now();
        let mut history = History::default();
        let data = data(50, Power::Unplugged);
        for seconds in (0..=3603).step_by(3) {
            history.record(Reading {
                at: start + Duration::from_secs(seconds),
                data,
            });
        }
        let end = start + Duration::from_secs(3603);
        assert_eq!(history.latest.unwrap().at, end);
        assert_eq!(history.graph(end).len(), 61);
        history.record(Reading {
            at: end + Duration::from_secs(20),
            data,
        });
        let graph = history.graph(end + Duration::from_secs(20));
        assert!(graph.last().unwrap().starts_segment);
        assert!(history.graph(end + Duration::from_secs(3621)).is_empty());
    }

    #[test]
    fn even_a_short_known_disconnect_breaks_the_graph_line() {
        let start = Instant::now();
        let mut history = History::default();
        let data = data(50, Power::Unplugged);
        history.record(Reading { at: start, data });
        history.interrupt();
        let now = start + Duration::from_secs(4);
        history.record(Reading { at: now, data });
        let graph = history.graph(now);
        assert_eq!(graph.len(), 2);
        assert!(graph[1].starts_segment);
    }
}
