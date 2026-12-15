use crate::battery::{ChargeSummary, Charging, History, LowBattery, Reading, Sample};
use crate::phone_update::{ApkTransfer, PhonePackage, ReleaseVersion};
use crate::protocol::{Finder, Framer};
use std::io;
use std::mem::size_of;
use std::ptr::null_mut;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::Devices::Bluetooth::*;
use windows_sys::Win32::Networking::WinSock::*;
use windows_sys::core::GUID;

const SERVICE: GUID = GUID::from_u128(0xa1d02418_4fbd_4298_a205_2a9cba567b4a);
const ATTEMPT_LIMIT: Duration = Duration::from_secs(16);
const STALE_AFTER: Duration = Duration::from_secs(12);
const APK_STALL: Duration = Duration::from_secs(20);

#[derive(Clone, Debug)]
pub struct Device {
    pub address: u64,
    pub name: String,
}

pub fn paired_devices() -> Vec<Device> {
    let search = BLUETOOTH_DEVICE_SEARCH_PARAMS {
        dwSize: size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
        fReturnAuthenticated: 1,
        ..Default::default()
    };
    let mut info = BLUETOOTH_DEVICE_INFO {
        dwSize: size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
        ..Default::default()
    };
    let mut devices = Vec::<Device>::new();
    // The Windows device cache supplies the list without starting an inquiry.
    unsafe {
        let handle = BluetoothFindFirstDevice(&search, &mut info);
        if handle.is_null() {
            return devices;
        }
        loop {
            let address = info.Address.Anonymous.ullLong & 0x0000_ffff_ffff_ffff;
            if info.fAuthenticated != 0
                && address != 0
                && !devices.iter().any(|d| d.address == address)
            {
                let end = info
                    .szName
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(info.szName.len());
                let name = String::from_utf16_lossy(&info.szName[..end]);
                let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
                let name = if name.is_empty() {
                    format!("Bluetooth {address:012X}")
                } else {
                    name
                };
                devices.push(Device { address, name });
            }
            if BluetoothFindNextDevice(handle, &mut info) == 0 {
                break;
            }
        }
        BluetoothFindDeviceClose(handle);
    }
    devices.sort_by_cached_key(|d| d.name.to_lowercase());
    devices
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Idle,
    Connecting,
    Waiting,
    Live,
    Retrying,
}

#[derive(Clone, Copy)]
pub enum Notice {
    Low(u8),
    Target(u8),
    VolumeRejected,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Adapter(Option<i32>),
    Connection(Option<i32>),
    Data,
    Disconnected,
}

#[derive(Clone, Copy)]
pub enum FindCommand {
    Play,
    Stop,
}

struct VolumeCommand {
    stream: u8,
    percent: u8,
}

#[derive(Default)]
struct Link {
    device: Option<Device>,
    generation: u64,
    status: Status,
    history: History,
    alert: LowBattery,
    pending_alert: Option<Notice>,
    charging: Charging,
    failure: Option<Failure>,
    find: Option<FindCommand>,
    volume: Option<VolumeCommand>,
    volume_rejected: bool,
    apk: Option<PhonePackage>,
    apk_sending: bool,
    last_apk: Option<(ReleaseVersion, Instant)>,
}

pub struct Snapshot {
    pub device: Option<Device>,
    pub status: Status,
    pub latest: Option<Reading>,
    pub graph: Vec<Sample>,
    pub summary: Option<ChargeSummary>,
    pub remaining_minutes: Option<u16>,
    pub failure: Option<Failure>,
    pub apk_sending: bool,
}

pub struct Connection {
    link: Mutex<Link>,
    changed: Condvar,
}

impl Connection {
    pub fn start(notify: impl Fn() + Send + 'static) -> io::Result<Arc<Self>> {
        let connection = Arc::new(Self {
            link: Mutex::new(Link::default()),
            changed: Condvar::new(),
        });
        let worker = Arc::clone(&connection);
        thread::Builder::new()
            .name("telio-bluetooth".into())
            .stack_size(256 * 1024)
            .spawn(move || worker.run(&notify))?;
        Ok(connection)
    }

