"""Open the local WSL demo in the user's default browser."""
import subprocess
import time
import os
from urllib.request import urlopen

def wsl(*args):
    return subprocess.check_output(["wsl.exe", "-d", "Ubuntu", "--", *args],
                                   creationflags=subprocess.CREATE_NO_WINDOW).decode().strip()

root = "/home/sarthak/.local/share/rotor-sitl"
url = "http://127.0.0.1:8730/"
for attempt in range(30):
    try:
        pid = wsl("cat", root + "/rotor.pid")
        if pid.isdecimal() and wsl("readlink", "/proc/" + pid + "/exe") == root + "/rotor":
            with urlopen(url, timeout=3) as response:
                if b"<title>Rotor | Companion console</title>" in response.read():
                    break
    except (OSError, subprocess.CalledProcessError):
        pass
    time.sleep(1)
else:
    raise RuntimeError("WSL demo did not start")
os.startfile(url)
