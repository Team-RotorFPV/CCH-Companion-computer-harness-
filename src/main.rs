use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    process::{Child, Command, Stdio},
};
mod auth;
mod core;
mod link;
mod setup;
mod terminal;
use core::{Manager, Process, Profile};

fn main() -> Result<()> {
    let dir = std::env::var("ROTOR_HOME").unwrap_or_else(|_| "/var/lib/rotor".into());
    let addr = format!(
        "127.0.0.1:{}",
        std::env::var("ROTOR_PORT")
            .unwrap_or_else(|_| "8730".into())
            .parse::<u16>()?
    );
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|s| s == "daemon") {
        ensure!(
            unsafe { libc::geteuid() } != 0,
            "Run as an unprivileged user"
        );
        unsafe {
            libc::umask(0o077);
        }
        fs::create_dir_all(&dir)?;
        std::env::set_current_dir(dir)?;
        for d in ["empty", "apps", "backups", "keys"] {
            fs::create_dir_all(d)?;
        }
        let lock = fs::File::create("daemon.lock")?;
        lock.try_lock()?;
        let server = tiny_http::Server::http(&addr).map_err(|e| anyhow::anyhow!("{e}"))?;
        if !fs::exists("token")? {
            let mut buf = [0u8; 32];
            fs::File::open("/dev/urandom")?.read_exact(&mut buf)?;
            fs::write(
                "token",
                buf.iter().map(|x| format!("{x:02x}")).collect::<String>(),
            )?;
        }
        let token = fs::read_to_string("token")?;
        ensure!(token.len() == 64, "Invalid token");
        fs::write("router.conf", "[General]\n")?;
        let (sender, requests) = std::sync::mpsc::sync_channel(16);
        let serve = |server: tiny_http::Server| {
            let tx = sender.clone();
            std::thread::spawn(move || {
                for req in server.incoming_requests() {
                    if tx.send(req).is_err() {
                        break;
                    }
                }
            });
        };
        serve(server);
        if fs::exists("https.addr")? && !fs::exists("dashboard.disabled")? {
            let https = fs::read_to_string("https.addr")?;
            let ssl = tiny_http::SslConfig {
                certificate: fs::read("https.crt")?,
                private_key: fs::read("https.key")?,
            };
            match tiny_http::Server::https(https.trim(), ssl) {
                Ok(server) => serve(server),
                Err(e) => eprintln!("HTTPS disabled: {e}"),
            }
        }
        let mut manager = Manager::load()?;
        let mut login = auth::Auth::default();
        loop {
            manager.tick();
            let Ok(mut req) = requests.recv_timeout(std::time::Duration::from_millis(500)) else {
                continue;
            };
            if matches!(req.url(), "/copter-4.7.3.json" | "/copter-4.6.3.json")
                && req.method() == &tiny_http::Method::Get
                && login.allowed(&req)
                && !fs::exists("dashboard.disabled")?
            {
                let mut response =
                    tiny_http::Response::from_data(if req.url() == "/copter-4.6.3.json" {
                        include_bytes!("copter-4.6.3.json.gz").to_vec()
                    } else {
                        include_bytes!("copter-4.7.3.json.gz").to_vec()
                    });
                for (name, value) in [
                    ("Content-Type", "application/json"),
                    ("Content-Encoding", "gzip"),
                    ("Cache-Control", "private, max-age=86400"),
                ] {
                    response.add_header(tiny_http::Header::from_bytes(name, value).unwrap());
                }
                let _ = req.respond(response);
                continue;
            }
            let asset = match req.url() {
                "/terminal/xterm.js" => Some((
                    "application/javascript",
                    &include_bytes!("vendor/xterm.js")[..],
                )),
                "/terminal/fit.js" => Some((
                    "application/javascript",
                    &include_bytes!("vendor/addon-fit.js")[..],
                )),
                "/font/regular.woff2" => Some((
                    "font/woff2",
                    &include_bytes!("vendor/b612-regular.woff2")[..],
                )),
                "/font/bold.woff2" => {
                    Some(("font/woff2", &include_bytes!("vendor/b612-bold.woff2")[..]))
                }
                "/terminal/xterm.css" => {
                    Some(("text/css", &include_bytes!("vendor/xterm.css")[..]))
                }
                _ => None,
            };
            if let Some((mime, content)) = asset
                && req.method() == &tiny_http::Method::Get
                && !fs::exists("dashboard.disabled")?
            {
                let mut response = tiny_http::Response::from_data(content.to_vec());
                response.add_header(tiny_http::Header::from_bytes("Content-Type", mime).unwrap());
                if mime == "font/woff2" {
                    response.add_header(
                        tiny_http::Header::from_bytes("Cache-Control", "max-age=31536000").unwrap(),
                    );
                }
                let _ = req.respond(response);
                continue;
            }
            let mut cookie = None;
            let (mime, body, code) =
                if matches!(req.url(), "/setup" | "/login" | "/logout" | "/session")
                    && !fs::exists("dashboard.disabled")?
                {
                    let result = login.request(&mut req, &mut cookie);
                    (
                        "application/json",
                        result
                            .unwrap_or_else(|e| json!({"error":e.to_string()}))
                            .to_string(),
                        200,
                    )
                } else if req.url() == "/"
                    && req.method() == &tiny_http::Method::Get
                    && !fs::exists("dashboard.disabled")?
                {
                    (
                        "text/html; charset=utf-8",
                        include_str!("index.html")
                            .replace("%%style%%", include_str!("style.css"))
                            .replace("%%console%%", include_str!("console.html"))
                            .replace("%%wizard%%", include_str!("wizard.html"))
                            .replace("%%script%%", include_str!("wizard.js"))
                            .replace("%%parameters%%", include_str!("parameters.js"))
                            .replace("%%view%%", include_str!("view.js"))
                            .replace("%%network%%", include_str!("network.js"))
                            .replace("%%terminal%%", include_str!("terminal.js")),
                        200,
                    )
                } else if req.url() == "/api"
                    && req.method() == &tiny_http::Method::Post
                    && ((login.allowed(&req) && !fs::exists("dashboard.disabled")?)
                        || (!req.secure()
                            && !req.headers().iter().any(|h| h.field.equiv("Origin"))
                            && req.headers().iter().any(|h| {
                                h.field.equiv("Authorization")
                                    && h.value.as_str() == format!("Bearer {token}")
                            })))
                {
                    let result = (|| -> Result<Value> {
                        let mut b = String::new();
                        req.as_reader().take(1048576).read_to_string(&mut b)?;
                        manager.action(serde_json::from_str(&b)?)
                    })();
                    (
                        "application/json",
                        result
                            .unwrap_or_else(|e| json!({"error":format!("{e:#}")}))
                            .to_string(),
                        200,
                    )
                } else {
                    ("text/plain", "Access denied".into(), 403)
                };
            let mut response = tiny_http::Response::from_string(body).with_status_code(code);
            for (k, v) in [
                ("Content-Type", mime),
                ("Cache-Control", "no-store"),
                ("X-Frame-Options", "DENY"),
                ("X-Content-Type-Options", "nosniff"),
            ] {
                response.add_header(tiny_http::Header::from_bytes(k, v).unwrap());
            }
            if let Some(c) = cookie {
                response.add_header(tiny_http::Header::from_bytes("Set-Cookie", c).unwrap())
            }
            let _ = req.respond(response);
        }
    }
    let token = fs::read_to_string(format!("{dir}/token"))
        .context("Start rotor daemon first or run CLI as service user")?;
    if args.first().is_some_and(|s| s == "token") {
        println!("{token}");
        return Ok(());
    }
    let call = |v: Value| -> Result<Value> {
        let result: Value = ureq::post(format!("http://{addr}/api"))
            .header("Authorization", format!("Bearer {token}"))
            .send_json(v)?
            .body_mut()
            .read_json()?;
        if let Some(e) = result["error"].as_str() {
            bail!("{e}")
        }
        Ok(result)
    };
    let mut line = String::new();
    loop {
        let mut words = args.clone();
        if args.is_empty() {
            println!(
                "Rotor  |  inventory  status  create  save  show  test  capture  diff  activate  restore  undo  stop  resume  start  halt  quit"
            );
            print!("rotor> ");
            std::io::stdout().flush()?;
            line.clear();
            if std::io::stdin().read_line(&mut line)? == 0 {
                break;
            }
            words = line.split_whitespace().map(String::from).collect();
        }
        let Some(op) = words.first() else { continue };
        if op == "quit" {
            break;
        }
        let mut v = json!({"op":op,"id":words.get(1),"app":words.get(2)});
        match op.as_str() {
            "create" => v = setup::create(&call)?,
            "revert" => v["file"] = json!(words.get(2)),
            "host" => {
                v["data"] =
                    serde_json::from_slice(&fs::read(words.get(1).context("host FILE.json")?)?)?
            }
            "import" => {
                v["params"] = json!(fs::read_to_string(
                    words.get(2).context("import ID FILE.param")?
                )?)
            }
            "export" => {
                let result = call(v)?;
                println!("{}", result["params"].as_str().context("No data")?);
                if args.is_empty() { continue } else { break }
            }
            "save" => {
                v["data"] =
                    serde_json::from_slice(&fs::read(words.get(1).context("save FILE.json")?)?)?
            }
            "boot" => {
                ensure!(
                    matches!(words.get(1).map(String::as_str), Some("resume" | "manual")),
                    "boot manual|resume"
                );
                v["resume"] = json!(words[1] == "resume")
            }
            "edit" => {
                v["name"] = json!(words.get(2));
                v["value"] = json!(
                    words
                        .get(3)
                        .context("edit ID PARAM VALUE")?
                        .parse::<f32>()?
                )
            }
            "capture" | "activate" | "restore" | "undo" => {
                let mut review = if op == "capture" {
                    "test"
                } else if op == "undo" {
                    "undo_diff"
                } else {
                    "diff"
                };
                if op == "activate" {
                    let state = call(json!({"op":"status"}))?;
                    let target = words.get(1).context("activate PROFILE/DRONE")?;
                    if state["active"] == *target && state["pending"] == "" {
                        println!("Already selected. No writes. Use resume if stopped.");
                        if args.is_empty() { continue } else { break }
                    }
                    if state["active"] != *target && !state["router"].is_null() {
                        print!("Type stop to stop current services before comparison: ");
                        std::io::stdout().flush()?;
                        line.clear();
                        std::io::stdin().read_line(&mut line)?;
                        if line.trim() != "stop" {
                            if args.is_empty() { continue } else { break }
                        }
                        review = "prepare";
                    }
                }
                let preview = call(json!({"op":review,"id":words.get(1)}))?;
                println!("{}", serde_json::to_string_pretty(&preview)?);
                if op == "capture" {
                    v["uid"] = preview["uid"].clone()
                } else {
                    v["changes"] = preview
                }
                print!("Type {op} to confirm: ");
                std::io::stdout().flush()?;
                line.clear();
                std::io::stdin().read_line(&mut line)?;
                if line.trim() != op {
                    if args.is_empty() { continue } else { break }
                }
            }
            _ => {}
        }
        match call(v) {
            Ok(data) => println!("{}", serde_json::to_string_pretty(&data)?),
            Err(e) if args.is_empty() => eprintln!("{e}"),
            Err(e) => return Err(e),
        }
        if !args.is_empty() {
            break;
        }
    }
    Ok(())
}