    pub fn select(&self, device: Option<Device>) {
        let mut link = self.link.lock().unwrap();
        if link.device.as_ref().map(|device| device.address)
            != device.as_ref().map(|device| device.address)
        {
            link.history = History::default();
            link.alert.reset();
            link.pending_alert = None;
            link.charging.clear();
        } else if link.status == Status::Live {
            link.history.interrupt();
            link.charging.interrupt();
        }
        link.failure = None;
        link.find = None;
        link.volume = None;
        link.volume_rejected = false;
        link.apk = None;
        link.apk_sending = false;
        link.last_apk = None;
        link.status = if device.is_some() {
            Status::Connecting
        } else {
            Status::Idle
        };
        link.device = device;
        link.generation = link.generation.wrapping_add(1);
        self.changed.notify_one();
    }

    pub fn snapshot(&self, now: Instant, graph: bool) -> Snapshot {
        let link = self.link.lock().unwrap();
        Snapshot {
            device: link.device.clone(),
            status: link.status,
            latest: link.history.latest,
            graph: if graph {
                link.history.graph(now)
            } else {
                Vec::new()
            },
            summary: link.charging.summary,
            remaining_minutes: (link.status == Status::Live)
                .then(|| {
                    link.history
                        .latest
                        .and_then(|reading| link.charging.remaining_minutes(reading))
                })
                .flatten(),
            failure: link.failure,
            apk_sending: link.apk_sending || link.apk.is_some(),
        }
    }

    pub fn set_alert_limit(&self, limit: Option<u8>) {
        let mut link = self.link.lock().unwrap();
        link.alert.set_limit(limit);
        link.pending_alert = None;
        if link.status == Status::Live
            && let Some(reading) = link.history.latest
        {
            link.pending_alert = link.alert.observe(reading.data).map(Notice::Low);
        }
    }

    pub fn set_target(&self, target: Option<u8>) {
        let mut link = self.link.lock().unwrap();
        link.charging.set_target(target);
        if link.status == Status::Live
            && let Some(reading) = link.history.latest
            && let Some(level) = link.charging.observe(reading)
        {
            link.pending_alert = Some(Notice::Target(level));
        }
    }

    pub fn find(&self, command: FindCommand) -> bool {
        let mut link = self.link.lock().unwrap();
        if link.status == Status::Live
            && link.history.latest.is_some_and(|reading| {
                matches!(
                    (command, reading.data.phone.finder),
                    (FindCommand::Play, Finder::Ready) | (FindCommand::Stop, Finder::Ringing)
                )
            })
        {
            link.find = Some(command);
            return true;
        }
        false
    }

    pub fn take_alert(&self) -> Option<Notice> {
        let mut link = self.link.lock().unwrap();
        link.pending_alert
            .take()
            .or_else(|| std::mem::take(&mut link.volume_rejected).then_some(Notice::VolumeRejected))
    }

    pub fn set_volume(&self, stream: u8, percent: u8) -> bool {
        let mut link = self.link.lock().unwrap();
        if stream >= 4
            || percent > 100
            || link.status != Status::Live
            || link.volume.is_some()
            || link.apk_sending
            || link.apk.is_some()
            || !link
                .history
                .latest
                .is_some_and(|reading| reading.data.phone.volume_control)
        {
            return false;
        }
        link.volume = Some(VolumeCommand { stream, percent });
        true
    }

    pub fn offer_apk(&self, package: PhonePackage, retry: bool) -> bool {
        let mut link = self.link.lock().unwrap();
        if link.status != Status::Live || link.apk_sending || link.apk.is_some() {
            return false;
        }
        let Some(phone) = link
            .history
            .latest
            .and_then(|reading| reading.data.phone.update)
        else {
            return false;
        };
        if !phone.wants(package.version, retry)
            || link.last_apk.is_some_and(|(version, sent_at)| {
                version == package.version && (!retry || sent_at.elapsed() < Duration::from_secs(5))
            })
        {
            return false;
        }
        link.apk = Some(package);
        true
    }

