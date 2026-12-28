#!/usr/bin/python3 -I
"""Socket-activated operations. No persistent privileged process or shell commands."""
import fcntl, ipaddress, json, os, re, subprocess, sys, time, uuid
from pathlib import Path

BASE=Path('/etc/rotor')
RUN=Path('/run/rotor-host')
BOOT=Path('/boot/firmware')
MODEL=Path('/proc/device-tree/model')
NM='org.freedesktop.NetworkManager'
def check(ok, message):
    if not ok:
        raise ValueError(message)
def run(*argv):
    p=subprocess.run(argv,stdin=subprocess.DEVNULL,capture_output=True,text=True,timeout=35,env={'LC_ALL':'C','PATH':'/usr/sbin:/usr/bin:/sbin:/bin'})
    check(p.returncode==0,argv[0]+' failed: '+p.stderr.strip()[:250])
    return p.stdout.strip()
def nm(*args):
    return run('nmcli','-w','20',*args)
def bus(method,signature,*args):
    return run('busctl','call',NM,'/org/freedesktop/NetworkManager',NM,method,signature,*args)
def save(file,value):
    temp=file.with_suffix('.new')
    temp.write_text(json.dumps(value))
    temp.replace(file)
def read(file,default=None):
    return json.loads(file.read_text()) if file.exists() else default
def ident(name):
    check(re.fullmatch('[A-Za-z0-9_][A-Za-z0-9_.-]{0,47}',name),'Invalid identifier')
    return name

def uart(req):
    model=MODEL.read_text().strip('\x00')
    match=re.match(r'Raspberry Pi ([45]) Model',model)
    check(match,'Only Raspberry Pi 4 and 5 Model B supported')
    pi5=match[1]=='5'
    port=int(req['port'])
    pins=({0:(14,15),1:(0,1),2:(4,5),3:(8,9),4:(12,13)} if pi5 else {2:(0,1),3:(4,5),4:(8,9),5:(12,13)})
    check(port in pins,'Unsupported UART for this board')
    overlay=f'uart{port}'+('-pi5' if pi5 else '')
    dev=f'ttyAMA{port}'
    check((BOOT/'overlays'/(overlay+'.dtbo')).is_file(),'Missing overlay '+overlay)
    config=BOOT/'config.txt'
    cmdline=BOOT/'cmdline.txt'
    text=config.read_text()
    args=cmdline.read_text().split()
    consoles=[a for a in args if a.split(',')[0] in ['console='+dev]+(['console=serial0'] if port==0 else [])]
    tx,rx=pins[port]
    header={14:8,15:10,0:27,1:28,4:7,5:29,8:24,9:21,12:32,13:33}
    busy=[]
    if Path('/dev/'+dev).exists():
        for fd in Path('/proc').glob('[0-9]*/fd/*'):
            try:
                if os.readlink(fd)=='/dev/'+dev:
                    busy.append(fd.parts[2])
            except OSError:
                pass
    conflict=[]
    for line in text.splitlines():
        l=line.split('#')[0].replace(' ','')
        if (tx==8 and 'spi=on' in l) or (tx==4 and l.startswith('dtoverlay=w1-gpio')) or (tx==0 and 'i2c_vc=on' in l):
            conflict.append(l)
    result=dict(model=model,overlay=overlay,device='/dev/'+dev,tx_gpio=tx,rx_gpio=rx,tx_pin=header[tx],rx_pin=header[rx],console=consoles,owners=busy,conflicts=conflict)
    if req['action']=='uart-plan':
        return result
    check(not conflict and not busy,'Resolve pin conflicts and port ownership first')
    check(not consoles or req.get('release_console') is True,'Review and explicitly release serial console')
    marker='dtoverlay='+overlay
    updated=text
    if not re.search(r'^enable_uart=1\s*$',text,re.M) or marker not in text.splitlines():
        updated+='\n[all]\nenable_uart=1\n'+(marker+'\n' if marker not in text.splitlines() else '')
    files={config:updated}
    if consoles:
        files[cmdline]=' '.join(a for a in args if a not in consoles)+'\n'
    backups=[]
    for path,new in files.items():
        if new==path.read_text():
            continue
        backup=path.with_name(path.name+'.rotor-'+str(time.time_ns()))
        backup.write_bytes(path.read_bytes())
        backups.append(str(backup))
        temp=path.with_suffix('.rotor-new')
        temp.write_text(new)
        temp.replace(path)
    return dict(result,backups=backups,reboot_required=bool(backups))

