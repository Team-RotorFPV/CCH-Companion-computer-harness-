"""Run with the extracted ArduPilot source directory as the only argument."""
import gzip, json, re, shutil, subprocess, sys
from pathlib import Path
root=Path(sys.argv[1]).resolve()
version=re.search(r'#define THISFIRMWARE "ArduCopter V(\d+\.\d+\.\d+)"',(root/'ArduCopter/version.h').read_text())[1]
assert version in ('4.6.3','4.7.3'), 'Add a firmware match in core.rs and parameters.js first'
subprocess.run([sys.executable,'Tools/autotest/param_metadata/param_parse.py','--vehicle','ArduCopter','--format','json'],cwd=root,check=True)
data=json.loads((root/'apm.pdef.json').read_text())
params={k:{field:value for field,value in v.items() if field not in ['path','User']} for g in data.values() if isinstance(g,dict) for k,v in g.items() if isinstance(v,dict) and 'Description' in v}
# The upstream parser omits this shared vehicle parameter. Use only Copter flags.
group=(root/'libraries/AP_Vehicle/AP_Vehicle.cpp').read_text().split('@Param: FLTMODE_GCSBLOCK',1)[1].split('AP_GROUPINFO',1)[0]
params['FLTMODE_GCSBLOCK']={k:re.search('@'+k+': (.*)',group)[1] for k in ('DisplayName','Description')}
params['FLTMODE_GCSBLOCK']['Bitmask']=dict(re.findall(r'@Bitmask\{Copter\}: (\d+):([^\n]+)',group))
assert len(params['FLTMODE_GCSBLOCK']['Bitmask'])>=20
# Copter 4.6.3's parser misses these SITL-only groups and AP_Vector3f fields.
# Names and meanings follow libraries/SITL/SITL.cpp and the corresponding SIM_* classes.
if version=='4.6.3':
    def sim(key,title,**fields):
        params.setdefault('SIM_'+key,dict(DisplayName=title,Description='Simulation only. '+title+'.',**fields))
    vectors=dict(ACC_TRIM='Accelerometer trim',MAG_ALY='Local magnetic anomaly',MAG_MOT='Magnetic interference from motors',SONAR_POS='Sonar position offset',VIB_FREQ='Vibration frequency',SHIP_OFS='Ship position offset')
    for n in range(1,4):
        for suffix,label in dict(DIA='diagonal calibration',ODI='off-diagonal calibration',OFS='offset').items():
            vectors[f'MAG{n}_{suffix}']=f'Magnetometer {n} {label}'
        sim(f'IMUT{n}_ENABLE',f'IMU {n} temperature calibration',Values={'0':'Disabled','1':'Enabled','2':'Learn calibration'},RebootRequired='True')
    for key,title in vectors.items():
        for axis in 'XYZ':sim(key+'_'+axis,title+' · '+axis+' component')
    for n in ('','2'):
        sim('ARSPD'+n+'_RND','Airspeed sensor '+(n or '1')+' noise')
        sim('ARSPD'+n+'_OFS','Airspeed sensor '+(n or '1')+' offset')
    for key,title in dict(FTOWESC_ENA='FETtec OneWire ESCs',IE24_ENABLE='Intelligent Energy generator',PARA_ENABLE='Parachute',RICH_ENABLE='RichenPower generator',TA_ENABLE='Tone alarm',SHIP_ENABLE='Moving ship').items():
        sim(key,title+' simulation',Values={'0':'Disabled','1':'Enabled'})
    sim('FTOWESC_POW','Power by FETtec ESC ID',Bitmask={str(i):f'ESC {i+1}' for i in range(12)})
    for key,title in dict(IE24_ERROR='Generator error code to report',IE24_STATE='Forced generator state',PARA_PIN='Parachute output pin',PLD_ALT_LMT='Maximum altitude for precision landing detection',PLD_DIST_LMT='Maximum lateral range for precision landing detection',RICH_CTRL='Generator spinner servo pin',SHIP_DSIZE='Size of the ship deck',SHIP_PSIZE='Size of the ship path',SHIP_SPEED='Ship speed',SHIP_SYSID='Ship MAVLink system ID').items():
        sim(key,title)
readonly=sorted(k for k,v in params.items() if v.get("ReadOnly")=="True")
Path('src/readonly.txt' if version=='4.7.3' else f'src/readonly-{version}.txt').write_text('\n'.join(readonly)+'\n')
Path(f'src/copter-{version}.json.gz').write_bytes(gzip.compress(json.dumps(params,separators=(',',':')).encode(),mtime=0))
shutil.copyfile(root/'COPYING.txt','packaging/ArduPilot-COPYING.txt')
print(len(params),'definitions,',len(readonly),'read only')