    fn current(&self, generation: u64) -> bool {
        self.link.lock().unwrap().generation == generation
    }

    fn update(&self, generation: u64, status: Status, notify: &impl Fn()) {
        let mut link = self.link.lock().unwrap();
        if link.generation == generation && link.status != status {
            if link.status == Status::Live {
                link.history.interrupt();
                link.charging.interrupt();
                link.find = None;
                link.volume = None;
                link.apk = None;
                link.apk_sending = false;
                link.last_apk = None;
            }
            link.status = status;
            drop(link);
            notify();
        }
    }

    fn record(&self, generation: u64, reading: Reading, notify: &impl Fn()) {
        let mut link = self.link.lock().unwrap();
        if link.generation != generation {
            return;
        }
        let previous_eta = link
            .history
            .latest
            .and_then(|previous| link.charging.remaining_minutes(previous));
        let changed = link.history.record(reading);
        let arrived = link.status != Status::Live;
        link.status = Status::Live;
        link.failure = None;
        let low = link.alert.observe(reading.data).map(Notice::Low);
        let target = link.charging.observe(reading).map(Notice::Target);
        let eta_changed = previous_eta != link.charging.remaining_minutes(reading);
        let volume_rejected = reading.data.phone.volume_rejected;
        link.volume_rejected |= volume_rejected;
        let alert = low.or(target);
        if alert.is_some() {
            link.pending_alert = alert;
        }
        drop(link);
        if changed || arrived || alert.is_some() || eta_changed || volume_rejected {
            notify();
        }
    }