def make(req,dev,name,uid):
    mode=req['mode']
    check(mode in ('static','dhcp','shared','wifi','hotspot'),'Unknown network mode')
    wifi=mode in ('wifi','hotspot')
    args=['connection','add','type','wifi' if wifi else 'ethernet','ifname',dev,'con-name','rotor-'+name,'connection.uuid',uid,'connection.autoconnect','no','ipv6.method','disabled']
    if wifi:
        ssid=req['ssid']
        check(0<len(ssid.encode())<=32 and ssid.isprintable(),'Invalid SSID')
        check(8<=len(req['password'])<=63 and req['password'].isascii() and req['password'].isprintable(),'Use 8-63 printable ASCII characters')
        args+=['ssid',ssid,'802-11-wireless.mode','ap' if mode=='hotspot' else 'infrastructure','wifi-sec.key-mgmt','wpa-psk']
    args+=['ipv4.method',dict(static='manual',dhcp='auto',shared='shared',wifi='auto',hotspot='shared')[mode]]
    if mode=='static' or mode in ('shared','hotspot') and req.get('address'):
        args+=['ipv4.addresses',str(ipaddress.IPv4Interface(req['address']))]
    if req.get('gateway'):
        args+=['ipv4.gateway',str(ipaddress.IPv4Address(req['gateway']))]
    if req.get('dns'):
        args+=['ipv4.dns',','.join(str(ipaddress.IPv4Address(s.strip())) for s in req['dns'].split(','))]
    if req.get('routes'):
        routes=[]
        for route in req['routes'].split(','):
            net,hop=route.split()
            routes.append(str(ipaddress.IPv4Network(net))+' '+str(ipaddress.IPv4Address(hop)))
        args+=['ipv4.routes',','.join(routes)]
    metric=int(req.get('metric') or 600)
    check(0<=metric<=65535,'Invalid metric')
    args+=['ipv4.route-metric',str(metric),'ipv4.never-default','yes' if mode in ('hotspot','shared') or not req.get('default_route') else 'no']
    nm(*args)
    if wifi:
        # Pass the PSK through a protected file, never through argv.
        pw=RUN/('pw-'+uid)
        try:
            pw.write_text('802-11-wireless-security.psk:'+req['password']+'\n')
            nm('connection','up','uuid',uid,'passwd-file',str(pw))
        except Exception:
            pw.unlink(missing_ok=True)
            raise
    else:
        nm('connection','up','uuid',uid)

