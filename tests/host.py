"""No actual host operations. Substitute the filesystem, bus and nmcli."""
import importlib.util
from pathlib import Path
import tempfile,unittest
spec=importlib.util.spec_from_file_location('helper','packaging/host.py')
h=importlib.util.module_from_spec(spec)
spec.loader.exec_module(h)
class Host(unittest.TestCase):
    def setUp(self):
        d=tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        root=Path(d.name)
        h.BOOT=root/'boot'
        h.MODEL=root/'model'
        h.BASE=root/'etc'
        h.RUN=root/'run'
        for directory in [h.BOOT,h.BASE,h.RUN,h.BOOT/'overlays']:
            directory.mkdir()
        self.ops=[]
        def call(*args):
            self.ops.append(args)
            return 'o "/org/mock"'
        h.bus=h.nm=call
        h.save(h.BASE/'allowed.json',dict(interfaces=['eth0','wlan0'],flight=['eth0'],uart=True))
    def test_uart(self):
        h.MODEL.write_text('Raspberry Pi 5 Model B Rev 1.0')
        (h.BOOT/'config.txt').write_text('dtparam=audio=on')
        (h.BOOT/'cmdline.txt').write_text('console=ttyAMA2,115200 root=TEST')
        (h.BOOT/'overlays/uart2-pi5.dtbo').touch()
        plan=h.handle(dict(action='uart-plan',port=2))
        self.assertEqual((plan['tx_pin'],plan['rx_pin']),(7,29))
        with self.assertRaises(ValueError):
            h.handle(dict(action='uart-apply',port=2))
        result=h.handle(dict(action='uart-apply',port=2,release_console=True))
        self.assertEqual(len(result['backups']),2)
        self.assertEqual((h.BOOT/'cmdline.txt').read_text().strip(),'root=TEST')
        self.assertFalse(h.handle(dict(action='uart-apply',port=2))['reboot_required'])
        h.MODEL.write_text('Raspberry Pi 4 Model B')
        (h.BOOT/'overlays/uart3.dtbo').touch()
        self.assertEqual(h.handle(dict(action='uart-plan',port=3))['tx_gpio'],4)
    def test_static(self):
        req=dict(action='stage',dev='eth0',mode='static',name='fc',flight=True,address='192.168.20.1/24',routes='192.168.33.0/24 192.168.20.2')
        h.handle(req)
        self.assertEqual(self.ops[1],('CheckpointCreate','aouu','1','/org/mock','90','2'))
        self.assertIn('ipv4.never-default',self.ops[2])
        h.handle(dict(action='confirm'))
        self.assertEqual(h.handle(dict(action='apply',name='fc'))['connected'],'fc')
        with self.assertRaises(ValueError):
            h.handle(dict(req,dev='wlan0',name='second'))
        with self.assertRaises(ValueError):
            h.handle(dict(req,name='second',address='invalid'))
        self.assertEqual(self.ops[-1][0],'CheckpointRollback')
        h.handle(dict(req,name='third'))
        h.handle(dict(action='cancel'))
        self.assertEqual(self.ops[-1][0],'CheckpointRollback')
    def test_fallback(self):
        for mode in ['wifi','hotspot']:
            h.handle(dict(action='stage',mode=mode,name=mode,dev='wlan0',ssid='Bench',password='mock pass'))
            h.handle(dict(action='confirm'))
        self.assertNotIn('mock pass',str(self.ops))
        h.handle(dict(action='recovery',order=['wifi','hotspot']))
        def recover(*args):
            if 'up' in args and 'wifi' in str(self.ops):
                self.ops.clear()
                raise ValueError('No signal')
            return '30'
        h.nm=recover
        self.assertEqual(h.handle(dict(action='recover'))['connected'],'hotspot')
        h.nm=lambda *args:'100 (connected)'
        self.assertFalse(h.handle(dict(action='recover')))
if __name__=='__main__':
    unittest.main()
