#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
export ROTOR_PORT=18739 ROTOR_SITL=1
work=$(mktemp -d)
export ROTOR_HOME="$work/console"
mkdir -p "$ROTOR_HOME/apps" "$work/vehicle" dist
cat > "$work/observer.py" <<'PYTHON'
import os

assert os.isatty(0)
print("Ready for input")
while True:
    try:
        print(input().upper())
    except KeyboardInterrupt:
        print("Interrupted")
PYTHON
cat > "$ROTOR_HOME/apps/observer.json" <<JSON
{
  "directory": "$work",
  "command": ["/usr/bin/python3", "-u", "observer.py"],
  "automatic": true,
  "routes": ["udp:127.0.0.1:15770"]
}
JSON
(cd "$work/vehicle"; exec "${ARDUCOPTER:-$HOME/.local/share/rotor-sitl/arducopter}" -M quad -I 9 --serial0=udpclient:127.0.0.1:15650 --serial1=udpclient:127.0.0.1:15651 --serial2=none --sysid 1) >"$work/sitl.log" 2>&1 & fc=$!
bin="${CARGO_TARGET_DIR:-target}/release/rotor"
"$bin" daemon >"$work/rotor.log" 2>&1 & pid=$!
trap 'kill "$pid" "$fc" 2>/dev/null || true; wait || true; rm -rf -- "$work"' EXIT
sleep 2
kill -0 "$pid" "$fc"
.venv/Scripts/python.exe tests/guided.py </dev/null
kill "$pid"; wait "$pid" || true
# Reuse only the isolated test snapshot.
python3 - <<'FIXTURE'
import json,os
from pathlib import Path
home=Path(os.environ['ROTOR_HOME'])
file=home/'state.json'
state=json.loads(file.read_text())
state['active']='Practice/SITL'
state['profiles']['ADDC/SITL']['baseline']={}
file.write_text(json.dumps(state))
(home/'password.hash').unlink()
FIXTURE
export ROTOR_PORT=18749
"$bin" daemon >>"$work/rotor.log" 2>&1 & pid=$!
sleep 1
kill -0 "$pid" "$fc"
.venv/Scripts/python.exe tests/actions.py </dev/null