def handle(req):
    op=req['action']
    policy=read(BASE/'allowed.json',{})
    saved=read(BASE/'networks.json',{})
    pending=read(RUN/'pending.json')
    if pending and pending['expires']<=time.monotonic():
        (RUN/('pw-'+pending['item']['uuid'])).unlink(missing_ok=True)
        (RUN/'pending.json').unlink()
        pending=None
    if op=='logs':
        return {'lines':run('journalctl','-u','rotor.service','-n','80','--no-pager','-o','cat')[-16000:]}
    if op=='status':
        return dict(allowed=policy,saved=saved,pending=pending,recovery=read(BASE/'recovery.json'),devices=nm('-t','device','status'))
    if op in ('uart-plan','uart-apply'):
        check(policy.get('uart'),'Enable UART management locally first')
        return uart(req)
    if op in ('confirm','cancel'):
        check(pending,'Checkpoint expired or absent')
        item=pending['item']
        if op=='confirm':
            bus('CheckpointDestroy','o',pending['checkpoint'])
            saved[pending['name']]=item
            save(BASE/'networks.json',saved)
            if item['mode'] in ('hotspot','wifi'):
                key='pw-'+item['uuid']
                (BASE/key).write_bytes((RUN/key).read_bytes())
                (RUN/key).unlink()
            if item['mode']=='wifi':
                nm('connection','modify','uuid',item['uuid'],'connection.autoconnect','yes')
        else:
            bus('CheckpointRollback','o',pending['checkpoint'])
        (RUN/('pw-'+pending['item']['uuid'])).unlink(missing_ok=True)
        (RUN/'pending.json').unlink()
        return {'result':op}
    if op=='recover':
        conf=read(BASE/'recovery.json')
        if not conf or pending:
            return {}
        dev=conf['dev']
        check(dev in policy.get('interfaces',[]),'Interface disabled')
        if nm('-g','GENERAL.STATE','device','show',dev).startswith('100'):
            return {}
        for n in conf['order']:
            try:
                nm('connection','up','uuid',saved[n]['uuid'],'ifname',dev,'passwd-file',str(BASE/('pw-'+saved[n]['uuid'])))
                return {'connected':n}
            except (ValueError,KeyError,subprocess.TimeoutExpired):
                continue
        raise ValueError('No saved network available')
    check(not pending,'Confirm or roll back the outstanding network change first')
    if op=='recovery':
        order=req['order']
        if not order:
            (BASE/'recovery.json').unlink(missing_ok=True)
            return {'disabled':True}
        last=saved[order[-1]]
        check(last['mode']=='hotspot' and all(saved[n]['mode']=='wifi' and saved[n]['dev']==last['dev'] for n in order[:-1]),'Expected Wi-Fi networks then one fallback hotspot on the same interface')
        save(BASE/'recovery.json',dict(dev=last['dev'],order=order))
        return {'order':order}
    name=ident(req['name'])
    if op=='apply':
        item=saved[name]
        check(item['dev'] in policy.get('interfaces',[]) and item['flight'],'Select an approved flight network')
        if item['uuid'] not in nm('-g','UUID','connection','show','--active').splitlines():
            nm('connection','up','uuid',item['uuid'],'ifname',item['dev'])
        return {'connected':name}
    check(op=='stage','Invalid operation')
    dev=ident(req['dev'])
    check(dev in policy.get('interfaces',[]),'Interface not approved locally')
    check(name not in saved,'Choose a new network name')
    flight=bool(req.get('flight'))
    check(not flight or (dev in policy.get('flight',[]) and req['mode'] in ('static','dhcp') and not req.get('default_route')),'Use a dedicated, locally approved FC Ethernet port')
    obj=json.loads(bus('GetDeviceByIpIface','s',dev).split(' ',1)[1])
    cp=json.loads(bus('CheckpointCreate','aouu','1',obj,'90','2').split(' ',1)[1])
    uid=str(uuid.uuid4())
    expires=time.monotonic()+90
    try:
        make(req,dev,name,uid)
        pending=dict(checkpoint=cp,expires=expires,name=name,item=dict(dev=dev,mode=req['mode'],flight=flight,uuid=uid))
        save(RUN/'pending.json',pending)
        return {'confirm_within_seconds':int(expires-time.monotonic()),'name':name}
    except Exception:
        bus('CheckpointRollback','o',cp)
        raise

if __name__=='__main__':
    os.umask(0o077)
    RUN.mkdir(exist_ok=True)
    BASE.mkdir(exist_ok=True)
    try:
        req=json.loads(sys.stdin.readline(16384)) if len(sys.argv)==1 else {'action':'recover'}
        with (RUN/'lock').open('w') as lock:
            fcntl.flock(lock,fcntl.LOCK_EX)
            print(json.dumps(handle(req)))
    except Exception as e:
        print(json.dumps({'error':str(e)}))
        sys.exit(1)
