#!/usr/bin/python3 -I
"""Offline program installer. Never import or execute the target while inspecting it."""
import argparse, ast, ipaddress, json, os, re, tempfile
from pathlib import Path

def name(s):
    if not isinstance(s,str) or not re.fullmatch(r'[\w.-]{1,64}',s,re.ASCII) or s in ('.','..'):
        raise ValueError('Invalid program ID')
    return s

def endpoint(value):
    match=re.fullmatch(r'(udp|tcp):([0-9.]+):(\d+)|listen:(\d+)',value)
    if not match:
        raise ValueError('Expected udp:IP:port, tcp:IP:port or listen:port')
    mode,ip,port,server=match.groups()
    if not (1024 if server else 1)<=int(port or server)<=65535:
        raise ValueError('Invalid port')
    if ip: ipaddress.IPv4Address(ip)
    return value

def inspect_file(path):
    candidates=set()
    for call in ast.walk(ast.parse(path.read_text())):
        if not isinstance(call,ast.Call): continue
        fun=getattr(call.func,'attr',getattr(call.func,'id',''))
        if fun not in ('mavlink_connection','connect','connect_async'): continue
        args=call.args[:1]+[k.value for k in call.keywords if k.arg in ('connection_string','device','system_address')]
        for arg in args:
            if not isinstance(arg,ast.Constant) or not isinstance(arg.value,str): continue
            m=re.fullmatch(r'(udpin|udp|tcpin|tcp):(?://)?(localhost|0\.0\.0\.0|127\.0\.0\.1|):(\d+)',arg.value)
            if m:
                protocol,_,port=m.groups()
                candidates.add(endpoint('listen:'+port if protocol=='tcp' else ('tcp' if protocol=='tcpin' else 'udp')+':127.0.0.1:'+port))
    return sorted(candidates)

def validate(data):
    if not isinstance(data,dict) or set(data)-set('directory command routes automatic env requires restart_limit restart_delay delay_ms stop_seconds interrupt while_armed'.split()):
        raise ValueError('Unexpected manifest fields')
    command=data.get('command')
    if not isinstance(command,list) or not command or not all(isinstance(a,str) and '\0' not in a for a in command):
        raise ValueError('Supply an argument array')
    exe=Path(command[0])
    directory=Path(data['directory'])
    if not exe.is_absolute() or not exe.is_file() or not os.access(exe,os.X_OK) or not directory.is_absolute() or not directory.is_dir() or not os.access(directory,os.X_OK):
        raise ValueError('Check executable and working directory permissions as the service user')
    for k,cap in dict(restart_limit=255,restart_delay=300,delay_ms=10000,stop_seconds=30).items():
        if type(data.get(k,0)) is not int or not 0<=data.get(k,0)<=cap: raise ValueError('Invalid '+k)
    for k in ('automatic','interrupt','while_armed'):
        if type(data.get(k,False)) is not bool: raise ValueError('Expected boolean for '+k)
    env=data.get('env',{})
    if not isinstance(env,dict) or not all(re.fullmatch('[A-Za-z_][A-Za-z0-9_]*',k) and isinstance(v,str) and '\0' not in v for k,v in env.items()):
        raise ValueError('Invalid environment')
    for k in ('requires','routes'):
        if not isinstance(data.get(k,[]),list): raise ValueError('Expected list for '+k)
    return {endpoint(s) for s in data.get('routes',[])}

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('operation',choices=['inspect','check','install'])
    parser.add_argument('file',type=Path)
    parser.add_argument('--id')
    parser.add_argument('--replace',action='store_true')
    args=parser.parse_args()
    if args.operation=='inspect':
        print(json.dumps({'suggested_routes':inspect_file(args.file),'review_required':True},indent=2))
        return
    root=Path(os.getenv('ROTOR_HOME','/var/lib/rotor'))
    apps=root/'apps'
    key=name(args.id or args.file.stem)
    data=json.loads(args.file.read_text())
    order=[]
    routes=set()
    def visit(k,stack,automatic):
        if k in stack: raise ValueError('Dependency cycle at '+k)
        obj=data if k==key else json.loads((apps/(k+'.json')).read_text())
        if automatic and not obj.get('automatic'): raise ValueError(k+' must also be automatic')
        if k in order:return
        routes.update(validate(obj))
        for dep in obj.get('requires',[]): visit(name(dep),stack+[k],obj.get('automatic'))
        order.append(k)
    visit(key,[],False)
    if sum(s.startswith('listen:') for s in routes)>1: raise ValueError('Multiple TCP listeners')
    print(json.dumps(dict(order=order,routes=sorted(routes),automatic=data.get('automatic',False)),indent=2))
    if args.operation=='install':
        if not os.geteuid(): raise ValueError('Install as the Rotor service account')
        dest=apps/(key+'.json')
        if args.replace and (root/'state.json').exists():
            state=json.loads((root/'state.json').read_text())
            if state.get('pending'): raise ValueError('Finish parameter recovery first')
        with tempfile.NamedTemporaryFile(dir=apps,mode='w',delete=False) as tmp:
            json.dump(data,tmp,indent=2)
            tmp.flush()
            os.fsync(tmp.fileno())
        try:
            if args.replace: os.replace(tmp.name,dest)
            else: os.link(tmp.name,dest)
        finally:
            Path(tmp.name).unlink(missing_ok=True)
        print('Installed',key)
if __name__=='__main__':
    try: main()
    except (OSError,ValueError,TypeError,KeyError,SyntaxError) as e: raise SystemExit(str(e))
