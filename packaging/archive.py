#!/usr/bin/python3 -I
"""Local, offline backup. Copy trusted files only, never extract archive paths."""
import json,os,re,sys,fcntl,time,shutil
from pathlib import Path

def checked(name):
    return bool(re.fullmatch(r'[A-Za-z0-9_.-]{1,64}',name)) and name not in ['.','..']

def archive(root,mode,destination):
    state=root/'state.json'
    if mode=='backup':
        data=dict(format=1,state=json.loads(state.read_text()),apps={})
        for file in (root/'apps').glob('*.json'):
            if file.is_file() and not file.is_symlink() and checked(file.stem):
                data['apps'][file.stem]=json.loads(file.read_text())
        with destination.open('x') as f:
            json.dump(data,f,indent=2)
        return
    if mode!='recover':
        raise ValueError('Use backup or recover')
    data=json.loads(destination.read_text())
    if data['format']!=1 or data['state'].get('pending'):
        raise ValueError('Unsupported or interrupted profile set')
    s=data['state']
    for k,p in s['profiles'].items():
        if not checked(p['profile']) or not checked(p['drone']) or k!=p['profile']+'/'+p['drone']:
            raise ValueError('Invalid profile')
    for name in data['apps']:
        if not checked(name):
            raise ValueError('Invalid manifest name')
    with (root/'daemon.lock').open('a') as lock:
        fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
        previous=root/('before-restore-'+str(time.time_ns()))
        previous.mkdir()
        if state.exists():
            shutil.copyfile(state,previous/'state.json')
        apps=root/'apps'
        staged=previous/'incoming'
        staged.mkdir()
        for name,manifest in data['apps'].items():
            (staged/(name+'.json')).write_text(json.dumps(manifest,indent=2))
        s.update(resume=False,active='')
        (previous/'incoming-state').write_text(json.dumps(s,indent=2))
        if apps.exists():
            apps.rename(previous/'apps')
        try:
            staged.rename(apps)
            (previous/'incoming-state').replace(state)
        except Exception:
            if apps.exists():
                apps.rename(staged)
            if (previous/'apps').exists():
                (previous/'apps').rename(apps)
            raise
        print('Restored in manual mode. Previous files in',previous)
if __name__=='__main__':
    os.umask(0o077)
    if os.geteuid()==0 or len(sys.argv)!=3:
        sys.exit('Run as the Rotor service account with backup|recover FILE')
    archive(Path(os.environ.get('ROTOR_HOME','/var/lib/rotor')),sys.argv[1],Path(sys.argv[2]))
