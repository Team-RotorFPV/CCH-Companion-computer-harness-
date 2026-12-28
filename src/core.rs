use super::*;
use link::{Link, Params};
use std::os::unix::process::CommandExt;
use std::time::{Duration, Instant};

pub struct Process(Child, u64, bool);
impl Process {
    pub fn new(cmd: &mut Command) -> Result<Self> {
        cmd.process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit());
        Self::spawn(cmd)
    }
    pub fn spawn(cmd: &mut Command) -> Result<Self> {
        unsafe {
            cmd.pre_exec(|| {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        Ok(Self(cmd.spawn()?, 3, false))
    }
    pub fn running(&mut self) -> bool {
        matches!(self.0.try_wait(), Ok(None))
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        let group = -(self.0.id() as i32);
        unsafe {
            libc::kill(group, if self.2 { libc::SIGINT } else { libc::SIGTERM });
        }
        for _ in 0..self.1 * 10 {
            if !self.running() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        unsafe {
            libc::kill(group, libc::SIGKILL);
        }
        let _ = self.0.wait();
    }
}

#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Profile {
    pub profile: String,
    pub drone: String,
    pub sys: u8,
    pub links: Vec<String>,
    pub routes: Vec<String>,
    pub apps: Vec<String>,
    pub managed: Vec<String>,
    pub baseline: Params,
    pub parent: String,
    pub inherit: Vec<String>,
    pub full: bool,
    pub signed: bool,
    pub network: String,
    pub loss_seconds: u64,
    pub failover: String,
    pub retry_seconds: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct App {
    directory: String,
    command: Vec<String>,
    #[serde(default)]
    routes: Vec<String>,
    #[serde(default)]
    automatic: bool,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    requires: Vec<String>,
    #[serde(default)]
    restart_limit: u8,
    #[serde(default)]
    restart_delay: u64,
    #[serde(default)]
    delay_ms: u64,
    #[serde(default)]
    stop_seconds: u64,
    #[serde(default)]
    interrupt: bool,
    /// The program knows how to join a vehicle that is already flying.
    #[serde(default)]
    while_armed: bool,
}
fn valid(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
        && s != "."
        && s != ".."
}
fn manifest(id: &str) -> Result<App> {
    ensure!(valid(id), "Invalid program name");
    let a: App = serde_json::from_slice(
        &fs::read(format!("apps/{id}.json")).context("Install program manifest first")?,
    )?;
    ensure!(
        a.command.first().is_some_and(|s| s.starts_with('/'))
            && std::path::Path::new(&a.directory).is_dir()
            && std::path::Path::new(&a.directory).is_absolute()
            && fs::metadata(&a.command[0]).is_ok_and(|m| {
                use std::os::unix::fs::PermissionsExt;
                m.is_file() && m.permissions().mode() & 0o111 != 0
            }),
        "Invalid program or directory"
    );
    Ok(a)
}
fn routes(p: &Profile) -> Result<Vec<String>> {
    let mut r = p.routes.clone();
    for a in &p.apps {
        r.extend(manifest(a)?.routes)
    }
    r.sort();
    r.dedup();
    let mut seen = std::collections::HashSet::new();
    for id in &p.apps {
        let app = manifest(id)?;
        for dep in app.requires {
            ensure!(seen.contains(&dep), "Place dependency {dep} before {id}");
            if app.automatic {
                ensure!(
                    manifest(&dep)?.automatic,
                    "Automatic dependency {dep} must start automatically"
                )
            }
        }
        seen.insert(id.clone());
    }
    let mut listeners = 0;
    for route in &r {
        if let Some(port) = route.strip_prefix("listen:") {
            listeners += 1;
            ensure!(
                port.parse::<u16>()? >= 1024 && listeners <= 1,
                "Invalid or duplicate TCP listener"
            );
            continue;
        }
        let (mode, addr) = route
            .split_once(':')
            .context("Use udp:IP:port, tcp:IP:port or listen:port")?;
        ensure!(
            matches!(mode, "udp" | "tcp") && addr.parse::<std::net::SocketAddrV4>()?.port() != 0,
            "Invalid endpoint"
        );
        ensure!(
            !p.links.contains(route),
            "Destination duplicates controller endpoint"
        )
    }
    Ok(r)
}
#[derive(Default, Serialize, Deserialize, Clone)]
struct State {
    active: String,
    profiles: BTreeMap<String, Profile>,
    drones: BTreeMap<String, String>,
    resume: bool,
    pending: String,
    #[serde(default)]
    undo: Params,
    #[serde(default)]
    rollback_started: bool,
}
fn save(path: &str, v: &impl Serialize) -> Result<()> {
    use std::io::Write;
    let temp = format!("{path}.tmp");
    let mut f = fs::File::create(&temp)?;
    f.write_all(&serde_json::to_vec_pretty(v)?)?;
    f.sync_all()?;
    fs::rename(temp, path)?;
    fs::File::open(
        std::path::Path::new(path)
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(std::path::Path::new(".")),
    )?
    .sync_all()?;
    Ok(())
}
#[derive(Default)]
pub struct Manager {
    preview: Option<(String, String, Params)>,
    state: State,
    programs: BTreeMap<String, Process>,
    terminals: BTreeMap<String, terminal::Terminal>,
    link: Option<Link>,
    notice: String,
    recovering: Option<Instant>,
    boot_retry: Option<Instant>,
    last_tick: Option<Instant>,
    restarts: BTreeMap<String, (u8, Instant)>,
    switches: u64,
}
fn reviewed(expected: &Value, submitted: &Value) -> bool {
    // Browsers serialize integral floats as integers. Compare at MAVLink precision.
    type Review = BTreeMap<String, [f32; 2]>;
    match (
        serde_json::from_value::<Review>(expected.clone()),
        serde_json::from_value::<Review>(submitted.clone()),
    ) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}
fn guide_for(params: &Params, uid: &str) -> &'static str {
    if params.contains_key("FLTMODE1") {
        if uid.ends_with("-040703ff") && params.contains_key("RTL_ALT_M") {
            return include_str!("readonly.txt");
        }
        if uid.ends_with("-04060380") && params.contains_key("RTL_ALT") {
            return include_str!("readonly-4.6.3.txt");
        }
    }
    ""
}
fn readonly(guide: &str, name: &str) -> bool {
    guide.lines().any(|n| n == name)
}
fn diff(p: &Profile, live: &Params, guide: &str) -> Result<Value> {
    ensure!(!p.baseline.is_empty(), "Capture defaults first");
    let mut changes = BTreeMap::new();
    let keys = if p.full {
        p.baseline.keys().collect::<Vec<_>>()
    } else {
        p.managed.iter().collect()
    };
    for k in keys {
        if readonly(guide, k) {
            continue;
        }
        let &(want, t) = p.baseline.get(k).context("Unknown managed parameter")?;
        let &(current, actual) = live.get(k).with_context(|| format!("{k} unavailable"))?;
        if current == want && t == actual {
            continue;
        }
        ensure!(
            t == actual && matches!(t, 2 | 4 | 6 | 9),
            "Incompatible parameter {k}"
        );
        ensure!(
            match t {
                2 => (-128.0..=127.0).contains(&want),
                4 => (-32768.0..=32767.0).contains(&want),
                6 => want.abs() <= 16777216.0,
                9 => want.is_finite(),
                _ => false,
            } && (t == 9 || want.fract() == 0.),
            "Out of supported range for {k}"
        );
        if current != want {
            changes.insert(k, [current, want]);
        }
    }
    Ok(json!(changes))
}
impl State {
    fn effective(&self, id: &str) -> Result<Profile> {
        let mut p = self
            .profiles
            .get(id)
            .context("Select a saved profile/drone")?
            .clone();
        if !p.inherit.is_empty() {
            let parent = self
                .profiles
                .get(&format!("{}/{}", p.profile, p.parent))
                .context("Missing parent drone in this profile")?;
            ensure!(
                p.drone != parent.drone && parent.inherit.is_empty(),
                "Choose an independent parent drone"
            );
            for k in &p.inherit {
                match k.as_str() {
                    "apps" => p.apps = parent.apps.clone(),
                    "routes" => p.routes = parent.routes.clone(),
                    "managed" => {
                        p.managed = parent.managed.clone();
                        p.full = parent.full;
                    }
                    "links" => p.links = parent.links.clone(),
                    "network" => p.network = parent.network.clone(),
                    _ => bail!("Unknown inherited field: {k}"),
                }
            }
        }
        ensure!(
            !p.links.is_empty() && (p.network.is_empty() || valid(&p.network)),
            "Missing connection or invalid network name"
        );
        ensure!(
            matches!(p.failover.as_str(), "" | "manual" | "ground" | "always"),
            "Invalid failover policy"
        );
        Ok(p)
    }
}
fn host(request: &Value) -> Result<Value> {
    use std::os::unix::net::UnixStream;
    let mut channel =
        UnixStream::connect("/run/rotor-host.sock").context("Rotor host socket unavailable")?;
    channel.set_read_timeout(Some(Duration::from_secs(80)))?;
    writeln!(channel, "{}", request)?;
    channel.shutdown(std::net::Shutdown::Write)?;
    let result: Value = serde_json::from_reader(channel.take(131072))?;
    if let Some(e) = result["error"].as_str() {
        bail!("{e}")
    }
    Ok(result)
}
impl Manager {
    pub fn tick(&mut self) {
        let now = Instant::now();
        if self
            .last_tick
            .is_some_and(|t| now.duration_since(t) < Duration::from_millis(400))
        {
            return;
        }
        self.last_tick = Some(now);
        if self.boot_retry.is_some_and(|t| now >= t) {
            self.boot_retry = None;
            if let Err(e) = self.action(json!({"op":"resume","id":self.state.active})) {
                self.notice = format!("Resume failed: {e}");
                if self.link.is_none() {
                    self.boot_retry = Some(Instant::now() + Duration::from_secs(15));
                }
            }
            return;
        }
        if self.link.is_none() && self.recovering.is_none() {
            return;
        }
        let Some(p) = self.state.profiles.get(&self.state.active) else {
            return;
        };
        if let Some(l) = self.link.as_mut() {
            if l.healthy(if p.loss_seconds == 0 {
                5
            } else {
                p.loss_seconds.clamp(2, 60)
            }) {
                self.recovering = None;
                if !l.armed {
                    if !self.programs.is_empty() {
                        self.supervise()
                    }
                }
                return;
            }
            if p.failover == "manual" || (l.armed && p.failover != "always") {
                self.notice = "Heartbeat lost. Automatic switching disabled by policy".into();
                return;
            }
        }
        let Ok(mut p) = self.state.effective(&self.state.active) else {
            return;
        };
        if let Some(l) = self.link.as_mut() {
            if let Some(i) = p.links.iter().position(|s| s == &l.via) {
                let n = p.links.len();
                p.links.rotate_left((i + 1) % n)
            }
            self.link = None;
            self.recovering = Some(now);
        }
        if self.recovering.is_some_and(|t| now >= t) {
            let result = (|| -> Result<Link> {
                let expected = self
                    .state
                    .drones
                    .get(&p.drone)
                    .context("No paired controller")?;
                Link::find(&p, &routes(&p)?, expected, p.failover == "always")
            })();
            match result {
                Ok(mut l) => {
                    if p.failover != "always"
                        && let Err(e) = routes(&p).and_then(|r| l.publish(&r))
                    {
                        self.notice = e.to_string();
                        return;
                    }
                    self.link = Some(l);
                    self.switches += 1;
                    self.notice = "Controller reconnected. No parameters written".into();
                    self.recovering = None;
                }
                Err(e) => {
                    self.notice = format!("Waiting for paired controller: {e}");
                    self.recovering =
                        Some(Instant::now() + Duration::from_secs(p.retry_seconds.clamp(3, 300)))
                }
            }
        }
    }
    fn supervise(&mut self) {
        let exited: Vec<_> = self
            .programs
            .iter_mut()
            .filter_map(|(a, c)| (!c.running()).then_some(a.clone()))
            .collect();
        for name in exited {
            let Ok(a) = manifest(&name) else { continue };
            if a.restart_limit == 0 {
                self.notice = format!("Program {name} exited. Restart manually.");
                self.programs.remove(&name);
                continue;
            }
            let (count, next) = self.restarts.entry(name.clone()).or_insert((
                0,
                Instant::now() + Duration::from_secs(a.restart_delay.clamp(1, 300)),
            ));
            if *count >= a.restart_limit {
                self.notice = format!("Program {name} exited. Restart limit reached.");
                self.programs.remove(&name);
                continue;
            }
            if Instant::now() < *next {
                continue;
            }
            *count += 1;
            *next = Instant::now() + Duration::from_secs(a.restart_delay.clamp(1, 300));
            let Ok(p) = self.state.effective(&self.state.active) else {
                return;
            };
            if let Err(e) = self.start(&p, &name) {
                self.notice = format!("Restart {name}: {e}")
            }
        }
    }
    pub fn load() -> Result<Self> {
        let mut m = Self::default();
        if fs::exists("state.json")? {
            m.state = serde_json::from_slice(&fs::read("state.json")?)?
        }
        if m.state.resume && !m.state.active.is_empty() && m.state.pending.is_empty() {
            if let Err(e) = m.action(json!({"op":"resume","id":m.state.active})) {
                m.notice = format!("Resume failed: {e}");
                if m.link.is_none() {
                    m.boot_retry = Some(Instant::now() + Duration::from_secs(15));
                }
            }
        }
        Ok(m)
    }
    fn commit(&mut self, s: State) -> Result<()> {
        save("state.json", &s)?;
        self.state = s;
        Ok(())
    }
    fn clear_programs(&mut self) {
        if let Ok(p) = self.state.effective(&self.state.active) {
            for name in p.apps.iter().rev() {
                self.programs.remove(name);
            }
        }
        self.programs.clear();
        self.terminals.clear();
    }
    fn stop(&mut self) -> Result<()> {
        if let Some(l) = self.link.as_mut() {
            l.disarmed()?;
        }
        ensure!(
            self.recovering.is_none() || self.programs.is_empty(),
            "Wait for paired controller before stopping running programs"
        );
        self.boot_retry = None;
        self.recovering = None;
        self.restarts.clear();
        self.clear_programs();
        self.link = None;
        Ok(())
    }
    fn start(&mut self, p: &Profile, id: &str) -> Result<()> {
        ensure!(p.apps.iter().any(|a| a == id), "Program not assigned");
        let a = manifest(id)?;
        let l = self
            .link
            .as_mut()
            .context("Resume the selected profile first")?;
        let check = if a.while_armed {
            Link::verify_flying
        } else {
            Link::verify
        };
        check(l)?;
        ensure!(
            !self.programs.get_mut(id).is_some_and(Process::running),
            "Already running"
        );
        for dep in &a.requires {
            ensure!(
                self.programs.get_mut(dep).is_some_and(Process::running),
                "Start {dep} before {id}"
            )
        }
        if a.delay_ms > 0 {
            std::thread::sleep(Duration::from_millis(a.delay_ms.min(10000)));
            check(l)?;
        }
        let mut cmd = Command::new(&a.command[0]);
        cmd.env("TERM", "xterm-256color")
            .args(&a.command[1..])
            .current_dir(a.directory)
            .envs(a.env);
        let (mut proc, terminal) = terminal::Terminal::spawn(&mut cmd)?;
        self.terminals.insert(id.into(), terminal);
        proc.1 = if a.stop_seconds > 0 {
            a.stop_seconds.min(30)
        } else {
            3
        };
        proc.2 = a.interrupt;
        self.programs.insert(id.into(), proc);
        Ok(())
    }
    fn status(&mut self) -> Value {
        let s = &self.state;
        let apps: Vec<_> = self
            .programs
            .iter_mut()
            .filter_map(|(a, c)| c.running().then_some(a))
            .collect();
        let via = self
            .link
            .as_mut()
            .and_then(|l| l.router.running().then_some(l.via.clone()));
        let profiles:Vec<_>=s.profiles.iter().map(|(k,p)|json!({"id":k,"count":p.baseline.len(),"managed":p.managed.len(),"apps":p.apps})).collect();

        json!({"terminals":self.terminals.keys().collect::<Vec<_>>(),"profiles":profiles,"reconnecting":self.recovering.is_some(),"switches":self.switches,"heartbeat_ms":self.link.as_ref().map(Link::age),"armed":self.link.as_ref().map(|l|l.armed),"drones":s.drones,"active":s.active,"router":via,"running":apps,"resume":s.resume,"pending":s.pending,"rollback_started":s.rollback_started,"can_undo":!s.undo.is_empty(),"notice":self.notice,"host":fs::read_to_string("/etc/hostname").unwrap_or_default().trim()})
    }
    pub fn action(&mut self, v: Value) -> Result<Value> {
        let op = v["op"].as_str().context("Missing operation")?;
        if op == "status" {
            return Ok(self.status());
        }
        if op == "terminal" {
            ensure!(
                v["id"].as_str() == Some(self.state.active.as_str()),
                "Profile changed. Reopen the program terminal."
            );
            let app = v["app"].as_str().context("Choose a program")?;
            let term = self
                .terminals
                .get_mut(app)
                .context("Terminal closed. Start this program first.")?;
            let running = self.programs.get_mut(app).is_some_and(Process::running);
            return term.exchange(&v, running);
        }
        let mut s = self.state.clone();
        let id = v["id"].as_str().unwrap_or(&s.active).to_owned();
        let ok = json!({"ok":true});
        if !s.pending.is_empty() {
            ensure!(
                matches!(
                    op,
                    "show" | "raw" | "backups" | "export" | "inventory" | "test" | "stop" | "host"
                ) || (id == s.pending
                    && (matches!(op, "undo_diff" | "undo" | "diff")
                        || (!s.rollback_started && matches!(op, "activate" | "restore")))),
                "Resolve the incomplete switch to {} first",
                s.pending
            );
        }
        match op {
            "host" => {
                let request = &v["data"];
                let action = request["action"].as_str().context("Host action required")?;
                ensure!(
                    matches!(
                        action,
                        "status"
                            | "stage"
                            | "confirm"
                            | "cancel"
                            | "uart-plan"
                            | "uart-apply"
                            | "recovery"
                            | "logs"
                    ),
                    "Unknown action"
                );
                if action == "logs" && std::env::var("ROTOR_SITL").as_deref() == Ok("1") {
                    use std::io::{Seek, SeekFrom};
                    let mut lines = String::new();
                    for name in ["sitl.log", "rotor.log"] {
                        let Ok(mut file) = fs::File::open(format!("../{name}")) else {
                            continue;
                        };
                        if !file.metadata()?.is_file() {
                            continue;
                        }
                        let start = file.metadata()?.len().saturating_sub(8192);
                        file.seek(SeekFrom::Start(start))?;
                        let mut buf = vec![];
                        file.take(8192).read_to_end(&mut buf)?;
                        lines.push_str(&format!("{name}\n{}\n", String::from_utf8_lossy(&buf)))
                    }
                    if lines.is_empty() {
                        lines.push_str("No simulator log entries yet.")
                    }
                    return Ok(json!({"lines":lines}));
                }
                if matches!(action, "stage" | "uart-apply" | "recovery") {
                    ensure!(
                        self.link.is_none()
                            && self.recovering.is_none()
                            && self.boot_retry.is_none(),
                        "Stop services before changing host configuration"
                    )
                }
                return host(request);
            }
            "inventory" => {
                let read = |file: &str| {
                    fs::read_to_string(file)
                        .unwrap_or_default()
                        .trim_matches(char::from(0))
                        .trim()
                        .to_owned()
                };
                let list = |dir: &str, prefix: &str| -> Vec<String> {
                    fs::read_dir(dir)
                        .into_iter()
                        .flatten()
                        .flatten()
                        .map(|e| e.file_name().to_string_lossy().into_owned())
                        .filter(|s| s.starts_with(prefix))
                        .collect()
                };
                let net = Command::new("ip")
                    .args(["-br", "address"])
                    .output()
                    .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                    .unwrap_or_default();
                let mut apps = BTreeMap::new();
                let mut invalid = BTreeMap::new();
                for file in list("apps", "") {
                    if let Some(name) = file.strip_suffix(".json") {
                        let a = match manifest(name) {
                            Ok(a) => a,
                            Err(e) => {
                                invalid.insert(name.to_owned(), e.to_string());
                                continue;
                            }
                        };
                        apps.insert(name.to_owned(),json!({"automatic":a.automatic,"routes":a.routes,"requires":a.requires}));
                    }
                }
                let mut serial: Vec<_> = list("/dev", "tty")
                    .into_iter()
                    .filter(|n| {
                        ["ttyAMA", "ttyUSB", "ttyACM", "ttyS", "ttyTHS"]
                            .iter()
                            .any(|k| n.starts_with(k))
                    })
                    .map(|n| format!("/dev/{n}"))
                    .collect();
                serial.extend(
                    list("/dev/serial/by-id", "")
                        .iter()
                        .map(|n| format!("/dev/serial/by-id/{n}")),
                );
                serial.sort();
                let presets:Vec<_>=s.profiles.iter().map(|(key,p)|json!({"name":key,"links":p.links,"sys":p.sys,"managed":p.managed,"parent":p.parent})).collect();
                return Ok(
                    json!({"board":read("/proc/device-tree/model"),"architecture":std::env::consts::ARCH,
                    "os":read("/etc/os-release").lines().next(),"interfaces":list("/sys/class/net",""),
                    "addresses":net,"serial":serial,"invalid":invalid,"apps":apps,"presets":presets,
                    "sitl":std::env::var("ROTOR_SITL").as_deref()==Ok("1")}),
                );
            }
            "boot" => {
                s.resume = v["resume"].as_bool().context("Specify resume boolean")?;
                if !s.resume {
                    self.boot_retry = None;
                }
                self.commit(s)?;
                return Ok(ok);
            }
            "stop" => {
                self.stop()?;
                return Ok(ok);
            }
            "save" | "discover" | "probe" => {
                let mut p: Profile = serde_json::from_value(v["data"].clone())?;
                ensure!(
                    valid(&p.profile) && valid(&p.drone) && p.sys != 0,
                    "Supply profile and drone identifiers, system ID and link"
                );
                let key = format!("{}/{}", p.profile, p.drone);
                let existing = s.profiles.contains_key(&key);
                ensure!(
                    !existing || v["create"] != true,
                    "This drone already has that profile. Select Configure to edit it."
                );
                ensure!(
                    p.managed.iter().all(|k| valid(k) && k.len() <= 16),
                    "Use exact parameter names up to 16 bytes"
                );
                ensure!(
                    p.apps
                        .iter()
                        .collect::<std::collections::HashSet<_>>()
                        .len()
                        == p.apps.len(),
                    "Duplicate program"
                );
                ensure!(
                    (self.link.is_none() && self.recovering.is_none())
                        || (s.active != key
                            && !s
                                .profiles
                                .get(&s.active)
                                .is_some_and(|a| a.profile == p.profile && a.parent == p.drone)),
                    "Stop services before editing active connections"
                );
                p.baseline = s
                    .profiles
                    .get(&key)
                    .map(|p| p.baseline.clone())
                    .unwrap_or_default();
                s.profiles.insert(key.clone(), p);
                for k in s.profiles.keys() {
                    let resolved = s.effective(k)?;
                    if k == &key {
                        routes(&resolved)?;
                    }
                }
                let resolved = s.effective(&key)?;
                let signature = json!([
                    key,
                    resolved.links,
                    resolved.sys,
                    resolved.signed,
                    resolved.network
                ])
                .to_string();
                if matches!(op, "discover" | "probe") {
                    ensure!(
                        self.link.is_none() && self.recovering.is_none(),
                        "Stop active services before reading a different connection."
                    );
                    if !resolved.network.is_empty() {
                        host(&json!({"action":"apply","name":resolved.network}))?;
                    }
                    let expected = s
                        .drones
                        .get(&resolved.drone)
                        .map(String::as_str)
                        .unwrap_or("");
                    if op == "probe" {
                        let mut paired = expected.to_owned();
                        let mut checks = Vec::new();
                        for via in &resolved.links {
                            let mut one = resolved.clone();
                            one.links = vec![via.clone()];
                            match Link::open(&one, &[], &paired) {
                                Ok(l) => {
                                    if let Some((drone, _)) = s
                                        .drones
                                        .iter()
                                        .find(|(d, u)| **d != resolved.drone && **u == l.uid)
                                    {
                                        bail!(
                                            "Controller already paired as {drone}. Select that drone."
                                        );
                                    }
                                    paired = l.uid;
                                    checks.push(json!({"via":via,"ok":true}));
                                }
                                Err(e) => {
                                    if e.to_string().contains("armed") {
                                        return Err(e);
                                    }
                                    checks.push(json!({"via":via,"error":format!("{e:#}")}));
                                }
                            }
                        }
                        return Ok(json!({"checks":checks,"uid":paired}));
                    }
                    let mut link = Link::open(&resolved, &[], expected)?;
                    if let Some((paired, _)) = s
                        .drones
                        .iter()
                        .find(|(d, u)| **d != resolved.drone && **u == link.uid)
                    {
                        bail!(
                            "This controller is registered as {paired}. Choose that drone on the first step."
                        )
                    }
                    let params = link.download()?;
                    link.verify()?;
                    let reply = json!({"baseline":params,"uid":link.uid,"via":link.via});
                    self.preview = Some((signature, link.uid, params));
                    return Ok(reply);
                }
                if let Some(uid) = v["capture_uid"].as_str() {
                    let (sig, paired, params) = self
                        .preview
                        .as_ref()
                        .context("Read the controller again before saving.")?;
                    ensure!(
                        resolved.baseline.is_empty() && sig == &signature && paired == uid,
                        "Connection changed. Read the controller again."
                    );
                    ensure!(
                        s.drones
                            .iter()
                            .all(|(d, u)| (d == &resolved.drone) == (u == paired)),
                        "Controller pairing changed. Read the controller again."
                    );
                    ensure!(
                        resolved.managed.iter().all(|k| params.contains_key(k)),
                        "Choose parameters from the connected controller."
                    );
                    s.drones.insert(resolved.drone, paired.clone());
                    s.profiles.get_mut(&key).unwrap().baseline = params.clone();
                }
                if let Some(changes) = v["edits"].as_object().filter(|m| !m.is_empty()) {
                    let target = s.profiles.get_mut(&key).unwrap();
                    let matched = guide_for(
                        &target.baseline,
                        s.drones
                            .get(&target.drone)
                            .context("Capture defaults first")?,
                    );
                    let old = target.baseline.clone();
                    for (name, input) in changes {
                        ensure!(!readonly(matched, name), "Read-only parameter {name}");
                        let value = input.as_f64().context("Expected numeric parameter")? as f32;
                        let row = target.baseline.get_mut(name).context("Unknown parameter")?;
                        ensure!(
                            value.is_finite() && (row.1 == 9 || value.fract() == 0.),
                            "Invalid value for {name}"
                        );
                        row.0 = value;
                    }
                    backup(&key, &old)?;
                }
                self.commit(s)?;
                self.preview = None;
                return Ok(json!({"id":key}));
            }
            _ => {}
        }
        let p = s.effective(&id)?;
        let expected = s.drones.get(&p.drone).cloned().unwrap_or_default();
        match op {
            "backups" => {
                let mut files = history(&id)?;
                files.reverse();
                return Ok(json!({"files":files}));
            }
            "revert" => {
                let file = v["file"].as_str().context("Select backup")?;
                ensure!(history(&id)?.iter().any(|f| f == file), "Unknown backup");
                let old: Params = serde_json::from_slice(&fs::read(format!("backups/{file}"))?)?;
                ensure!(
                    !old.is_empty()
                        && old.iter().all(|(name, (_, kind))| p
                            .baseline
                            .get(name)
                            .is_some_and(|v| v.1 == *kind)),
                    "Backup incompatible with current snapshot"
                );
                backup(&id, &p.baseline)?;
                s.profiles.get_mut(&id).unwrap().baseline = old;
                self.commit(s)?;
                return Ok(ok);
            }
            "show" => {
                let mut result = json!(p);
                match routes(&p) {
                    Ok(r) => result["resolved_routes"] = json!(r),
                    Err(e) => result["program_error"] = json!(e.to_string()),
                }
                return Ok(result);
            }
            "raw" => return Ok(json!(s.profiles[&id])),
            "export" => {
                let lines = p
                    .baseline
                    .iter()
                    .map(|(k, (v, _))| format!("{k},{v}"))
                    .collect::<Vec<_>>();
                return Ok(json!({"params":lines.join("\n")}));
            }
            "import" => {
                let target = s.profiles.get_mut(&id).unwrap();
                backup(&id, &p.baseline)?;
                let mut count = 0;
                for line in v["params"]
                    .as_str()
                    .context("Supply parameter text")?
                    .lines()
                {
                    let line = line.trim();
                    if line.is_empty() || line.starts_with('#') {
                        continue;
                    }
                    let (name, value) = line.split_once(',').context("Expected NAME,value")?;
                    let entry = target
                        .baseline
                        .get_mut(name.trim())
                        .context("Parameter absent from paired snapshot")?;
                    let parsed = value.trim().parse::<f32>()?;
                    if readonly(guide_for(&p.baseline, &expected), name.trim()) {
                        continue;
                    }
                    ensure!(
                        parsed.is_finite() && (entry.1 == 9 || parsed.fract() == 0.),
                        "Invalid value"
                    );
                    entry.0 = parsed;
                    count += 1;
                }
                self.commit(s)?;
                return Ok(json!({"updated":count}));
            }
            "edit" => {
                let target = s.profiles.get_mut(&id).unwrap();
                let k = v["name"].as_str().context("Missing parameter")?;
                let value = v["value"].as_f64().context("Numeric value required")? as f32;
                ensure!(
                    !readonly(guide_for(&p.baseline, &expected), k),
                    "This parameter is read-only"
                );
                if let Some(manage) = v["manage"].as_bool() {
                    ensure!(
                        !target.full && !target.inherit.iter().any(|k| k == "managed"),
                        "Change this selection in profile settings"
                    );
                    target.managed.retain(|key| key != k);
                    if manage {
                        target.managed.push(k.into())
                    }
                }
                let item = target.baseline.get_mut(k).context("Unknown parameter")?;
                ensure!(
                    value.is_finite() && (item.1 == 9 || value.fract() == 0.),
                    "Invalid value"
                );
                backup(&id, &p.baseline)?;
                item.0 = value;
                self.commit(s)?;
                return Ok(ok);
            }
            "fallback" => {
                ensure!(
                    s.active == id && p.links.len() > 1,
                    "Active profile requires at least two links"
                );
                let current = self.link.as_mut().context("No current link")?;
                current.verify()?;
                let mut alternate = p.clone();
                let index = p
                    .links
                    .iter()
                    .position(|k| k == &current.via)
                    .context("Link missing")?;
                alternate.links.rotate_left((index + 1) % p.links.len());
                alternate.links.pop();
                let outputs = routes(&p)?;
                let mut candidate = Link::open(&alternate, &[], &expected)?;
                current.output_off();
                if let Err(e) = candidate.publish(&outputs) {
                    self.link = None;
                    self.recovering = Some(Instant::now());
                    return Err(e);
                }
                self.link = Some(candidate);
                self.switches += 1;
                return Ok(ok);
            }
            "start" | "halt" => {
                ensure!(s.active == id, "Select the active profile");
                let a = v["app"].as_str().context("Program required")?;
                if op == "start" {
                    self.start(&p, a)?;
                    self.restarts.remove(a);
                    self.notice.clear();
                } else {
                    self.link.as_mut().context("No connection")?.disarmed()?;
                    self.programs.remove(a);
                    self.restarts.remove(a);
                }
                return Ok(ok);
            }
            "activate" if s.active == id && s.pending.is_empty() => {
                return Ok(
                    json!({"message":"Already selected. No writes. Use resume to reconnect."}),
                );
            }
            "resume" => ensure!(
                s.active == id && s.pending.is_empty() && self.link.is_none(),
                "Resume requires a stopped, fully activated profile"
            ),
            "activate" | "prepare" | "restore" | "capture" | "diff" | "test" | "undo"
            | "undo_diff" => {}
            _ => bail!("Unknown action"),
        }
        if op == "prepare" {
            ensure!(
                s.active != id && !expected.is_empty() && !p.baseline.is_empty(),
                "Capture the target profile first"
            );
            routes(&p)?;
            self.stop()?;
            return self.action(json!({"op":"diff","id":id}));
        }
        if op == "restore" {
            ensure!(s.active == id, "Restore applies to current profile only")
        }
        let run = matches!(op, "activate" | "restore" | "resume");
        let undo = matches!(op, "undo" | "undo_diff");
        let outputs = if undo {
            ensure!(
                id == s.pending && !s.undo.is_empty() && self.link.is_none(),
                "No interrupted upload with a recovery snapshot"
            );
            vec![]
        } else {
            routes(&p)?
        };
        if run {
            ensure!(
                !expected.is_empty() && !p.baseline.is_empty(),
                "Capture first"
            );
            self.stop()?;
        }
        let mut temp = None;
        let link = if let Some(l) = self.link.as_mut() {
            let compatible = s.effective(&s.active).is_ok_and(|a| {
                a.drone == p.drone
                    && a.sys == p.sys
                    && a.signed == p.signed
                    && a.network == p.network
                    && p.links.contains(&l.via)
            });
            ensure!(
                s.active == id || compatible,
                "Stop the active profile before using a different controller connection."
            );
            l.verify()?;
            l
        } else {
            ensure!(self.recovering.is_none(), "Link recovery is active");
            if !p.network.is_empty() {
                host(&json!({"action":"apply","name":p.network}))?;
            }
            // Resume writes nothing, so it may reconnect a vehicle that is already flying,
            // for example after the companion rebooted in the air.
            temp = Some(if op == "resume" {
                Link::find(&p, &outputs, &expected, true)?
            } else {
                Link::open(&p, if run { &outputs } else { &[] }, &expected)?
            });
            temp.as_mut().unwrap()
        };
        if op == "test" {
            return Ok(json!({"via":link.via,"uid":link.uid,"routes":outputs}));
        }
        if op != "resume" {
            let live = link.download()?;
            if op == "capture" {
                ensure!(
                    v["uid"].as_str() == Some(&link.uid),
                    "Test and confirm controller UID before capture"
                );
                ensure!(
                    !s.drones
                        .iter()
                        .any(|(d, u)| d != &p.drone && u == &link.uid),
                    "Controller already paired under another drone name"
                );
                s.drones.insert(p.drone.clone(), link.uid.clone());
                let count = live.len();
                if !p.baseline.is_empty() {
                    backup(&id, &p.baseline)?;
                }
                s.profiles.get_mut(&id).unwrap().baseline = live;
                self.commit(s)?;
                return Ok(json!({"captured":count}));
            }
            // A retry keeps the first pre-write values, even across a process restart.
            // Never undo unrelated settings or overwrite a third-party change.
            let mut target = p.clone();
            if !s.undo.is_empty() {
                for (name, original) in &s.undo {
                    let current = live.get(name).context("Recovery parameter missing")?;
                    ensure!(
                        current == original || Some(current) == p.baseline.get(name),
                        "{name} changed outside Rotor. Restore the original or requested value before recovery."
                    );
                }
            }
            if undo {
                target.full = false;
                target.managed = s.undo.keys().cloned().collect();
                target.baseline = s.undo.clone();
            }
            let guide = guide_for(&p.baseline, &expected);
            let changes = diff(&target, &live, guide)?;
            if matches!(op, "diff" | "undo_diff") {
                return Ok(changes);
            }
            ensure!(
                reviewed(&changes, &v["changes"]),
                "Live values changed or missing review. Run comparison again"
            );
            let keys = changes.as_object().unwrap();
            if !undo {
                backup(&id, &live)?;
                for key in keys.keys() {
                    s.undo.entry(key.clone()).or_insert(live[key]);
                }
            }
            s.pending = id.clone();
            s.rollback_started = undo;
            self.commit(s.clone())?;
            let link = temp
                .as_mut()
                .context("Recovery requires an exclusive link")?;
            link.verify()?;
            for k in keys.keys() {
                link.write(k, target.baseline[k])
                    .with_context(|| format!("Write failed at {k}. Review recovery options."))?;
            }
            link.verify()?;
            if !keys.is_empty() {
                let after = link.download()?;
                ensure!(
                    diff(&target, &after, guide)?
                        .as_object()
                        .unwrap()
                        .is_empty(),
                    "Final comparison failed. Review recovery options."
                );
                link.verify()?;
            }
            s.pending.clear();
            s.undo.clear();
            s.rollback_started = false;
            if undo {
                s.resume = false;
                self.commit(s)?;
                return Ok(
                    json!({"message":"Previous values verified. Services remain stopped and boot is manual."}),
                );
            }
            s.active = id.clone();
            self.commit(s)?;
            let link = temp.as_mut().context("No router")?;
            link.verify()?;
            link.publish(&outputs)?;
        }
        let armed = temp.as_ref().context("No router")?.armed;
        self.link = temp;
        self.boot_retry = None;
        self.notice.clear();
        if armed {
            self.notice = "Reconnected while armed. Programs were not started.".into();
            return Ok(json!({"selected":id,"routes":outputs,"resumed":true}));
        }
        let startup = (|| -> Result<()> {
            for a in &p.apps {
                if manifest(a)?.automatic {
                    self.start(&p, a)?;
                }
            }
            Ok(())
        })();
        if let Err(e) = startup {
            self.clear_programs();
            return Err(e.context("Profile selected but program startup failed"));
        }
        Ok(json!({"selected":id,"routes":outputs,"resumed":op=="resume"}))
    }
}
fn history(id: &str) -> Result<Vec<String>> {
    let prefix = format!("{}@", id.replace('/', "+"));
    let mut files = vec![];
    for entry in fs::read_dir("backups")? {
        let f = entry?;
        let name = f.file_name().to_string_lossy().to_string();
        if f.file_type()?.is_file() && name.starts_with(&prefix) && name.ends_with(".json") {
            files.push(name)
        }
    }
    files.sort();
    Ok(files)
}
fn backup(id: &str, data: &Params) -> Result<()> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    save(
        &format!("backups/{}@{stamp}.json", id.replace('/', "+")),
        data,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browser_review_accepts_integral_floats_but_rejects_stale_values() {
        let change = json!({"RTL_ALT_M":[15.0,16.0]});
        assert!(reviewed(&change, &json!({"RTL_ALT_M":[15,16]})));
        assert!(!reviewed(&change, &json!({"RTL_ALT_M":[14,16]})));
        assert!(!reviewed(&change, &json!({})));
    }
    #[test]
    fn inherited_fields_follow_parent_but_never_copy_calibration() {
        let mut state = State::default();
        let parent = Profile {
            profile: "Race".into(),
            drone: "One".into(),
            links: vec!["/dev/ttyAMA0:115200".into()],
            baseline: Params::from([("CAL".into(), (1., 9))]),
            signed: true,
            ..Default::default()
        };
        let child = Profile {
            profile: "Race".into(),
            drone: "Two".into(),
            parent: "One".into(),
            inherit: vec!["links".into(), "routes".into()],
            ..Default::default()
        };
        state.profiles.insert("Race/One".into(), parent);
        state.profiles.insert("Race/Two".into(), child);
        state
            .profiles
            .get_mut("Race/One")
            .unwrap()
            .routes
            .push("udp:127.0.0.1:14551".into());
        let c = state.effective("Race/Two").unwrap();
        assert_eq!(c.routes.len(), 1);
        assert!(!c.signed && c.baseline.is_empty());
        state
            .profiles
            .get_mut("Race/One")
            .unwrap()
            .inherit
            .push("links".into());
        assert!(state.effective("Race/Two").is_err());
    }
    #[test]
    fn full_restore_includes_only_changed_compatible_values() {
        let mut p = Profile {
            baseline: Params::from([
                ("A".into(), (3., 9)),
                ("B".into(), (4., 4)),
                ("C".into(), (7., 1)),
            ]),
            ..Default::default()
        };
        let mut live = p.baseline.clone();
        live.insert("B".into(), (2., 4));
        assert_eq!(diff(&p, &live, "").unwrap(), json!({}));
        p.full = true;
        assert_eq!(diff(&p, &live, "").unwrap(), json!({"B":[2.0,4.0]}));
        live.insert("B".into(), (2., 9));
        assert!(diff(&p, &live, "").is_err());
    }
    #[test]
    fn reject_loops_and_conflicting_servers() {
        let route = "udp:127.0.0.1:14550".to_owned();
        let mut p = Profile {
            routes: vec![route.clone()],
            links: vec![route],
            ..Default::default()
        };
        assert!(routes(&p).is_err());
        p.routes = vec!["listen:5660".into(), "listen:5661".into()];
        assert!(routes(&p).is_err());
    }
}
