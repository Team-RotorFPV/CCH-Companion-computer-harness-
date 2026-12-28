"""Exercise real ArduCopter with a loopback relay for deterministic dropped writes."""
import json, os, select, socket, subprocess as sp, sys, tempfile, threading, time
from pathlib import Path
from urllib.request import Request,urlopen

def bind(kind=socket.SOCK_DGRAM):
    s=socket.socket(type=kind)
    s.bind(('127.0.0.1',0))
    return s

primary,backup,relay,listener=[bind() for _ in range(4)]
def local(sock):return '127.0.0.1:'+str(sock.getsockname()[1])
links=['udp:'+local(s) for s in (primary,backup)]
targets=[s.getsockname() for s in (primary,backup)]
primary.close();backup.close()
fc_addr=None
block=False
drop=False
writes=[]
dead=threading.Event()
def bridge():
    global fc_addr
    while not dead.is_set():
        for sock in select.select([relay],[],[],.1)[0]:
            data,addr=sock.recvfrom(65535)
            if addr not in targets:
                fc_addr=addr
                if not block: relay.sendto(data,targets[0])
                relay.sendto(data,targets[1])
            elif fc_addr and (addr!=targets[0] or not block):
                if data[0]==253 and int.from_bytes(data[7:10],'little')==23:
                    param=data[16:32].split(b'\0')[0].decode()
                    if drop and writes and param!=writes[0]:
                        interrupted.set()
                        continue
                    writes.append(param)
                relay.sendto(data,fc_addr)
threading.Thread(target=bridge,daemon=True).start()
port=bind(socket.SOCK_STREAM).getsockname()[1]
binary=str(Path(sys.argv[1]).resolve())
with tempfile.TemporaryDirectory() as work:
    root=Path(work)
    env=dict(os.environ,ROTOR_HOME=work,ROTOR_PORT=str(port),ROTOR_SITL='1')
    log=open(root/'log','wb')
    def start():
        proc=sp.Popen([binary,'daemon'],env=env,stdout=log,stderr=log)
        time.sleep(.6)
        assert proc.poll() is None
        return proc
    def request(op,fail=False,**args):
        req=Request(f'http://127.0.0.1:{port}/api',json.dumps(dict(op=op,id='Race/SITL',**args)).encode(),{'Authorization':'Bearer '+(root/'token').read_text()})
        result=json.load(urlopen(req,timeout=60))
        assert ('error' in result)==fail,(op,str(result)[:180])
        return result
    def wait_for(predicate,seconds=25):
        end=time.time()+seconds
        while time.time()<end:
            if predicate():return
            time.sleep(.25)
        raise AssertionError(request('status'))
    sim=sp.Popen([os.getenv('ARDUCOPTER',str(Path.home()/'.local/share/rotor-sitl/arducopter')),'-M','quad','-I','12','--serial0=udpclient:'+local(relay),'--serial1=none','--serial2=none','--sysid','1'],cwd=root,stdout=log,stderr=log)
    proc=start()
    try:
        wait_for(lambda:fc_addr)
        manifest=root/'observer.json'
        manifest.write_text(json.dumps(dict(directory=work,command=['/bin/sh','-c','echo ready >> starts; if [ "$(wc -l < starts)" = 1 ]; then exit 7; fi; exec sleep 300'],automatic=True,restart_limit=1,restart_delay=1,routes=['udp:'+local(listener)])))
        sp.run([sys.executable,'packaging/program.py','install',str(manifest)],env=env,check=True)
        old=os.getenv('OLDER')=='1'
        altitude='RTL_ALT' if old else 'RTL_ALT_M'
        cfg=dict(profile='Race',drone='SITL',sys=1,links=links,loss_seconds=2,failover='ground',managed=[altitude,'RTL_LOIT_TIME'],apps=['observer'])
        request('save',data=cfg)
        uid=request('test')['uid']
        request('capture',uid=uid)
        baseline=request('show')['baseline']
        import gzip
        version='4.6.3' if old else '4.7.3'
        docs=json.load(gzip.open('src/copter-'+version+'.json.gz'))
        assert uid.endswith('-04060380' if old else '-040703ff'),uid
        print(version,len(baseline),'missing documentation',sorted(set(baseline)-set(docs)),flush=True)
        assert not set(baseline)-set(docs)
        if os.getenv('GUIDE_ONLY'):raise SystemExit(0)
        request('edit',name='STAT_RUNTIME',value=42,fail=True)
        for k,inc in [(altitude,100 if old else 1),('RTL_LOIT_TIME',100)]:
            request('edit',name=k,value=baseline[k][0]+inc)
        changes=request('diff')
        assert len(changes)==2
        interrupted=threading.Event()
        drop=True
        def interrupt():
            if interrupted.wait(30):proc.kill()
        killer=threading.Thread(target=interrupt,daemon=True)
        killer.start()
        try:request('activate',changes=changes)
        except (OSError,ConnectionError):pass
        assert interrupted.is_set(),writes
        proc.wait(timeout=5)
        drop=False
        proc=start()
        assert request('status')['can_undo']
        request('resume',fail=True)
        request('capture',fail=True,uid=uid)
        undo=request('undo_diff')
        assert list(undo)==[altitude],undo
        request('undo',changes={},fail=True)
        if os.getenv('BROWSER_TEST'):
            sp.run(['.venv/Scripts/python.exe','tests/recovery_ui.py',str(port),version],check=True,stdin=sp.DEVNULL)
        else:
            request('undo',changes=undo)
        assert not request('status')['pending']
        assert request('diff')==changes
        print('PASS termination after first write, persisted journal, stale review rejection, verified undo',flush=True)
        request('activate',changes=changes)
        wait_for(lambda:(root/'starts').exists() and (root/'starts').read_text().count('ready')==2)
        assert request('status')['running']==['observer']
        listener.settimeout(4)
        assert listener.recv(4096)[0]==253
        print('PASS crash restart, automatically routed MAVLink',flush=True)
        previous=list(writes)
        block=True
        wait_for(lambda:request('status')['router']==links[1])
        assert request('status')['running']==['observer']
        request('boot',resume=True)
        proc.terminate();proc.wait()
        block=False
        proc=start()
        wait_for(lambda:request('status')['running']==['observer'])
        assert request('status')['router']==links[0]
        assert request('diff')=={} and writes==previous
        print('PASS automatic failover, daemon restart, no repeated writes',flush=True)
        request('stop')
    finally:
        dead.set()
        proc.terminate();sim.terminate()
        proc.wait();sim.wait()
        log.close()
