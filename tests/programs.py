"""Offline registration, inference and preflight checks."""
import os,json,sys,subprocess,tempfile
from pathlib import Path

with tempfile.TemporaryDirectory() as root:
    base=Path(root)
    (base/'apps').mkdir()
    def invoke(op,file,ok=True,*opts):
        result=subprocess.run([sys.executable,'packaging/program.py',op,str(file),*opts],capture_output=True,text=True,env=dict(os.environ,ROTOR_HOME=root))
        assert (result.returncode==0)==ok,result
        return result.stdout
    source=base/'example.py'
    source.write_text("""raise Exception('never execute while inspecting')
mavutil.mavlink_connection('udpin:0.0.0.0:14800')
connect('tcp:localhost:5760')
mavutil.mavlink_connection(device='tcpin:127.0.0.1:15800')
mavutil.mavlink_connection(dynamic_url)
""")
    assert json.loads(invoke('inspect',source))['suggested_routes']==['listen:5760','tcp:127.0.0.1:15800','udp:127.0.0.1:14800']
    first=base/'first.json'
    second=base/'second.json'
    cmd=dict(directory=root,command=['/bin/sleep','20'])
    for invalid in [dict(command=['relative']),dict(automatic=1),dict(typo=1),dict(requires=['missing']),dict(routes=['udp:abc:5']),dict(routes=['listen:9000','listen:9001']),dict(restart_limit=300)]:
        first.write_text(json.dumps(dict(cmd,**invalid)))
        invoke('check',first,False)
    first.write_text(json.dumps(dict(cmd,routes=['udp:127.0.0.1:14800'])))
    invoke('install',first)
    invoke('install',first,False)
    second.write_text(json.dumps(dict(cmd,requires=['first'],automatic=True)))
    invoke('check',second,False)
    second.write_text(json.dumps(dict(cmd,requires=['first'])))
    assert json.loads(invoke('check',second))==dict(order=['first','second'],routes=['udp:127.0.0.1:14800'],automatic=False)
    invoke('install',second)
    first.write_text(json.dumps(dict(cmd,requires=['second'])))
    invoke('install',first,False,'--replace')
    print('PASS registration, dependency and route validation, static discovery')
