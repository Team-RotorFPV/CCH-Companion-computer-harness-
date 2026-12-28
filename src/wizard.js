const form=$('editor'), titles=['Profile and drone','Controller connections','Flight parameters','Programs and routing','Review profile']
let catalog,networks={},draft,selection,programOrder,preview,available={},shown,sharing,readKey
const make=(tag,text='',cls='')=>{const el=document.createElement(tag);el.textContent=text;el.className=cls;return el}
const unique=a=>[...new Set(a)]
function options(el,rows,val){
 el.replaceChildren()
 for(const item of rows){let [key,label]=Array.isArray(item)?item:[item,item];el.add(new Option(label,key))}
 if(val!==undefined&&val!==null&&[...el.options].some(o=>o.value===String(val)))el.value=val
 return el
}
function field(root,text,input){const el=make('label',text);el.append(input);root.append(el);return input}
function control(root,label,fn,cls=''){
 const b=make('button',label,cls);b.type='button';b.onclick=fn;root.append(b);return b
}
function check(root,text,on,fn,sub=''){
 const el=make('label','','choice'),box=make('input'),caption=make('span',text)
 box.type='checkbox';box.checked=on;box.onchange=()=>fn(box.checked)
 if(sub)caption.append(make('small',sub))
 el.append(box,caption);root.append(el);return box
}
function num(val,min=1,max=65535){
 const i=make('input');Object.assign(i,{type:'number',min,max,value:val,required:true});return i
}
function ip(val){
 const i=make('input');i.value=val;i.placeholder='192.168.1.10';i.required=true;i.inputMode='decimal'
 i.pattern='(?:(?:25[0-5]|2[0-4][0-9]|1[0-9]{2}|[1-9]?[0-9])\\.){3}(?:25[0-5]|2[0-4][0-9]|1[0-9]{2}|[1-9]?[0-9])'
 i.title='Enter four numbers from 0 to 255 separated by dots';return i
}
function reorder(list,item,label){
 const controls=make('div','','row mini');item.append(controls)
 const sync=()=>[...list.children].forEach((el,i)=>{
  el.firstChild.firstChild.textContent=label==='Link'?(i?'Backup '+i:'Primary connection'):label+' '+(i+1)
  el.querySelector('.up').hidden=i===0;el.querySelector('.down').hidden=i===list.children.length-1
  el.querySelector('.remove').hidden=label==='Link'&&list.children.length===1
 })
 controls.append(make('b','','grow'))
 control(controls,'Move up',()=>{if(item.previousElementSibling)list.insertBefore(item,item.previousElementSibling);sync()},'up')
 control(controls,'Move down',()=>{if(item.nextElementSibling)list.insertBefore(item.nextElementSibling,item);sync()},'down')
 control(controls,'Remove',()=>{item.remove();sync()},'remove')
 sync()
}
function describe(s){
 if(!s)return 'Stopped'
 const [mode,address,port]=s.split(':')
 if(mode==='listen')return 'TCP server · port '+address
 if(s.startsWith('/dev/'))return (mode.includes('ttyAMA')?'UART':'Serial')+' · '+mode.split('/').pop()+' · '+address+' baud'
 return mode.toUpperCase()+' · '+address+' · port '+port
}
function endpoint(out=false,value=''){
 const list=$(out?'destinations':'connections'),row=make('div','','box')
 list.append(row);reorder(list,row,out?'Destination':'Link')
 const types=out?[['udp','UDP · send to a device'],['broadcast','UDP · broadcast to network'],['tcp','TCP · connect to device'],['listen','TCP · accept connections']]:
 [['usb','USB cable'],['uart','UART · GPIO pins'],['udp','Ethernet · UDP listener'],['tcp','Ethernet · TCP client']]
 const shortcuts=out?new Map([['udp:127.0.0.1:14550','Mission Planner · this computer'],['listen:5760','Ground station · TCP server']]):new Map()
 if(!out){
  if(catalog.sitl){shortcuts.set('udp:127.0.0.1:14650','ArduCopter SITL · primary');shortcuts.set('udp:127.0.0.1:14651','ArduCopter SITL · backup')}
  for(const preset of catalog.presets)for(const link of preset.links)if(!shortcuts.has(link))shortcuts.set(link,preset.name+' · '+describe(link))
 }
 const rows=[...[...shortcuts].map(([key,label])=>['preset'+key,label]),...types]
 let selected=value&&shortcuts.has(value)?'preset'+value:value.startsWith('/dev/')?(/tty(AMA|S|THS)/.test(value)?'uart':'usb'):value.split(':')[0]
 if(!value&&!out)selected=rows.find(([k])=>k.startsWith('preset')&&![...list.children].some(el=>el!==row&&el.read?.()===k.slice(6)))?.[0]||'usb'
 const kind=field(row,out?'Destination type':'Connection type',options(make('select'),rows,selected))
 const body=make('div');row.append(body)
 function draw(saved=''){
  body.replaceChildren();const mode=kind.value
  if(mode.startsWith('preset')){
   const s=mode.slice(6);row.read=()=>s;body.append(make('small',describe(s)));return
  }
  const pair=make('div','','pair');body.append(pair)
  const [a,b,c]=saved.split(':')
  if(['usb','uart'].includes(mode)){
   const devices=unique([...(saved?[a]:[]),...catalog.serial.filter(d=>/tty(AMA|S|THS)/.test(d)===(mode==='uart'))])
   const dev=field(pair,'Serial device',options(make('select'),devices.map(d=>[d,d.split('/').pop()])))
   if(mode==='uart')control(body,'Set up GPIO serial',()=>setupCompanion('uart',dev.value))
   if(mode==='usb')body.append(make('small','Prefer a persistent USB device ID. Use Scan devices after connecting the cable.'))
   if(!devices.length){dev.add(new Option('No device detected',''));body.append(make('small','Connect the device or enable UART in Network & UART, then refresh.'))}
   dev.required=true
   const baud=field(pair,'Baud rate',options(make('select'),unique(['9600','38400','57600','115200','230400','460800','921600','1500000',...(b?[b]:[])]),b||'115200'))
   row.read=()=>dev.value+':'+baud.value
  }else if(mode==='listen'){
   const port=field(pair,'Listen port',num(b||5760,1024));row.read=()=>'listen:'+port.value
   body.append(make('small','Clients on any reachable network can connect. Use a trusted network.'))
  }else{
   if(!out)control(body,'Set up Ethernet',()=>setupCompanion('ethernet',mode==='tcp'?addr.value:''))
   const local=!out&&mode==='udp'
   const addr=field(pair,local?'Listen address':mode==='broadcast'?'Broadcast address':out?'Destination IP':'Controller IP',ip(b||(local?'0.0.0.0':mode==='broadcast'?'255.255.255.255':'')))
   const port=field(pair,'Port',num(c||(mode==='tcp'?5760:14550)))
   if(local){
    const addresses=unique(['0.0.0.0','127.0.0.1',...(catalog.addresses.match(/\b(?:\d+\.){3}\d+(?=\/)/g)||[]),...(b?[b]:[])])
    const choice=options(make('select'),[...addresses.map(x=>[x,x==='0.0.0.0'?'All interfaces':x]),['other','Other address']],addr.value)
    addr.before(choice);addr.hidden=true;choice.onchange=()=>{addr.hidden=choice.value!=='other';addr.value=addr.hidden?choice.value:''}
   }
   row.read=()=>(mode==='broadcast'?'udp':mode)+':'+addr.value+':'+port.value
  }
 }
 kind.onchange=()=>draw();draw(value)
}
function identity(){
 const name=$('profileChoice').value||form.elements.profile.value.trim(),drone=$('droneChoice').value||form.elements.drone.value.trim()
 return {profile:name,drone}
}
const inheritLabels={links:'Controller links',network:'Flight network',managed:'Parameter selection',apps:'Programs',routes:'Extra routes'}
function parents(){
 const {profile,drone}=identity()
 const eligible=catalog.presets.filter(x=>x.name.split('/')[0]===profile&&x.name.split('/')[1]!==drone&&!x.parent)
 options($('parent'),[['','Independent settings'],...eligible.map(x=>x.name.split('/')[1])],$('parent').value||draft.parent)
 show('sharing',!!eligible.length);show('shares',!!$('parent').value)
}
function inherited(k){return !!$('parent').value&&sharing.has(k)}
function values(){
 const data={...identity(),parent:$('parent').value,inherit:$('parent').value?[...sharing]:[],links:[...$('connections').children].map(e=>e.read()),routes:[...$('destinations').children].map(e=>e.read()),apps:programOrder,managed:$('policy').value==='pick'?[...selection]:[],full:$('policy').value==='all',network:$('network').value,signed:$('signed').checked,failover:$('failover').value}
 for(const k of ['sys','loss_seconds','retry_seconds'])data[k]=Number($(k).value)
 return data
}
function stamp(){
 const {profile,drone,sys,links,signed,network,parent,inherit}=values()
 return JSON.stringify([profile,drone,sys,links,signed,network,parent,inherit])
}
const names={RTL_ALT_M:'Return altitude (m)',RTL_ALT:'Return altitude (cm)',RTL_SPEED:'Return speed',WPNAV_SPEED:'Waypoint speed',PILOT_SPEED_UP:'Pilot climb speed',SIM_SPEEDUP:'Simulation speed',RTL_LOIT_TIME:'Return loiter time',RTL_ALT_FINAL:'Final return altitude',RTL_ALT_FINAL_M:'Final return altitude (m)'}
const groups={RTL:'Return to launch',SIM:'Simulation',GPS:'GPS',SERIAL:'Serial ports',BATT:'Battery',PILOT:'Pilot controls',WPNAV:'Waypoint navigation',ARMING:'Arming',FENCE:'Geofence',FS:'Failsafes',ATC:'Attitude control',COMPASS:'Compass',RC:'Radio control',INS:'Inertial sensors',MOT:'Motors'}
const category=k=>k.split('_')[0].replace(/[0-9]+$/,'')
const pretty=k=>names[k]||k.replaceAll('_',' ')
function choices(){
 const pick=$('policy').value==='pick'
 show('picker',pick&&!inherited('managed'))
 txt('policyHint',!inherited('managed')&&!$('policy').value?'The snapshot is saved separately. Choose which values Rotor should write after review.':inherited('managed')?'The parent supplies the parameter selection. Values remain specific to this drone.':!pick?$('policy').value==='all'?'Review every difference, including calibration and hardware settings.':'Rotor will leave the live values alone.':!Object.keys(available).length?'Read the controller to see available settings.':'Select settings to restore. Edit opens the description and available values.')
 txt('choices','')
 const term=$('query').value.toLowerCase()
 const matches=unique([...selection,...Object.keys(available)]).filter(k=>(!$('selectedOnly').checked||selection.has(k))&&(!$('group').value||category(k)===$('group').value)&&parameterMatch(k,wizardDocs[k],term))
 if(term)matches.sort((a,b)=>Number(pretty(b).toLowerCase().startsWith(term))-Number(pretty(a).toLowerCase().startsWith(term)))
 const update=()=>txt('picked',selection.size+' selected · '+matches.length+' results')
 for(const k of matches.slice(0,shown)){
  const val=available[k]?.[0]
  const info=wizardDocs[k]||{},row=make('div','','optionRow')
  $('choices').append(row)
  const box=check(row,pretty(k),selection.has(k),on=>{if(on)selection.add(k);else selection.delete(k);update()},k+(val===undefined?'':' · '+labelValue(info,val)))
  box.disabled=info.ReadOnly==='True'
  if(info.Description)box.nextSibling.append(make('small',info.Description,'explain'))
  if(val!==undefined)control(row,box.disabled?'View':'Edit',()=>editValue(k,val,available[k][1],true))
 }
 update();show('moreChoices',matches.length>shown)
}
function loadParams(map){
 available=map;shown=60;$('query').value='';$('selectedOnly').checked=false
 const cats=unique(Object.keys(map).map(category)).sort()
 options($('group'),[['','All categories'],...cats.map(x=>[x,groups[x]||x])]);choices()
}
function programs(){
 const root=$('programs');root.replaceChildren()
 for(const [name,reason] of Object.entries(catalog.invalid||{}))root.append(make('p',name+' · '+reason))
 const ids=unique([...programOrder,...Object.keys(catalog.apps)])
 if(!ids.length)root.append(make('p','No installed programs. You can still use telemetry and parameters.','muted'))
 for(const name of ids){
  const a=catalog.apps[name]
  const dep=a?.requires||[]
  const info=a?[a.automatic?'Starts automatically':'Manual start',...a.routes.map(describe),...(dep.length?['Requires '+dep.join(', ')]:[])].join(' · '):'Unavailable. Remove to save.'
  const idx=programOrder.indexOf(name)
  const el=check(root,(idx<0?'':(idx+1)+'. ')+name,idx>=0,on=>{
   if(on){const visit=(k,seen=new Set())=>{if(seen.has(k))return;seen.add(k);for(const d of catalog.apps[k]?.requires||[])visit(d,seen);if(!programOrder.includes(k))programOrder.push(k)};visit(name)}
   else {
    const removed=new Set([name])
    for(const x of programOrder)if(catalog.apps[x]?.requires.some(d=>removed.has(d)))removed.add(x)
    programOrder=programOrder.filter(x=>!removed.has(x))
   }
   programs()
  },info)
  if(idx>0&&!dep.includes(programOrder[idx-1]))control(root,'Move '+name+' up',()=>{programOrder.splice(idx,1);programOrder.splice(idx-1,0,name);programs()},'subtle')
 }
}
function recap(){
 const data=values(),root=$('recap');root.replaceChildren()
 const shared=(k,val)=>inherited(k)?'From '+data.parent:val
 const lines=[['Profile',data.profile],['Drone',data.drone],['Connections',shared('links',data.links.map(describe).join(' → '))],['Defaults',preview?Object.keys(preview.baseline).length+' values from controller':editing?'Keep saved snapshot':'Capture after saving'],['Restore',shared('managed',data.full?'All changed writable values':data.managed.length?data.managed.join(', '):'Keep live values')],['Programs',shared('apps',data.apps.join(', ')||'None')],['Program routes',shared('apps',unique(data.apps.flatMap(a=>catalog.apps[a]?.routes||[])).map(describe).join(', ')||'None')],['Extra routes',shared('routes',data.routes.map(describe).join(', ')||'None')]]
 for(const [k,v] of lines){const r=make('div','','line');r.append(make('b',k),make('span',v));root.append(r)}
}
function step(i){
 page=i;txt('wizardError','')
 document.querySelectorAll('.page').forEach((el,j)=>el.hidden=i!==j)
 txt('step','Step '+(i+1)+' of '+titles.length);txt('heading',titles[i]);show('back',i>0);txt('next',i===4?'Save profile':'Continue')
 $('track').replaceChildren(...titles.map((s,n)=>make('i','',n<=i?'filled':'')))
 for(const [k,el] of Object.entries({links:'linkFields',network:'networkField',apps:'appFields',routes:'routeFields'}))show(el,!inherited(k))
 if(i===2){
  $('policy').parentElement.hidden=inherited('managed')
  if(!Object.keys(draft.baseline||{}).length&&readKey!==stamp()){edits={};preview=null;if(readKey!==null)selection.clear();loadParams({});txt('readState','')}
  show('readBox',!Object.keys(draft.baseline||{}).length);choices()
 }
 if(i===4)recap()
 if(i===1)txt('probeResult','')
 $('wizard').scrollTop=0
}
async function openWizard(edit){
 editing=edit;form.reset()
 catalog=await api('inventory');deviceSummary();txt('probeResult','')
 const hostInfo=await api('host',{data:{action:'status'}}).catch(()=>null)
 networks=hostInfo?.saved||{}
 draft=edit?await api('raw'):{}
 edits={};preview=null;readKey=null;programOrder=[...(draft.apps||[])];sharing=new Set(draft.inherit||[]);selection=new Set(draft.managed||[])
 for(const k of ['profile','drone']){
  const list=unique(catalog.presets.map(x=>x.name.split('/')[k==='profile'?0:1]))
  const el=$(k+'Choice')
  options(el,[['','New '+k],...list],draft[k]||(k==='drone'?(p?.drone||list[0]):''))
  el.toggleAttribute('inert',edit);el.parentElement.hidden=edit
  const input=form.elements[k];input.value=draft[k]||'';input.readOnly=edit
  el.onchange=()=>{show(k+'Name',edit||!el.value);parents()}
  input.oninput=parents;show(k+'Name',edit||!el.value)
 }
 $('parent').value='';parents();$('parent').onchange=()=>show('shares',!!$('parent').value)
 txt('shares','')
 for(const [k,text] of Object.entries(inheritLabels))check($('shares'),text,sharing.has(k),on=>on?sharing.add(k):sharing.delete(k))
 options($('network'),[['','Use current network'],...unique([...Object.keys(networks).filter(n=>networks[n].flight),...(draft.network?[draft.network]:[])])],draft.network)
 txt('connections','');txt('destinations','')
 const same=catalog.presets.find(x=>x.name.endsWith('/'+identity().drone)&&x.links.length)
 function fillLinks(){
  const saved=catalog.presets.find(x=>x.name.endsWith('/'+identity().drone)&&x.links.length)
  txt('connections','')
  for(const link of draft.links||saved?.links||[''])endpoint(false,link)
  if(!$('connections').childElementCount)endpoint()
  $('sys').value=draft.sys||saved?.sys||1
 }
 const onDrone=$('droneChoice').onchange
 $('droneChoice').onchange=()=>{onDrone();fillLinks()}
 fillLinks()
 if(!$('connections').childElementCount)endpoint()
 for(const route of draft.routes||[])endpoint(true,route)
 for(const k of ['sys','loss_seconds','retry_seconds','failover'])$(k).value=draft[k]||({sys:same?.sys||1,loss_seconds:5,retry_seconds:3,failover:'ground'})[k]
 $('signed').checked=!!draft.signed
 $('policy').value=draft.full?'all':selection.size?'pick':'none'
 wizardDocs=await metadata(state.drones[draft.drone],draft.baseline);loadParams(draft.baseline||{});programs()
 form.querySelectorAll('details').forEach(d=>d.open=false)
 step(0);$('wizard').showModal()
}
$('backup').onclick=()=>endpoint()
$('addRoute').onclick=()=>endpoint(true)
$('cancel').onclick=()=>$('wizard').close()
$('back').onclick=()=>step(page-1)
$('moreChoices').onclick=()=>{shown+=60;choices()}
for(const key of ['group','policy','query','selectedOnly'])$(key).oninput=()=>{shown=60;choices()}
$('discover').onclick=()=>task(async()=>{
 if(state.router){
  if(!await ask('Stop the active programs and router to read this controller? Cancelling the wizard will leave them stopped.'))return
  await api('stop');await refresh()
 }
 txt('wizardError','');txt('readState','Checking connection and reading settings…')
 try{
  preview=null;readKey=null;preview=await api('discover',{data:values(),create:!editing});readKey=stamp()
  if(!editing&&$('policy').value==='none')$('policy').value='';edits={};wizardDocs=await metadata(preview.uid,preview.baseline);loadParams(preview.baseline)
  txt('readState',Object.keys(available).length+' settings read · '+describe(preview.via))
 }catch(e){txt('readState','');throw e}
})
form.onsubmit=async e=>{
 e.preventDefault();if(busy)return
 txt('wizardError','')
 for(const el of document.querySelectorAll('.page')[page].querySelectorAll('input,select'))if(!el.closest('[hidden]')&&!el.reportValidity()){el.closest('details')?.setAttribute('open','');el.reportValidity();return}
 const data=values(),fail=m=>txt('wizardError',m)
 if(!editing&&state.profiles.some(x=>x.id===data.profile+'/'+data.drone))return fail('This profile already exists for this drone. Choose another name or edit the existing profile.')
 if(page===1&&!inherited('links')&&unique(data.links).length!==data.links.length)return fail('Choose a different backup connection.')
 if(page===2&&!inherited('managed')&&!$('policy').value)return fail('Choose a restore policy before continuing.')
 if(page===3&&!inherited('apps')&&programOrder.some(n=>!catalog.apps[n]))return fail('Remove unavailable programs before saving.')
 if(page===2&&$('policy').value==='pick'&&!inherited('managed')&&!selection.size)return fail('Select a setting or choose to keep all live values.')
 if(page<4)return step(page+1)
 if(data.failover==='always'&&!await ask('Allow automatic link switching while armed?'))return
 task(async()=>{id=(await api('save',{data,create:!editing,capture_uid:preview?.uid,edits})).id;$('wizard').close();show('output',false);await refresh()})
}