    fn attempt(
        &self,
        device: &Device,
        generation: u64,
        notify: &impl Fn(),
        received: &mut bool,
    ) -> Failure {
        let _winsock = match Winsock::start() {
            Ok(winsock) => winsock,
            Err(error) => return Failure::Adapter(error.raw_os_error()),
        };
        let socket = match Socket::connect(device.address, || self.current(generation)) {
            Ok(socket) => socket,
            Err(error) => return Failure::Connection(error.raw_os_error()),
        };
        self.update(generation, Status::Waiting, notify);
        let mut framer = Framer::default();
        let mut last_packet = Instant::now();
        let mut buffer = [0; 512];
        let mut apk = None::<ApkTransfer>;
        let mut last_progress = Instant::now();
        while self.current(generation) && last_packet.elapsed() < STALE_AFTER {
            let (command, volume, package) = {
                let mut link = self.link.lock().unwrap();
                if link.generation != generation {
                    break;
                }
                if apk.is_some() {
                    (None, None, None)
                } else {
                    let command = link.find.take();
                    let volume = link.volume.take();
                    let package = link.apk.take();
                    if let Some(package) = &package {
                        link.last_apk = Some((package.version, Instant::now()));
                        link.apk_sending = true;
                    }
                    (command, volume, package)
                }
            };
            if let Some(command) = command {
                let wire = match command {
                    FindCommand::Play => b"TELIO/FIND\n".as_slice(),
                    FindCommand::Stop => b"TELIO/SILENCE\n".as_slice(),
                };
                if socket.send_command(wire).is_err() {
                    break;
                }
            }
            if let Some(volume) = volume {
                let wire = format!("TELIO/VOLUME|{}|{}\n", volume.stream, volume.percent);
                if socket.send_command(wire.as_bytes()).is_err() {
                    break;
                }
            }
            if let Some(package) = package {
                apk = ApkTransfer::open(&package).ok();
                last_progress = Instant::now();
                if apk.is_none() {
                    self.apk_finished(generation, notify);
                }
            }
            let mut receive_wait = Duration::from_secs(1);
            if let Some(transfer) = &mut apk {
                let bytes = match transfer.part() {
                    Ok(bytes) => bytes,
                    // The stream cannot resume command framing mid-package.
                    Err(_) => break,
                };
                if bytes.is_empty() {
                    apk = None;
                    self.apk_finished(generation, notify);
                } else {
                    match socket.try_send(bytes) {
                        Ok(written) if written > 0 => {
                            transfer.sent(written);
                            last_progress = Instant::now();
                            receive_wait = Duration::ZERO;
                        }
                        Err(error)
                            if error.kind() == io::ErrorKind::WouldBlock
                                && last_progress.elapsed() < APK_STALL =>
                        {
                            receive_wait = Duration::from_millis(25);
                        }
                        _ => break,
                    }
                }
            }
            match socket.read(&mut buffer, receive_wait) {
                Ok(0) => break,
                Ok(length) => {
                    for packet in buffer[..length].iter().filter_map(|&b| framer.push(b)) {
                        *received = true;
                        last_packet = Instant::now();
                        self.record(
                            generation,
                            Reading {
                                at: last_packet,
                                data: packet,
                            },
                            notify,
                        );
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => (),
                Err(_) => break,
            }
        }
        if *received && last_packet.elapsed() < STALE_AFTER {
            Failure::Disconnected
        } else {
            Failure::Data
        }
    }

    fn apk_finished(&self, generation: u64, notify: &impl Fn()) {
        let mut link = self.link.lock().unwrap();
        if link.generation == generation {
            link.apk_sending = false;
            if let Some((_, last_sent)) = &mut link.last_apk {
                *last_sent = Instant::now();
            }
            drop(link);
            notify();
        }
    }

    fn run(&self, notify: &impl Fn()) {
        let mut last_generation = 0;
        let mut retry = Duration::from_secs(3);
        loop {
            let (device, generation) = {
                let link = self.link.lock().unwrap();
                let link = self
                    .changed
                    .wait_while(link, |link| link.device.is_none())
                    .unwrap();
                (link.device.clone().unwrap(), link.generation)
            };
            if generation != last_generation {
                retry = Duration::from_secs(3);
                last_generation = generation;
            }
            self.update(generation, Status::Connecting, notify);
            let mut received = false;
            let failure = self.attempt(&device, generation, notify, &mut received);
            {
                let mut link = self.link.lock().unwrap();
                if link.generation == generation {
                    link.failure = Some(failure);
                }
            }
            if received {
                retry = Duration::from_secs(3);
            }
            self.update(generation, Status::Retrying, notify);
            let link = self.link.lock().unwrap();
            drop(
                self.changed
                    .wait_timeout_while(link, retry, |link| link.generation == generation)
                    .unwrap(),
            );
            retry = (retry * 2).min(Duration::from_secs(20));
        }
    }
}

struct Winsock;

impl Winsock {
    fn start() -> io::Result<Self> {
        let mut data = WSADATA::default();
        let result = unsafe { WSAStartup(0x0202, &mut data) };
        if result == 0 {
            Ok(Self)
        } else {
            Err(io::Error::from_raw_os_error(result))
        }
    }
}

impl Drop for Winsock {
    fn drop(&mut self) {
        unsafe { WSACleanup() };
    }
}

struct Socket(SOCKET);

impl Socket {
    fn connect(address: u64, keep_going: impl Fn() -> bool) -> io::Result<Self> {
        unsafe {
            let socket_handle = socket(AF_BTH.into(), SOCK_STREAM, BTHPROTO_RFCOMM as i32);
            if socket_handle == INVALID_SOCKET {
                return Err(socket_error());
            }
            let socket = Self(socket_handle);
            for option in [SO_BTH_AUTHENTICATE, SO_BTH_ENCRYPT] {
                let enabled = 1u32;
                check(setsockopt(
                    socket.0,
                    SOL_RFCOMM as i32,
                    option as i32,
                    (&enabled as *const u32).cast(),
                    4,
                ))?;
            }
            let mut nonblocking = 1;
            check(ioctlsocket(socket.0, FIONBIO, &mut nonblocking))?;
            let peer = SOCKADDR_BTH {
                addressFamily: AF_BTH,
                btAddr: address,
                serviceClassId: SERVICE,
                port: 0,
            };
            if connect(
                socket.0,
                (&peer as *const SOCKADDR_BTH).cast(),
                size_of::<SOCKADDR_BTH>() as i32,
            ) == 0
            {
                return Ok(socket);
            }
            let error = WSAGetLastError();
            if !matches!(error, WSAEWOULDBLOCK | WSAEINPROGRESS) {
                return Err(io::Error::from_raw_os_error(error));
            }
            let started = Instant::now();
            while keep_going() && started.elapsed() < ATTEMPT_LIMIT {
                let mut write = socket.set();
                let mut failed = socket.set();
                let timeout = TIMEVAL {
                    tv_sec: 0,
                    tv_usec: 500_000,
                };
                if check(select(0, null_mut(), &mut write, &mut failed, &timeout))? > 0 {
                    let mut error = 0i32;
                    let mut length = size_of::<i32>() as i32;
                    check(getsockopt(
                        socket.0,
                        SOL_SOCKET,
                        SO_ERROR,
                        (&mut error as *mut i32).cast(),
                        &mut length,
                    ))?;
                    return if error == 0 && write.fd_count != 0 {
                        Ok(socket)
                    } else {
                        Err(io::Error::from_raw_os_error(if error == 0 {
                            WSAECONNREFUSED
                        } else {
                            error
                        }))
                    };
                }
            }
        }
        Err(io::ErrorKind::TimedOut.into())
    }

    fn set(&self) -> FD_SET {
        let mut set = FD_SET {
            fd_count: 1,
            ..Default::default()
        };
        set.fd_array[0] = self.0;
        set
    }

    fn read(&self, buffer: &mut [u8], wait: Duration) -> io::Result<usize> {
        let mut read = self.set();
        let timeout = TIMEVAL {
            tv_sec: wait.as_secs() as i32,
            tv_usec: wait.subsec_micros() as i32,
        };
        unsafe {
            if check(select(0, &mut read, null_mut(), null_mut(), &timeout))? == 0 {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            Ok(check(recv(self.0, buffer.as_mut_ptr(), buffer.len() as i32, 0))? as usize)
        }
    }

    fn try_send(&self, bytes: &[u8]) -> io::Result<usize> {
        Ok(check(unsafe { send(self.0, bytes.as_ptr(), bytes.len() as i32, 0) })? as usize)
    }

    fn send_command(&self, mut bytes: &[u8]) -> io::Result<()> {
        let started = Instant::now();
        while !bytes.is_empty() && started.elapsed() < Duration::from_secs(2) {
            let mut ready = self.set();
            let timeout = TIMEVAL {
                tv_sec: 0,
                tv_usec: 250_000,
            };
            unsafe {
                if check(select(0, null_mut(), &mut ready, null_mut(), &timeout))? == 0 {
                    continue;
                }
                let written = check(send(self.0, bytes.as_ptr(), bytes.len() as i32, 0))? as usize;
                if written == 0 {
                    break;
                }
                bytes = &bytes[written..];
            }
        }
        if bytes.is_empty() {
            Ok(())
        } else {
            Err(io::ErrorKind::WriteZero.into())
        }
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        unsafe { closesocket(self.0) };
    }
}

fn check(result: i32) -> io::Result<i32> {
    if result == SOCKET_ERROR {
        Err(socket_error())
    } else {
        Ok(result)
    }
}

fn socket_error() -> io::Error {
    // Winsock maintains a separate per-thread error value.
    io::Error::from_raw_os_error(unsafe { WSAGetLastError() })
}
