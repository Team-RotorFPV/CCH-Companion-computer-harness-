use super::*;

fn ask(title: &str, default: &str) -> Result<String> {
    print!("{title} [{}] > ", default);
    std::io::stdout().flush()?;
    let mut text = String::new();
    ensure!(std::io::stdin().read_line(&mut text)? > 0, "Cancelled");
    let value = text.trim();
    Ok(if value.is_empty() {
        default.to_string()
    } else {
        value.to_string()
    })
}
fn choose(title: &str, choices: &[String]) -> Result<usize> {
    ensure!(!choices.is_empty(), "No choices available");
    println!("{title}");
    for (i, name) in choices.iter().enumerate() {
        println!("  {}. {}", i + 1, name)
    }
    loop {
        if let Ok(n) = ask("Number", "1")?.parse::<usize>()
            && (1..=choices.len()).contains(&n)
        {
            return Ok(n - 1);
        }
        println!("Choose a listed number.");
    }
}
fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().map(str::to_owned))
        .collect()
}
fn link(inv: &Value) -> Result<String> {
    let mut labels = vec![];
    let mut fixed = vec![];
    if inv["sitl"] == true {
        for (name, port) in [("SITL primary", 14650), ("SITL backup", 14651)] {
            labels.push(name.to_string());
            fixed.push(format!("udp:127.0.0.1:{port}"));
        }
    }
    for device in strings(&inv["serial"]) {
        labels.push(format!("Serial {device}"));
        fixed.push(device);
    }
    labels.extend(["Ethernet UDP listener".into(), "Ethernet TCP client".into()]);
    let n = choose("Select a controller connection", &labels)?;
    if let Some(dev) = fixed.get(n) {
        if dev.starts_with("udp:") {
            return Ok(dev.clone());
        }
        let speeds = [
            "115200", "57600", "921600", "460800", "230400", "1500000", "38400", "9600",
        ]
        .map(String::from);
        return Ok(format!("{dev}:{}", speeds[choose("Baud rate", &speeds)?]));
    }
    let udp = n == fixed.len();
    let ip = if udp {
        ask("Local IPv4 address", "0.0.0.0")?
    } else {
        ask("Controller IPv4 address", "")?
    }
    .parse::<std::net::Ipv4Addr>()?;
    let port = ask("Port", if udp { "14550" } else { "5760" })?.parse::<u16>()?;
    ensure!(port > 0, "Invalid port");
    Ok(format!("{}:{ip}:{port}", if udp { "udp" } else { "tcp" }))
}
pub fn create(call: &impl Fn(Value) -> Result<Value>) -> Result<Value> {
    let inv = call(json!({"op":"inventory"}))?;
    let profile = ask("Profile", "")?;
    let drone = ask("Drone", "")?;
    let sys = ask("System ID", "1")?.parse::<u8>()?;
    let mut links = vec![link(&inv)?];
    if choose("Backup connection", &["Skip".into(), "Add".into()])? == 1 {
        let other = link(&inv)?;
        ensure!(other != links[0], "Choose distinct links");
        links.push(other);
    }
    let mut apps = Vec::new();
    let mut available: Vec<_> = inv["apps"]
        .as_object()
        .into_iter()
        .flat_map(|a| a.keys().cloned())
        .collect();
    while !available.is_empty() {
        let mut options = vec!["Done".to_string()];
        options.extend(available.iter().cloned());
        let n = choose("Programs in launch order", &options)?;
        if n == 0 {
            break;
        }
        apps.push(available.remove(n - 1));
    }
    let mut data = json!({"profile":profile,"drone":drone,"sys":sys,"links":links,"apps":apps});
    let mut save = json!({"op":"save","create":true});
    if choose(
        "Capture parameters now?",
        &["Save connections only".into(), "Read controller".into()],
    )? == 1
    {
        let preview = call(json!({"op":"discover","create":true,"data":data}))?;
        save["capture_uid"] = preview["uid"].clone();
        let params = preview["baseline"].as_object().context("No parameters")?;
        println!("Read {} parameters", params.len());
        match choose(
            "On profile switch",
            &[
                "Keep live values".into(),
                "Choose parameters".into(),
                "Review all writable changes".into(),
            ],
        )? {
            1 => {
                let mut keys = vec![];
                loop {
                    let query = ask("Search parameter or Enter to finish", "")?.to_uppercase();
                    if query.is_empty() {
                        break;
                    }
                    let mut results = vec!["Back".to_owned()];
                    results.extend(
                        params
                            .keys()
                            .filter(|k| k.contains(&query))
                            .take(40)
                            .cloned(),
                    );
                    let i = choose("Matching parameters", &results)?;
                    if i > 0 && !keys.contains(&results[i]) {
                        keys.push(results[i].clone())
                    }
                }
                data["managed"] = json!(keys)
            }
            2 => data["full"] = json!(true),
            _ => {}
        }
    }
    save["data"] = data;
    Ok(save)
}
