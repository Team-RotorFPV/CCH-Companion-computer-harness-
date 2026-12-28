use super::*;
use MavMessage::*;
use mavlink::{MAVLinkV2MessageRaw, MavHeader, MavlinkVersion, Message, dialects::common::*};
use std::{
    net::UdpSocket,
    time::{Duration, Instant},
};

pub type Params = BTreeMap<String, (f32, u8)>;
pub struct Link {
    pub router: Process,
    pub armed: bool,
    observing: bool,
    allow_armed: bool,
    signing: Option<mavlink::SigningData>,
    output: Option<Process>,
    reserved: Option<UdpSocket>,
    pub via: String,
    sock: UdpSocket,
    seq: u8,
    sys: u8,
    last: Option<Instant>,
    pub uid: String,
}
fn name(p: &PARAM_VALUE_DATA) -> String {
    String::from_utf8_lossy(&p.param_id[..])
        .trim_end_matches('\0')
        .to_owned()
}
#[derive(Debug)]
struct Armed;
impl std::fmt::Display for Armed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Vehicle armed")
    }
}
impl std::error::Error for Armed {}
impl Link {
    pub fn open(p: &Profile, routes: &[String], expected: &str) -> Result<Self> {
        Self::find(p, routes, expected, false)
    }
    pub fn find(p: &Profile, routes: &[String], expected: &str, recover: bool) -> Result<Self> {
        let mut errors = vec![];
        for via in &p.links {
            match Self::connect(via, p, recover) {
                Ok(mut link) => {
                    ensure!(
                        expected.is_empty() || expected == link.uid,
                        "Controller or firmware mismatch: {}",
                        link.uid
                    );
                    if recover {
                        link.publish(routes)?;
                    }
                    return Ok(link);
                }
                Err(e) if e.is::<Armed>() => return Err(e),
                Err(e) => errors.push(format!("{via}: {e}")),
            }
        }
        bail!("{}", errors.join(" / "))
    }
    fn command() -> Command {
        let bundled = "/usr/lib/rotor/mavlink-routerd";
        let mut cmd = Command::new(if std::path::Path::new(bundled).is_file() {
            bundled
        } else {
            "mavlink-routerd"
        });
        cmd.args(["-c", "router.conf", "-d", "empty"]);
        cmd
    }
    pub fn output_off(&mut self) {
        self.output = None;
    }
    pub fn publish(&mut self, routes: &[String]) -> Result<()> {
        if routes.is_empty() {
            return Ok(());
        }
        let mut cmd = Self::command();
        let mut server = 0;
        for route in routes {
            if let Some(port) = route.strip_prefix("listen:") {
                ensure!(server == 0, "Only one TCP listener allowed");
                server = port.parse::<u16>()?;
                ensure!(server >= 1024, "Choose an unprivileged listener port");
                continue;
            }

            let (mode, addr) = route
                .split_once(':')
                .context("Expected udp:IP:port or tcp:IP:port")?;
            let addr = addr.parse::<std::net::SocketAddrV4>()?;
            ensure!(addr.port() > 0, "Invalid destination");
            cmd.arg(match mode {
                "udp" => "-e",
                "tcp" => "-p",
                _ => bail!("Unsupported endpoint"),
            })
            .arg(addr.to_string());
        }

        let port = self
            .reserved
            .take()
            .context("Output already connected")?
            .local_addr()?;
        cmd.args(["-t", &server.to_string(), &port.to_string()]);
        let mut child = Process::new(&mut cmd)?;
        std::thread::sleep(Duration::from_millis(60));
        ensure!(child.running(), "Output router exited");
        self.output = Some(child);
        Ok(())
    }
    fn connect(via: &str, p: &Profile, recover: bool) -> Result<Self> {
        let sys = p.sys;
        let signing = if p.signed {
            let key: [u8; 32] = fs::read(format!("keys/{}.key", p.drone))?
                .try_into()
                .map_err(|_| anyhow::anyhow!("Signing key must be 32 bytes"))?;
            Some(mavlink::SigningData::from_config(
                mavlink::SigningConfig::new(key, 191, true, false),
            ))
        } else {
            None
        };
        let sock = UdpSocket::bind("127.0.0.1:0")?;
        sock.set_read_timeout(Some(Duration::from_millis(100)))?;
        let reserved = UdpSocket::bind("127.0.0.1:0")?;
        let mut cmd = Self::command();
        cmd.args([
            "-t",
            "0",
            "-e",
            &sock.local_addr()?.to_string(),
            "-e",
            &reserved.local_addr()?.to_string(),
        ]);
        if let Some(addr) = via.strip_prefix("udp:") {
            cmd.arg(addr.parse::<std::net::SocketAddrV4>()?.to_string());
        } else if let Some(addr) = via.strip_prefix("tcp:") {
            cmd.arg("-p")
                .arg(addr.parse::<std::net::SocketAddrV4>()?.to_string());
        } else {
            let (dev, baud) = via.rsplit_once(':').context("Expected /dev/tty...:baud")?;
            let path = fs::canonicalize(dev)?;
            ensure!(
                path.starts_with("/dev")
                    && path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .starts_with("tty")
                    && baud.parse::<u32>()? > 0,
                "Invalid serial device"
            );
            cmd.arg(via);
        }
        let mut l = Self {
            router: Process::new(&mut cmd)?,
            armed: false,
            observing: recover,
            allow_armed: false,
            signing,
            output: None,
            reserved: Some(reserved),
            via: via.into(),
            sock,
            seq: 0,
            sys,
            last: None,
            uid: String::new(),
        };
        l.verify()?;
        l.observing = false;
        Ok(l)
    }
    /// Check the paired controller is still there, armed or not. Nothing is written.
    pub fn verify_flying(&mut self) -> Result<()> {
        self.allow_armed = true;
        let result = self.verify();
        self.allow_armed = false;
        result
    }
    pub fn verify(&mut self) -> Result<()> {
        self.disarmed()?;
        self.send(COMMAND_LONG(COMMAND_LONG_DATA {
            target_system: self.sys,
            target_component: 1,
            command: MavCmd::MAV_CMD_REQUEST_MESSAGE,
            param1: 148.,
            ..Default::default()
        }))?;
        let end = Instant::now() + Duration::from_secs(4);
        while let Some(m) = self.next(end)? {
            if let AUTOPILOT_VERSION(v) = m {
                // Keep existing pairings stable and support UID2-only autopilots.
                let uid = if v.uid != 0 {
                    format!("{:016x}-{:08x}", v.uid, v.flight_sw_version)
                } else {
                    ensure!(
                        v.uid2.iter().any(|&b| b != 0),
                        "Missing controller UID and UID2"
                    );
                    let extended: String = v.uid2.iter().map(|b| format!("{b:02x}")).collect();
                    format!("uid2-{extended}-{:08x}", v.flight_sw_version)
                };
                ensure!(
                    self.uid.is_empty() || self.uid == uid,
                    "Controller identity changed"
                );
                self.uid = uid;
                return Ok(());
            }
        }
        bail!("No AUTOPILOT_VERSION response")
    }
    fn send(&mut self, m: MavMessage) -> Result<()> {
        let mut buf = vec![];
        mavlink::write_v2_msg_signed(
            &mut buf,
            MavHeader {
                system_id: 254,
                component_id: 191,
                sequence: self.seq,
            },
            &m,
            self.signing.as_ref(),
        )?;
        self.seq = self.seq.wrapping_add(1);
        self.sock.send(&buf)?;
        Ok(())
    }
    fn next(&mut self, end: Instant) -> Result<Option<MavMessage>> {
        while Instant::now() < end {
            ensure!(self.router.running(), "Router exited");
            let mut buf = [0; 512];
            let (n, peer) = match self.sock.recv_from(&mut buf) {
                Ok(r) => r,
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                    ) =>
                {
                    if self.observing && self.uid.len() > 0 {
                        return Ok(None);
                    }
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            if n < 12
                || buf[0] != 253
                || buf[2] != self.signing.is_some() as u8
                || n != 12 + buf[1] as usize + 13 * buf[2] as usize
                || !peer.ip().is_loopback()
            {
                continue;
            }
            let mut frame = MAVLinkV2MessageRaw::default();
            frame.as_mut_slice()[..n].copy_from_slice(&buf[..n]);
            if frame.system_id() != self.sys as u32
                || frame.component_id() != 1
                || !frame.has_valid_crc::<MavMessage>()
                || self
                    .signing
                    .as_ref()
                    .is_some_and(|key| !key.verify_signature(&frame))
            {
                continue;
            }
            let Ok(msg) =
                MavMessage::parse(MavlinkVersion::V2, frame.message_id(), frame.payload())
            else {
                continue;
            };
            if let HEARTBEAT(h) = &msg {
                ensure!(
                    h.autopilot == MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                    "Expected ArduPilot"
                );
                self.armed = h.base_mode.bits() & 128 != 0;
                self.sock.connect(peer)?;
                self.last = Some(Instant::now());
                ensure!(self.observing || self.allow_armed || !self.armed, Armed);
            }
            return Ok(Some(msg));
        }
        Ok(None)
    }
    pub fn age(&self) -> u64 {
        self.last
            .map_or(u64::MAX, |t| t.elapsed().as_millis() as u64)
    }
    pub fn healthy(&mut self, timeout: u64) -> bool {
        if !self.router.running() || self.output.as_mut().is_some_and(|c| !c.running()) {
            return false;
        }
        self.observing = true;
        let deadline = Instant::now() + Duration::from_millis(12);
        let result = (|| -> Result<()> {
            self.sock.set_nonblocking(true)?;
            while self.next(deadline)?.is_some() {}
            Ok(())
        })();
        self.observing = false;
        self.sock.set_nonblocking(false).is_ok() && result.is_ok() && self.age() < timeout * 1000
    }
    pub fn disarmed(&mut self) -> Result<()> {
        self.sock.set_nonblocking(true)?;
        let mut buf = [0; 512];
        for _ in 0..4096 {
            if self.sock.recv_from(&mut buf).is_err() {
                break;
            }
        }
        self.sock.set_nonblocking(false)?;
        let end = Instant::now() + Duration::from_secs(4);
        while let Some(msg) = self.next(end)? {
            if matches!(msg, HEARTBEAT(_)) {
                return Ok(());
            }
        }
        ensure!(!self.observing, "No fresh ArduPilot heartbeat");
        bail!("No fresh disarmed ArduPilot heartbeat")
    }
    pub fn download(&mut self) -> Result<Params> {
        self.disarmed()?;
        self.send(PARAM_REQUEST_LIST(PARAM_REQUEST_LIST_DATA {
            target_system: self.sys,
            target_component: 1,
        }))?;
        let mut items = BTreeMap::new();
        let mut count = None;
        let end = Instant::now() + Duration::from_secs(180);
        let mut tries = 0;
        while Instant::now() < end {
            match self.next(Instant::now() + Duration::from_secs(2))? {
                Some(PARAM_VALUE(p)) if p.param_index < p.param_count => {
                    ensure!(
                        *count.get_or_insert(p.param_count) == p.param_count,
                        "Table changed during download"
                    );
                    ensure!(p.param_value.is_finite(), "Nonfinite parameter");
                    items.insert(
                        p.param_index,
                        (name(&p), (p.param_value, p.param_type as u8)),
                    );
                    if items.len() == p.param_count as usize {
                        let all: Params = items.into_values().collect();
                        ensure!(
                            all.len() == p.param_count as usize && !all.contains_key(""),
                            "Duplicate or empty parameter"
                        );
                        return Ok(all);
                    }
                }
                _ => {}
            }
            if self
                .last
                .is_none_or(|t| t.elapsed() > Duration::from_secs(4))
            {
                bail!("Heartbeat lost")
            }
            if tries < 3 && Instant::now() + Duration::from_secs(165 - tries * 15) >= end {
                tries += 1;
                if let Some(total) = count {
                    for i in (0..total).filter(|i| !items.contains_key(i)).take(32) {
                        self.send(PARAM_REQUEST_READ(PARAM_REQUEST_READ_DATA {
                            target_system: self.sys,
                            target_component: 1,
                            param_index: i.try_into()?,
                            ..Default::default()
                        }))?;
                    }
                }
            }
        }
        bail!("Incomplete snapshot: {} values", items.len())
    }
    pub fn write(&mut self, key: &str, (val, kind): (f32, u8)) -> Result<()> {
        self.disarmed()?;
        let ty = match kind {
            2 => MavParamType::MAV_PARAM_TYPE_INT8,
            4 => MavParamType::MAV_PARAM_TYPE_INT16,
            6 => MavParamType::MAV_PARAM_TYPE_INT32,
            9 => MavParamType::MAV_PARAM_TYPE_REAL32,
            _ => bail!("Unsupported parameter type"),
        };
        self.send(PARAM_SET(PARAM_SET_DATA {
            target_system: self.sys,
            target_component: 1,
            param_id: key.into(),
            param_type: ty,
            param_value: val,
        }))?;
        for read in [false, true] {
            if read {
                self.send(PARAM_REQUEST_READ(PARAM_REQUEST_READ_DATA {
                    target_system: self.sys,
                    target_component: 1,
                    param_id: key.into(),
                    param_index: -1,
                }))?;
            }
            let end = Instant::now() + Duration::from_secs(4);
            loop {
                if let PARAM_VALUE(p) = self
                    .next(end)?
                    .context("Missing parameter acknowledgement or readback")?
                {
                    if name(&p) == key {
                        ensure!(
                            p.param_value == val && p.param_type == ty,
                            "{key} rejected or changed"
                        );
                        break;
                    }
                }
            }
        }
        Ok(())
    }
}
