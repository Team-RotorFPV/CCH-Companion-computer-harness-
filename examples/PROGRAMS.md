# Register a program with Rotor

For the teammate or agent integrating a competition program, work on the companion computer as the service account. Keep the existing program and all secrets outside the manifest when possible. A manifest grants permission to execute code under the Rotor account. The web dashboard can select installed programs but cannot upload executables.

1. Inspect the application entry point, arguments, environment, setup scripts, and ROS launch files. Find its MAVLink transport, direction, bind address and port. Confirm that it stays in the foreground, handles SIGTERM or SIGINT, and has a manual arming procedure. Leave automatic startup and automatic restart disabled for programs that can initiate motion. Set while_armed only if the program can join a vehicle that is already flying.
2. Use `rotor-program inspect /absolute/path/mission.py` to suggest routes from literal Python connection calls without importing the program. Review the output. Variables, ROS parameters, dynamic URLs, forwarding, and code that only resembles a MAVLink client need manual inspection. An empty result means no recognized literal.
3. Give each receiving process a distinct destination. Preserve existing dependencies and use absolute paths readable by rotor-svc. Never open the flight controller's serial device from an application. Rotor owns it.

| Program behaviour | Suggested manifest route |
|---|---|
| pymavlink listens on udpin:0.0.0.0:14552 | udp:127.0.0.1:14552 |
| DroneKit listens on udp:127.0.0.1:14553 | udp:127.0.0.1:14553 |
| MAVROS binds UDP locally on port 14554 | udp:127.0.0.1:14554 |
| Program accepts a TCP connection on port 5770 | tcp:127.0.0.1:5770 |
| Program connects to the router via TCP port 5760 | listen:5760 |

The TCP listener binds all interfaces. Use it only on an isolated trusted network. A profile can have one TCP listener. For MAVROS, use an executable wrapper that sources the workspace and ends with `exec ros2 launch ...`. Confirm the configured FCU URL with the team. A UDP sender with no listening socket cannot be treated as a UDP receiver.

4. Create a JSON file named for the program, for example `survey.json`.

```json
{
  "directory": "/opt/team/survey",
  "command": ["/opt/team/venv/bin/python", "/opt/team/survey/main.py"],
  "routes": ["udp:127.0.0.1:14552"],
  "automatic": false,
  "requires": [],
  "restart_limit": 0,
  "restart_delay": 3,
  "stop_seconds": 5,
  "interrupt": true
}
```

5. Register prerequisites first. Run these commands from the manifest directory on a stopped bench setup.

```sh
sudo -u rotor-svc rotor-program check survey.json
sudo -u rotor-svc rotor-program install survey.json
```

The validator checks the executable, directory, manifest fields, route syntax, ordering, dependency cycles and automatic dependencies. It does not run the application or verify arbitrary arguments. Installation uses an atomic file operation. Use `--replace` deliberately to update an existing ID after stopping its profile.

6. Reopen Configure, select the program, inspect its dependencies and routes, save, then verify telemetry in simulation. Check that the app receives heartbeats, terminates cleanly, and never replays a mission after a link interruption. Verify stop, resume and failover with the actual application before a field deployment. Report the registered ID, routes, launch order, startup policy, test evidence and any assumptions.
