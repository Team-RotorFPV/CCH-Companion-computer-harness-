use super::*;
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use std::time::{Duration, Instant};
use tiny_http::{Method, Request};

#[derive(Default)]
pub struct Auth {
    sessions: BTreeMap<String, Instant>,
    failures: std::collections::VecDeque<Instant>,
}
fn random<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0; N];
    fs::File::open("/dev/urandom")?.read_exact(&mut b)?;
    Ok(b)
}
fn header<'a>(r: &'a Request, k: &'static str) -> &'a str {
    r.headers()
        .iter()
        .find(|h| h.field.equiv(k))
        .map_or("", |h| h.value.as_str())
}
fn sid(r: &Request) -> &str {
    header(r, "Cookie")
        .split(';')
        .find_map(|s| s.trim().strip_prefix("rotor_session="))
        .unwrap_or("")
}
fn local(r: &Request) -> bool {
    !r.secure()
        && header(r, "Host")
            .split(':')
            .next()
            .is_some_and(|h| matches!(h, "localhost" | "127.0.0.1"))
}
impl Auth {
    pub fn allowed(&self, r: &Request) -> bool {
        header(r, "X-Rotor") == "dashboard"
            && self
                .sessions
                .get(sid(r))
                .is_some_and(|t| *t > Instant::now())
    }
    pub fn request(&mut self, r: &mut Request, cookie: &mut Option<String>) -> Result<Value> {
        ensure!(
            header(r, "X-Rotor") == "dashboard" && (r.secure() || local(r)),
            "Use the local dashboard or HTTPS"
        );
        let setup = !fs::exists("password.hash")?;
        if r.url() == "/session" && r.method() == &Method::Get {
            return Ok(json!({"setup":setup,"local":local(r),"authenticated":self.allowed(r)}));
        }
        ensure!(r.method() == &Method::Post, "POST required");
        let secure = if r.secure() { "; Secure" } else { "" };
        if r.url() == "/logout" {
            self.sessions.remove(sid(r));
            *cookie = Some(format!(
                "rotor_session=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0{secure}"
            ));
            return Ok(json!({"ok":true}));
        }
        let now = Instant::now();
        self.failures
            .retain(|t| t.elapsed() < Duration::from_secs(60));
        ensure!(
            self.failures.len() < 5,
            "Too many attempts. Wait a minute and try again."
        );
        ensure!(
            r.body_length().is_some_and(|n| n <= 4096),
            "Invalid request size"
        );
        let input: Value = serde_json::from_reader(r.as_reader().take(4096))?;
        let password = input["password"].as_str().context("Enter your password")?;
        let engine = Argon2::default();
        if r.url() == "/setup" {
            ensure!(
                local(r) && setup,
                "Password setup requires the local dashboard and an unconfigured device"
            );
            ensure!(
                password.chars().count() >= 8 && !password.trim().is_empty(),
                "Use at least eight characters"
            );
            let salt = SaltString::encode_b64(&random::<16>()?)
                .map_err(|_| anyhow::anyhow!("Salt generation failed"))?;
            let hash = engine
                .hash_password(password.as_bytes(), &salt)
                .map_err(|_| anyhow::anyhow!("Could not save password"))?;
            let mut file = fs::File::create_new("password.hash")?;
            file.write_all(hash.to_string().as_bytes())?;
            file.sync_all()?;
            self.sessions.clear();
        } else {
            ensure!(!setup, "Set the password locally first");
            let stored = fs::read_to_string("password.hash")?;
            let hash = PasswordHash::new(&stored)
                .map_err(|_| anyhow::anyhow!("Unreadable password file"))?;
            if engine.verify_password(password.as_bytes(), &hash).is_err() {
                self.failures.push_back(now);
                bail!("Incorrect password.")
            }
        }
        self.failures.clear();
        self.sessions.retain(|_, end| *end > now);
        self.sessions.remove(sid(r));
        let id: String = random::<32>()?.iter().map(|b| format!("{b:02x}")).collect();
        self.sessions
            .insert(id.clone(), now + Duration::from_secs(43200));
        *cookie = Some(format!(
            "rotor_session={id}; Path=/; HttpOnly; SameSite=Strict{secure}"
        ));
        Ok(json!({"ok":true}))
    }
}
