# Rotor 0.6.2

A native Linux companion manager for bench testing with ArduPilot. One service supervises the selected profile, mavlink-routerd and foreground programs. The CLI and browser use the same local API. The daemon and CLI are native Rust. Python 3 runs only for host configuration, recovery offline archives and program registration.

## Install on a 64-bit Raspberry Pi

Copy both files from dist to the Pi. Check that the Pi runs Debian-compatible ARM64 Linux with systemd. The ARM64 package includes its own [MAVLink Router](https://github.com/mavlink-router/mavlink-router). Check for existing services that own the same UART or UDP port. Rotor does not stop those services.

```sh
dpkg --print-architecture
sha256sum -c rotor_0.6.2_arm64.deb.sha256
sudo apt install ./rotor_0.6.2_arm64.deb
systemctl status rotor
sudo -u rotor-svc rotor inventory
```

The checksum checks transfer integrity. The package creates a restricted service account, enables the service and starts in manual mode. No controller writes occur during installation. Service data lives in /var/lib/rotor. Upgrades leave running programs alone until you deliberately restart the service. Do that only on the bench.

On the laptop, forward the loopback dashboard over SSH, replacing the username and hostname.

```sh
ssh -N -L 8730:127.0.0.1:8730 your-user@bablu.local
```

Open http://127.0.0.1:8730 and create a dashboard password on first use. Future visits require only that password. Sign out from the header. Sessions expire after 12 hours or a daemon restart. For a forgotten password, stop the service, move /var/lib/rotor/password.hash to a private backup, restart and set a new password locally. Do not expose this HTTP listener to the LAN. Create /var/lib/rotor/dashboard.disabled to disable the HTML interface. The local API remains available for the CLI.

## First profile

1. Prepare a bench controller with propulsion disconnected. Write the desired parameters in Mission Planner first. The link must already stream MAVLink 2 ArduPilot heartbeats and respond to AUTOPILOT_VERSION with a nonzero UID. The controller component must be 1. Use a private trusted link.
2. Select **New profile**. Choose a saved drone, or register a new one. To share configuration, choose an existing profile with a different drone, then select a parent and check the settings to inherit. Snapshots remain independent.
3. Choose a saved connection or select USB, UART, or Ethernet. For a cable, choose a detected port and speed. Network addresses and ports have separate fields. Add backup links in priority order. Use **Scan devices** after plugging in serial adapters. **Set up Ethernet** suggests an isolated address for review and **Set up GPIO serial** opens the pin and conflict inspector. Confirm a dedicated network to select it in the wizard. Use **Test each link** to check both paths against the same identity before continuing. In the WSL demo choose SITL and the supplied ArduCopter connections.
4. Select **Connect & read parameters**. The preview stays temporary until saved. Select **Restore selected parameters** to filter by category or search and check individual rows. A new read requires a policy selection. Saving a profile without reading the controller defaults to keeping live values unless you explicitly choose a policy. Full restore includes calibration and hardware settings. Review every change.
5. Select installed programs, review their launch order and add any extra destinations. Review and save. If you skipped reading the controller, use **Capture defaults** before activation.
6. Browse saved values to edit individual defaults. **Compare live** shows current and saved values. Changes requiring a reboot or interrupting communications need manual handling.
7. **Review & activate** requests confirmation, backs up the live table, writes differences, checks acknowledgement and readback, compares the table again after writes, then starts automatic programs. A failed write leaves a pending switch and blocks resume. Inspect backups and live values before retrying. Rotor persists the original values before the first write. Use the recovery panel to review a retry or undo. CLI users can run `rotor undo PROFILE/DRONE`. A fresh comparison and confirmation are required. Changes outside the upload are preserved. If another tool changes an affected value to a third value, recovery pauses for manual resolution. Undo keeps saved defaults, disables automatic boot resume and leaves services stopped. Older interrupted uploads without a recovery record can only be retried.
8. While selected, edits through Mission Planner persist. Selecting the same profile makes no writes. **Resume** reconnects a stopped profile without applying defaults. It also works while the vehicle is armed, for example after the companion rebooted in flight: the paired controller is verified and telemetry restored, but no program is started automatically. **Reapply defaults** explicitly restores the selected profile. Switching requires stopping current services before comparison. Cancelling after that point leaves them stopped.
9. Set **After reboot** to resume only after verifying your programs. A boot resume retries unavailable links every 15 seconds until stopped, and reconnects an armed vehicle without starting programs. Stop leaves the selection and boot preference intact. Choose manual boot to prevent automatic startup.

## Parameter guide

For matching ArduCopter 4.7.3 and 4.6.3 snapshots, open **Browse and edit saved values** or choose **Edit** during parameter selection. Search by name, description or option. Choose named values in dropdowns, combine bit flags with checkboxes and review numeric units and limits where available. Read-only settings are skipped during restoration. Check **Restore on activation** to include an individual default. Saving a value leaves the live controller alone. Other firmware versions show raw values without inferred labels.

The dashboard loads the compressed guide locally. To regenerate it, run `python packaging/parameters.py /path/to/ardupilot` from the Rotor root with ArduPilot revision `d9c5097c3d8333435712ffed86bca8ce00c4bb46` or `Copter-4.6.3` and the upstream parameter parser dependencies installed. See packaging/THIRD-PARTY for attribution.

## CLI

Run `sudo -u rotor-svc rotor` for the interactive prompt or use direct commands. Use `create` for guided entry or `save FILE.json` to import or replace a profile definition while retaining its captured baseline. Files must be readable by the service user.

```sh
sudo -u rotor-svc rotor create
sudo -u rotor-svc rotor test AADC/Bablu
sudo -u rotor-svc rotor capture AADC/Bablu
sudo -u rotor-svc rotor show AADC/Bablu
sudo -u rotor-svc rotor diff AADC/Bablu
sudo -u rotor-svc rotor activate AADC/Bablu
sudo -u rotor-svc rotor status
sudo -u rotor-svc rotor boot resume
sudo journalctl -u rotor -f
```

Additional commands include `edit ID NAME VALUE`, `restore ID`, `start ID APP`, `halt ID APP`, `stop`, `resume` and `boot manual`. Capture and writes prompt for confirmation.

## Program integration contract

See [demo.json](examples/demo.json) for a harmless foreground sleep program and [profile.json](examples/profile.json) for the profile format. Use the [integration checklist](examples/PROGRAMS.md) for a teammate or AI agent. Inspect literal Python connections with `rotor-program inspect PATH.py`. Review proposed routes and declare dynamic connections manually. Run `rotor-program check FILE.json` before installing as the service account.

```sh
sudo -u rotor-svc rotor-program install /usr/share/doc/rotor/examples/demo.json
```

Use the filename stem as the app ID. Set directory to an existing accessible working directory. Command is an argument array with the absolute executable first. Use the virtual environment interpreter directly. For ROS setup use a trusted wrapper script that sources the environment then uses exec. Keep the program in the foreground. Automatic is false by default. Do not automatically start programs capable of initiating motion. Each program runs in a private pseudo-terminal. Open Terminal beside the program to interact. Closing the window detaches. Rotor retains the latest 64 KiB in memory until the next launch or service stop. Terminal output replaces journal capture for programs. Dashboard users share the same input and output.

List routes as udp:IP:port or tcp:IP:port. For an app listening on UDP 14552, declare udp:127.0.0.1:14552. Rotor merges and deduplicates these destinations with extra routes, including directed UDP broadcasts. Routes are bidirectional and unfiltered. Use only trusted networks. No TCP server is enabled by default. The router owns the physical port. Never open that same device from the application.

## Link and profile controls

- Profiles default to a five-second heartbeat timeout and automatic switching when last seen disarmed. Manual mode leaves switching to the operator. Always mode explicitly permits recovery while armed. Recovery rotates through links, verifies the paired UID and firmware, then reopens the output router. It does not replay defaults, restart the program, or automatically return to the primary. Each reconnection can interrupt telemetry. Manual fallback requires a fresh disarmed heartbeat and another working link.
- For strict signed management traffic place a raw 32-byte key in /var/lib/rotor/keys/Bablu.key, readable only by rotor-svc, and enable signing on that drone profile. Ensure synchronized clocks. Keys never travel through the dashboard. Routed clients handle their own signing. Rotor does not authenticate or filter arbitrary third-party traffic.
- Destinations may include one listen:5760 TCP server, UDP unicast or directed broadcast, and TCP clients. The listener is exposed on all interfaces. Keep all endpoints on a trusted, isolated network.
- Additional CLI operations include fallback ID, raw ID, backups ID, revert ID FILENAME, import ID FILE.param and export ID. Export writes Mission Planner NAME,value text to stdout. Import only updates known snapshot entries. Revert replaces stored values only. The backup list covers this release's unambiguous filenames. Earlier backups remain on disk.
- Manifests accept env (string map), requires (names of earlier running programs), delay_ms (0–10000), restart_limit (default 0), restart_delay (1–300 seconds), stop_seconds (1–30 seconds), interrupt (SIGINT instead of SIGTERM) and while_armed (default false). A program normally cannot be started while the vehicle is armed. Set while_armed only for one that detects a vehicle already in flight and continues or leaves it alone. Even then it has to be started by hand. Automatic restarts are bounded per activation and require a disarmed, verified link. An exit of any kind counts. Stop order reverses the profile program list. Program health means process liveness.
- Run sudo rotor-host https bablu.local on the Pi to generate a local certificate and print its fingerprint. Restart rotor.service while stopped on the bench. Check the fingerprint before trusting https://bablu.local:8743 and entering your password. This is optional and needs OpenSSL. The SSH method remains available. Remove /var/lib/rotor/https.addr and restart to turn off LAN access.

## Host setup

The dashboard uses a restricted systemd socket. No network or boot changes are permitted by default. Review examples/allow.json first. List manageable interfaces under interfaces, dedicated controller Ethernet interfaces under flight, and allow boot changes with uart. Keep the SSH interface out of flight.

```sh
sudo rotor-host allow /usr/share/doc/rotor/examples/allow.json
sudo -u rotor-svc rotor host /usr/share/doc/rotor/examples/status.json
```

In Network & UART, inspect the host and stage a new named network. NetworkManager must control the interface. Options include static or DHCP Ethernet, shared Ethernet, Wi-Fi client and hotspot, DNS, gateway, routes and route metric. NetworkManager creates a [90-second rollback checkpoint](https://networkmanager.pages.freedesktop.org/NetworkManager/NetworkManager/gdbus-org.freedesktop.NetworkManager.html). Reconnect and keep the change or explicitly roll back. Use a local console for the first configuration. Wi-Fi credentials are stored in root-only files. Use distinct names for successive configurations. Choose dedicated FC Ethernet for isolated static or DHCP connections, then select its saved name in the profile. Rotor activates that network before opening the controller link.

For Wi-Fi recovery, supply a comma-separated list of confirmed Wi-Fi names followed by one confirmed hotspot on the same adapter. The recovery timer checks once per minute and tries that order only when disconnected. It leaves an established hotspot alone. Clear the order to disable. Linux link state does not guarantee that a laptop can reach the Pi.

The UART inspector covers Pi 4 Model B ports 2–5 and Pi 5 Model B ports 0–4 using the [board-specific firmware overlays](https://github.com/raspberrypi/firmware/blob/master/boot/overlays/README). It reports GPIO and header pins, port users, console flags and common overlay conflicts. Inspect the plan, explicitly release matching consoles if appropriate, then apply. The helper backs up changed boot files alongside the originals. Reboot manually and verify the actual tty name. It does not parse every conditional firmware setting or check electrical compatibility.

The CLI accepts the same host operations as JSON files. Examples include {"action":"uart-plan","port":2}, {"action":"stage","name":"fc","dev":"eth0","mode":"static","address":"192.168.144.10/24","flight":true}, {"action":"confirm"}, {"action":"cancel"}, {"action":"logs"} and {"action":"recovery","order":["lab","field-ap"]}.

## Portable recovery

Run as the service user. Keep archives private. They include manifests and any environment values in them. They exclude network credentials, signing keys, pairing tokens, application files, host settings and old parameter backups. Restore only trusted archives because manifests launch programs. Restore requires a stopped daemon, keeps the old files locally, and clears selection and boot resume.

```sh
sudo -u rotor-svc rotor-archive backup /var/lib/rotor/field.json
sudo systemctl stop rotor
sudo -u rotor-svc rotor-archive recover /var/lib/rotor/field.json
sudo systemctl start rotor
```

## Build and verify

Use Linux with stable Rust, rustfmt, dpkg-deb, git and Python 3. Use a Linux filesystem for the cargo target directory in WSL. The first build downloads pinned upstream router sources. Subsequent builds can use the local cache.

```sh
export CARGO_TARGET_DIR="$HOME/.cache/rotor-target"
rustup target add aarch64-unknown-linux-musl
python3 -m venv .test-env
source .test-env/bin/activate
pip install pymavlink ziglang==0.13.0
export ZIG="$(python -c 'import ziglang,pathlib;print(pathlib.Path(ziglang.__file__).parent/"zig")')"
bash packaging/router.sh
cargo fmt --check
cargo build --locked --release
bash packaging/build.sh arm64
python -B tests/host.py
python -B tests/network_offline.py
python tests/flight.py "$CARGO_TARGET_DIR/release/rotor"
SIGNED=1 python tests/flight.py "$CARGO_TARGET_DIR/release/rotor"
```

The flight harness uses a temporary state directory, loopback UDP, simulated ArduPilot and a native mavlink-routerd on PATH. The offline network check requires nmcli with offline support. The Chrome smoke test needs Playwright, a temporary empty instance on 18739 with no existing dashboard password.

### ArduCopter regression tests in WSL

Run from the repository root after building. Set CARGO_TARGET_DIR to the Linux build directory. Use a Windows Playwright environment at .venv/Scripts/python.exe with Chrome. Set ARDUCOPTER to the absolute path of the ArduCopter 4.7.3 SITL executable. The default is ~/.local/share/rotor-sitl/arducopter. The test processes use temporary profiles and loopback endpoints. Stop other test runs on 18739, 18749, 15650 and 15651 first. The local demo on 8730 may remain running.

```sh
python3 tests/programs.py
bash tests/sitl-ui.sh
BROWSER_TEST=1 python3 tests/sitl-recovery.py "$CARGO_TARGET_DIR/release/rotor"
OLDER=1 ARDUCOPTER="$HOME/.cache/rotor-463/arducopter" BROWSER_TEST=1 python3 tests/sitl-recovery.py "$CARGO_TARGET_DIR/release/rotor"
```

Run the complete regression suite with `bash tests/verify-wsl.sh`. Override ROTOR_PYTHON for the pymavlink interpreter and ARDUCOPTER_463 for the older executable.

The recovery test interrupts a real two-parameter transaction, restarts the daemon, verifies the recovery record and comparison, undoes the change, injects a program crash and drops primary telemetry. Omit BROWSER_TEST for API-only operation. Use a separate disposable empty instance on 18739 for each of tests/dashboard.py and tests/companion_ui.py. The latter simulates host responses to avoid network and boot changes.

## Qualification boundary

The package has been exercised under emulation. Boot on Raspberry Pi OS, USB and GPIO serial links, Pixhawk firmware, live NetworkManager checkpoint rollback, power loss and resource consumption on a real Pi remain unverified. No automatic controller reboot or automatic rollback of partial writes. A firmware change blocks reuse of a pairing. Management operations are serialized. A long parameter transfer can delay dashboard updates. The application and service account share one trust boundary.
