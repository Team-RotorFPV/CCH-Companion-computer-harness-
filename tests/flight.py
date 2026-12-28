"""Loopback only, requires pymavlink and mavlink-routerd."""
import tempfile, subprocess as sp, os, sys, socket, threading, time, json, urllib.request as http
from pathlib import Path
from pymavlink.dialects.v20 import ardupilotmega as mav
binary=sys.argv[1]
def port(kind=socket.SOCK_DGRAM):
    s=socket.socket(type=kind)
    s.bind(('127.0.0.1',0))
    return s
fc=port()
out=port()
out.settimeout(3)
target=('127.0.0.1',port().getsockname()[1])
class Writer:
    def write(self,data): fc.sendto(data,target)
m=mav.MAVLink(Writer(),srcSystem=1,srcComponent=1)
signed=bool(os.getenv("SIGNED"))
if signed:
    m.signing.secret_key=bytes(range(32))
    m.signing.sign_outgoing=True
    m.signing.timestamp=int((time.time()-1420070400)*100000)
    m.signing.link_id=3
values={'TEST_SPEED':350,'OTHER':20}
writes=[]
armed=False
reject=False
uid=42
def send(k):
    m.param_value_send(k.encode(),values[k],9,len(values),list(values).index(k))
def vehicle():
    fc.settimeout(.05)
    last=0
    while True:
        if time.monotonic()-last>.15:
            m.heartbeat_send(2,3,128 if armed else 0,0,3)
            last=time.monotonic()
        try: packet=fc.recv(4096)
        except socket.timeout: continue
        for msg in m.parse_buffer(packet) or []:
            t=msg.get_type()
            if t=='COMMAND_LONG':
                m.autopilot_version_send(0,123,0,0,0,[0]*8,[0]*8,[0]*8,0,0,uid)
            if t=='PARAM_REQUEST_LIST':
                for k in values: send(k)
            if t=='PARAM_REQUEST_READ': send(msg.param_id)
            if t=='PARAM_SET':
                writes.append(msg.param_id)
                if not reject: values[msg.param_id]=msg.param_value
                send(msg.param_id)
