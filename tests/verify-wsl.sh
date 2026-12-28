#!/bin/bash
# Run from WSL as an unprivileged user. Only the two isolated test instances use fixed ports.
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/rotor-target}"
python="${ROTOR_PYTHON:-$HOME/.cache/rotor-venv/bin/python}"
bin="$CARGO_TARGET_DIR/release/rotor"
if ! command -v cargo >/dev/null; then source "$HOME/.cargo/env"; fi
cargo fmt --check
cargo test --locked
cargo build --locked --release
python3 -B tests/programs.py
python3 -B tests/host.py
if command -v nmcli >/dev/null; then
    python3 -B tests/network_offline.py
else
    PATH="$HOME/.cache/rotor-nm/usr/bin:$PATH" LD_LIBRARY_PATH="$HOME/.cache/rotor-nm/usr/lib/x86_64-linux-gnu" python3 -B tests/network_offline.py
fi
# Separate ports and vehicle instances allow the slow integration checks to overlap.
(
for signed in '' 1; do SIGNED="$signed" "$python" tests/flight.py "$bin"; done
) &
protocol=$!
(
BROWSER_TEST=1 OLDER=0 python3 -u tests/sitl-recovery.py "$bin"
BROWSER_TEST=1 OLDER=1 ARDUCOPTER="${ARDUCOPTER_463:-$HOME/.cache/rotor-463/arducopter}" python3 -u tests/sitl-recovery.py "$bin"
) &
recovery=$!
(
for test in dashboard companion_ui; do (
    export ROTOR_PORT=18739
    export ROTOR_HOME
    ROTOR_HOME=$(mktemp -d)
    unset ROTOR_SITL
    "$bin" daemon &
    pid=$!
    trap 'kill "$pid" 2>/dev/null || true; wait "$pid" || true; rm -rf -- "$ROTOR_HOME"' EXIT
    sleep 1
    kill -0 "$pid"
    .venv/Scripts/python.exe "tests/$test.py" </dev/null
); done
bash tests/sitl-ui.sh
) &
dashboard=$!
failed=0
for job in "$protocol" "$recovery" "$dashboard"; do
    wait "$job" || failed=1
done
if ((failed)); then exit 1; fi
echo 'PASS Rotor WSL software regression suite'
