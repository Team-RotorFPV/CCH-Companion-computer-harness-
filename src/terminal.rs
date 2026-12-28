use super::*;
use std::{
    collections::VecDeque,
    os::fd::{AsRawFd, FromRawFd},
    os::unix::process::CommandExt,
    sync::{Arc, Mutex},
};

const HISTORY: usize = 65536;
#[derive(Default)]
struct Output {
    data: VecDeque<u8>,
    end: u64,
}

pub struct Terminal {
    master: fs::File,
    generation: String,
    output: Arc<Mutex<Output>>,
}

fn resize(master: &fs::File, cols: u16, rows: u16) -> Result<()> {
    let size = libc::winsize {
        ws_col: cols,
        ws_row: rows,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    if unsafe { libc::ioctl(master.as_raw_fd(), libc::TIOCSWINSZ, &size) } < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

impl Terminal {
    pub fn spawn(cmd: &mut Command) -> Result<(Process, Self)> {
        let (mut master, mut slave) = (0, 0);
        unsafe {
            if libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
            ) < 0
            {
                return Err(std::io::Error::last_os_error().into());
            }
        }
        // Take ownership of both descriptors immediately, including on error paths.
        let master = unsafe { fs::File::from_raw_fd(master) };
        let slave = unsafe { fs::File::from_raw_fd(slave) };
        for fd in [&master, &slave] {
            if unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
                return Err(std::io::Error::last_os_error().into());
            }
        }
        if unsafe { libc::fcntl(master.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) } < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        resize(&master, 100, 28)?;
        cmd.stdin(slave.try_clone()?)
            .stdout(slave.try_clone()?)
            .stderr(slave);
        unsafe {
            cmd.pre_exec(|| {
                // A daemon launched by a background shell can inherit ignored interrupts.
                libc::signal(libc::SIGINT, libc::SIG_DFL);
                libc::signal(libc::SIGQUIT, libc::SIG_DFL);
                if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut nonce = [0u8; 16];
        fs::File::open("/dev/urandom")?.read_exact(&mut nonce)?;
        let generation = nonce.iter().map(|b| format!("{b:02x}")).collect();
        let proc = Process::spawn(cmd)?;
        let output = Arc::new(Mutex::new(Output::default()));
        let weak = Arc::downgrade(&output);
        let mut reader = master.try_clone()?;
        std::thread::Builder::new()
            .name("rotor-pty".into())
            .spawn(move || {
                let mut poll = libc::pollfd {
                    fd: reader.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                };
                let mut buf = [0u8; 8192];
                while weak.strong_count() > 0 {
                    let ready = unsafe { libc::poll(&mut poll, 1, 1000) };
                    if ready == 0 {
                        continue;
                    }
                    if ready < 0
                        && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted
                    {
                        break;
                    }
                    let n = match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => n,
                        Err(e)
                            if matches!(
                                e.kind(),
                                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
                            ) =>
                        {
                            continue;
                        }
                        Err(_) => break,
                    };
                    let Some(shared) = weak.upgrade() else { break };
                    let Ok(mut log) = shared.lock() else { break };
                    let trim = (log.data.len() + n).saturating_sub(HISTORY);
                    log.data.drain(..trim);
                    log.data.extend(&buf[..n]);
                    log.end += n as u64;
                }
            })?;
        Ok((
            proc,
            Self {
                master,
                generation,
                output,
            },
        ))
    }

    pub fn exchange(&mut self, v: &Value, running: bool) -> Result<Value> {
        let same = v["generation"].as_str() == Some(self.generation.as_str());
        let mut written = 0;
        if running && same {
            if let (Some(cols), Some(rows)) = (v["cols"].as_u64(), v["rows"].as_u64()) {
                resize(
                    &self.master,
                    cols.clamp(10, 500) as u16,
                    rows.clamp(2, 200) as u16,
                )?;
            }
            if let Some(data) = v["input"].as_array() {
                ensure!(data.len() <= 4096, "Input too large");
                let bytes: Vec<u8> = serde_json::from_value(v["input"].clone())?;
                written = match self.master.write(&bytes) {
                    Ok(n) => n,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => 0,
                    Err(e) => return Err(e.into()),
                };
            }
        }
        let (bytes, end, truncated) = {
            let log = self
                .output
                .lock()
                .map_err(|_| anyhow::anyhow!("Output unavailable"))?;
            let cursor = if same {
                v["cursor"].as_u64().unwrap_or(0)
            } else {
                0
            };
            let first = log.end - log.data.len() as u64;
            let offset = (cursor.clamp(first, log.end) - first) as usize;
            let bytes = log.data.range(offset..).copied().collect::<Vec<_>>();
            (bytes, log.end, cursor < first)
        };
        Ok(
            json!({"bytes":bytes,"cursor":end,"generation":self.generation,"written":written,"running":running,"truncated":truncated}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_input_from_a_previous_program_instance() {
        let mut command = Command::new("/bin/cat");
        let (_child, mut terminal) = Terminal::spawn(&mut command).unwrap();
        let old = json!({"generation":"previous","input":[65,13]});
        assert_eq!(terminal.exchange(&old, true).unwrap()["written"], 0);
        let current = json!({"generation":terminal.generation,"input":[65,13]});
        assert_eq!(terminal.exchange(&current, true).unwrap()["written"], 2);
        assert_eq!(terminal.exchange(&current, false).unwrap()["written"], 0);
    }
}
