use crate::protocol::{Power, Source, Telemetry};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub const HISTORY_WINDOW: Duration = Duration::from_secs(3600);
const INTERVAL: Duration = Duration::from_secs(60);
const LINK_GAP: Duration = Duration::from_secs(12);
const MAX_SAMPLES: usize = 61;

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
    pub event: Option<Event>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Plugged,
    Unplugged,
    Disconnected,
}

#[derive(Default)]
pub struct History {
    pub latest: Option<Reading>,
    samples: VecDeque<Sample>,
    interrupted: bool,
}

impl History {
    pub fn interrupt(&mut self) {
        if !self.interrupted
            && let Some(reading) = self.latest
            && let Some(level) = reading.data.battery
        {
            self.push(Sample {
                at: Instant::now(),
                level,
                starts_segment: true,
                event: Some(Event::Disconnected),
            });
        }
        self.interrupted = true;
    }

    pub fn record(&mut self, reading: Reading) -> bool {
        let previous = self.latest.replace(reading);
        let changed = previous.is_none_or(|previous| previous.data != reading.data);
        let Some(level) = reading.data.battery else {
            return changed;
        };
        let was_interrupted = std::mem::take(&mut self.interrupted);
        let event = if was_interrupted {
            None
        } else {
            match previous
                .and_then(|value| value.data.plugged())
                .zip(reading.data.plugged())
            {
                Some((false, true)) => Some(Event::Plugged),
                Some((true, false)) => Some(Event::Unplugged),
                _ => None,
            }
        };
        let starts_segment = was_interrupted
            || previous.is_none_or(|previous| {
                previous.data.battery.is_none()
                    || reading.at.duration_since(previous.at) >= LINK_GAP
            });
        if !starts_segment
            && event.is_none()
            && self
                .samples
                .back()
                .is_some_and(|sample| reading.at.duration_since(sample.at) < INTERVAL)
        {
            return changed;
        }

        self.push(Sample {
            at: reading.at,
            level,
            starts_segment,
            event,
        });
        true
    }

    fn push(&mut self, sample: Sample) {
        while self.samples.len() == MAX_SAMPLES
            || self
                .samples
                .front()
                .is_some_and(|old| sample.at.duration_since(old.at) > HISTORY_WINDOW)
        {
            self.samples.pop_front();
        }
        self.samples.push_back(sample);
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
            && graph.last().is_none_or(|sample| sample.at < reading.at)
        {
            graph.push(Sample {
                at: reading.at,
                level,
                starts_segment: graph.is_empty(),
                event: None,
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
        if level >= limit.saturating_add(3).min(100) {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChargeSummary {
    pub elapsed: Duration,
    pub start: u8,
    pub end: u8,
    pub partial: bool,
}

#[derive(Default)]
pub struct Charging {
    state: Option<bool>,
    session: Option<(Instant, u8, bool)>,
    pub summary: Option<ChargeSummary>,
    target: Option<u8>,
    notified: bool,
}

impl Charging {
    pub fn clear(&mut self) {
        *self = Self {
            target: self.target,
            ..Self::default()
        };
    }
    pub fn set_target(&mut self, target: Option<u8>) {
        if self.target != target {
            self.target = target;
            self.notified = false;
        }
    }

    pub fn interrupt(&mut self) {
        self.session = None;
        self.state = None;
    }

    pub fn observe(&mut self, reading: Reading) -> Option<u8> {
        let (Some(plugged), Some(level)) = (reading.data.plugged(), reading.data.battery) else {
            return None;
        };
        let before = self.state.replace(plugged);
        if plugged {
            if self.session.is_none() {
                self.session = Some((reading.at, level, before != Some(false)));
            }
            if !self.notified && self.target.is_some_and(|target| level >= target) {
                self.notified = true;
                return Some(level);
            }
        } else {
            self.notified = false;
            if let Some((start, start_level, partial)) = self.session.take() {
                self.summary = Some(ChargeSummary {
                    elapsed: reading.at.duration_since(start),
                    start: start_level,
                    end: level,
                    partial,
                });
            }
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
            ..Telemetry::default()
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
        assert_eq!(graph.len(), 3);
        assert_eq!(graph[1].event, Some(Event::Disconnected));
        assert!(graph[2].starts_segment);
    }

    #[test]
    fn charge_target_notifies_once_and_summarizes_observed_session() {
        let start = Instant::now();
        let mut charging = Charging::default();
        charging.set_target(Some(80));
        let at = |minutes: u64, level, power| Reading {
            at: start + Duration::from_secs(minutes * 60),
            data: data(level, power),
        };
        assert_eq!(charging.observe(at(0, 24, Power::Unplugged)), None);
        assert_eq!(charging.observe(at(1, 24, Power::Charging)), None);
        assert_eq!(charging.observe(at(42, 80, Power::Charging)), Some(80));
        assert_eq!(charging.observe(at(43, 81, Power::Charging)), None);
        assert_eq!(charging.observe(at(43, 81, Power::Unplugged)), None);
        assert_eq!(
            charging.summary,
            Some(ChargeSummary {
                elapsed: Duration::from_secs(42 * 60),
                start: 24,
                end: 81,
                partial: false
            })
        );
    }
}