threading.Thread(target=vehicle,daemon=True).start()
with tempfile.TemporaryDirectory() as root:
    path=Path(root)
    api=port(socket.SOCK_STREAM).getsockname()[1]
    os.environ.update(ROTOR_HOME=root,ROTOR_PORT=str(api))
    def start():
        proc=sp.Popen([binary,'daemon'])
        time.sleep(.4)
        return proc
    if signed:
        (path/'keys').mkdir()
        (path/'keys/Bablu.key').write_bytes(bytes(range(32)))
    proc=start()
    try:
        def call(op,id='AADC/Bablu',fail=False,**kwargs):
            r=http.Request(f'http://127.0.0.1:{api}/api',json.dumps(dict(op=op,id=id,**kwargs)).encode(),{'Authorization':'Bearer '+(path/'token').read_text()})
            data=json.load(http.urlopen(r,timeout=20))
            assert ('error' in data)==fail,(op,data)
            print(op,data,flush=True)
            return data
        addr='udp:127.0.0.1:'+str(target[1])
        original=target
        alternative=('127.0.0.1',port().getsockname()[1])
        alt='udp:127.0.0.1:'+str(alternative[1])
        (path/'apps/demo.json').write_text(json.dumps(dict(directory=root,command=['/bin/sleep','60'],routes=['udp:127.0.0.1:'+str(out.getsockname()[1])],automatic=True)))
        for profile in ['AADC','Test']:
            key=profile+'/Bablu'
            call('save',data=dict(profile=profile,drone='Bablu',sys=1,links=['/dev/ttyMissing:115200',addr,alt],loss_seconds=2,failover='always',signed=signed,managed=['TEST_SPEED'],apps=['demo']))
            result=call('test',key)
            assert result['via']==addr
            call('capture',key,uid=result['uid'])
        call('save',data=dict(profile='AADC',drone='Other',sys=2,parent='Bablu',inherit=['apps','links','managed']))
        child=call('show','AADC/Other')
        assert child['apps']==['demo'] and child['baseline']=={} and child['links'][-1]==alt
        assert 'OTHER,20' in call('export')['params']
        call('edit',name='TEST_SPEED',value=600)
        history=call('backups')['files']
        call('revert',file=history[0])
        assert call('show')['baseline']['TEST_SPEED'][0]==350
        call('edit',name='TEST_SPEED',value=500)
        changes=call('diff')
        call('activate',changes={},fail=True)
        call('activate',changes=changes)
        assert out.recv(1024)[0]==253
        assert call('status')['running']==['demo']
        armed=True
        time.sleep(1)
        assert call('status')['armed']
        call('stop',fail=True)
        target=alternative
        time.sleep(3.7)
        recovered=call('status')
        assert recovered['switches']==1 and recovered['router']==alt and recovered['running']==['demo']
        assert writes==['TEST_SPEED']
        armed=False
        time.sleep(.7)
        values.update(TEST_SPEED=400,OTHER=99)
        call('activate')
        call('boot',resume=True)
        proc.terminate();proc.wait()
        target=original
        time.sleep(.4)
        proc=start()
        assert call('status')['router']==addr
        assert values['TEST_SPEED']==400 and writes==['TEST_SPEED']
        call('stop')
        armed=True
        call('test',fail=True)
        # The companion rebooted in the air: resume reconnects, but writes and starts nothing.
        count=len(writes)
        uid=43
        call('resume',fail=True)
        uid=42
        call('resume')
        status=call('status')
        assert status['armed'] and status['router']==addr and status['running']==[]
        call('start',app='demo',fail=True)
        demo=json.loads((path/'apps/demo.json').read_text())
        (path/'apps/demo.json').write_text(json.dumps(dict(demo,while_armed=True)))
        call('start',app='demo')
        assert call('status')['running']==['demo'] and call('status')['armed']
        (path/'apps/demo.json').write_text(json.dumps(demo))
        call('stop',fail=True)
        proc.terminate();proc.wait()
        proc=start()
        status=call('status')
        assert status['armed'] and status['router']==addr and status['running']==[] and len(writes)==count
        armed=False
        time.sleep(.7)
        call('start',app='demo')
        assert call('status')['running']==['demo']
        call('stop')
        uid=43
        call('test',fail=True)
        uid=42
        for key in ['Test/Bablu','AADC/Bablu']:
            call('activate',key,changes=call('diff',key))
            call('stop')
        assert values=={'TEST_SPEED':500,'OTHER':99} and len(writes)==3
        assert len(list((path/'backups').glob('*')))==6
        call('resume')
        changes=call('prepare','Test/Bablu')
        reject=True
        call('activate','Test/Bablu',changes=changes,fail=True)
        proc.terminate();proc.wait()
        proc=start()
        status=call('status')
        assert status['pending']=='Test/Bablu' and not status['router'] and not status['running']
        call('resume',fail=True)
        reject=False
        call('activate','Test/Bablu',changes=call('diff','Test/Bablu'))
        assert not call('status')['pending']
        call('stop')
        (path/'apps/oneshot.json').write_text(json.dumps(dict(directory=root,command=['/bin/sh','-c','echo started >> proof'],requires=['demo'],restart_limit=1,restart_delay=1)))
        cfg=call('raw','Test/Bablu')
        cfg['apps'].append('oneshot')
        call('save',data=cfg)
        call('resume','Test/Bablu')
        call('start','Test/Bablu',app='oneshot')
        time.sleep(4)
        assert (path/'proof').read_text().splitlines()==['started','started']
        call('stop')
        proc.terminate();proc.wait()
        backup=path/'portable.json'
        sp.run(['python3','-I','packaging/archive.py','backup',str(backup)],check=True)
        sp.run(['python3','-I','packaging/archive.py','recover',str(backup)],check=True)
        proc=start()
        result=call('status')
        assert not result['resume'] and not result['active'] and len(result['profiles'])==3
        assert call('show')['baseline']['TEST_SPEED'][0]==500
        print('PASS')
    finally:
        proc.terminate();proc.wait()
