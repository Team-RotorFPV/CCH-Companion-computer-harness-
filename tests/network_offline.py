"""Validate generated connection properties using nmcli offline, without D-Bus."""
from host import h
from pathlib import Path
import subprocess, tempfile, uuid
def offline(*args):
    if args[:2]==('connection','add'):
        data=subprocess.check_output(['nmcli','--offline',*args],text=True)
        assert '[ipv4]' in data
        assert 'mock password' not in data
with tempfile.TemporaryDirectory() as tmp:
    h.RUN=Path(tmp)
    h.nm=offline
    for mode in ['static','dhcp','shared','wifi','hotspot']:
        dev='wlan0' if mode in ('wifi','hotspot') else 'eth0'
        req=dict(mode=mode,password='mock password',ssid='mock')
        if mode=='static':
            req.update(address='192.168.44.20/24',gateway='192.168.44.1',dns='192.168.44.1',routes='10.50.0.0/16 192.168.44.1')
        h.make(req,dev,'test',str(uuid.uuid4()))
        print(mode,'PASS')
