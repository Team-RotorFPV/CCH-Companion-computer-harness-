let hostState
function networkAddress(root,label,route=false){
 const box=make('div','',route?'box':'')
 root.append(box)
 const pair=make('div','','pair');box.append(pair)
 const address=field(pair,label,ip(''))
 const masks=Array.from({length:33},(_,i)=>{
  const n=i?0xffffffff<<(32-i):0
  return [i,[24,16,8,0].map(b=>(n>>>b)&255).join('.')+' (/'+i+')']
 })
 const prefix=field(pair,'Subnet mask',options(make('select'),masks,24))
 const gateway=route?field(box,'Next hop',ip('')):null
 if(route)control(box,'Remove route',()=>box.remove(),'remove')
 box.value=()=>address.value+'/'+prefix.value+(route?' '+gateway.value:'')
 return box
}
const localAddress=networkAddress($('addressFields'),'Device address')
$('addStatic').onclick=()=>networkAddress($('staticRoutes'),'Destination network',true)
$('addDns').onclick=()=>{
 const row=make('div','','pair');$('dnsRows').append(row)
 field(row,'DNS server',ip(''));control(row,'Remove',()=>row.remove(),'remove')
}
const net=$('net')
function modeChanged(){
 const mode=net.elements.mode.value,wifi=['wifi','hotspot'].includes(mode)
 show('wifiFields',wifi);show('addressFields',mode==='static');show('fcField',!wifi&&mode!=='shared')
 show('defaultField',mode==='wifi'||mode==='static'||mode==='dhcp')
 for(const input of net.querySelectorAll('input,select'))input.disabled=!!input.closest('[hidden]')
 net.elements.default_route.checked=mode==='wifi';net.elements.flight.checked=false
 const devices=hostState?.allowed?.interfaces||[]
 const kind=wifi?'wifi':'ethernet'
 const types=Object.fromEntries((hostState?.devices||'').split('\n').map(row=>row.split(':').slice(0,2)))
 const filtered=devices.filter(d=>!types[d]||types[d]===kind)
 options(net.elements.dev,filtered.length?filtered:[['','No approved '+kind+' interface']])
}
net.elements.mode.onchange=modeChanged
function orderRow(value){
 const list=$('order'),box=make('div','','box');list.append(box);reorder(list,box,'Network')
 const names=Object.entries(hostState?.saved||{}).filter(([,n])=>n.mode==='wifi').map(([k])=>k)
 const select=field(box,'Saved Wi-Fi',options(make('select'),names,value));box.read=()=>select.value
}
$('addWifi').onclick=()=>orderRow()
function renderHost(info){
 hostState=info
 $('hostResult').textContent=info.devices.split('\n').map(line=>line.split(':').slice(0,3).join(' · ')).join('\n')||'No interfaces detected'
 if(info.pending)txt('hostResult','Waiting for confirmation · '+info.pending.name)
 show('pendingActions',!!info.pending)
 modeChanged()
 txt('order','')
 const order=info.recovery?.order||[]
 for(const name of order.slice(0,-1))orderRow(name)
 options($('hotspot'),[['','Disable recovery'],...Object.entries(info.saved).filter(([,n])=>n.mode==='hotspot').map(([n])=>n)],order.at(-1))
}
$('manage').onclick=()=>task(openHost)
async function openHost(){
 hostState=null
 $('hostDialog').showModal()
 const inv=await api('inventory'),board=inv.board
 $('hostDialog').querySelectorAll(':scope > details').forEach(el=>el.hidden=!!inv.sitl)
 if(inv.sitl){
  txt('hostResult','ArduCopter SITL · local simulation\n'+inv.addresses+'\nNetwork and UART changes are available on the companion computer.')
  return
 }
 options($('port'),(board.includes('Pi 4')?[2,3,4,5]:[0,1,2,3,4]).map(n=>[n,'UART '+n]),2)
 await host('status')
}
$('closeHost').onclick=()=>$('hostDialog').close()
async function host(action,extra={}){
 if(action==='status'&&(await api('inventory')).sitl){const inv=await api('inventory');txt('hostResult','ArduCopter SITL · local simulation\n'+inv.addresses+'\nNetwork and UART changes require the companion computer.');return}
 if(action==='logs')return api('host',{data:{action}})
 txt('hostResult','Checking companion…')
 try{
  const data=await api('host',{data:{action,...extra}})
  if(action==='status')renderHost(data)
  else if(action.startsWith('uart')){
   txt('hostResult',[data.model,data.device,'TX · GPIO '+data.tx_gpio+' · pin '+data.tx_pin,'RX · GPIO '+data.rx_gpio+' · pin '+data.rx_pin,...data.console,...data.conflicts,data.owners.length?'Port in use':'',data.reboot_required?'Restart the Pi to apply changes':''].filter(Boolean).join('\n'))
  }else if(action==='stage'){
   if(hostState)hostState.pending={name:data.name};show('pendingActions',true);txt('hostResult','Confirm '+data.name+' within '+data.confirm_within_seconds+' seconds or it will roll back.')
  }else{
   const pending=hostState?.pending?.name||net.elements.name.value
   renderHost(await api('host',{data:{action:'status'}}))
   if(action==='confirm'&&$('wizard').open&&hostState.saved[pending]?.flight){
    networks=hostState.saved
    options($('network'),[['','Use current network'],...Object.keys(networks).filter(n=>networks[n].flight)],pending)
   }
   txt('hostResult',action==='cancel'?'Network change rolled back.':'Settings saved.')}
 }catch(e){txt('hostResult',e.message.includes('socket unavailable')?'Host configuration is unavailable here. The Pi helper manages network and UART changes on an installed companion.':e.message)}
 $('hostDialog').scrollTop=0
}
for(const b of document.querySelectorAll('[data-host]'))b.onclick=()=>task(async()=>{
 const op=b.dataset.host
 if(op==='uart-apply'&&!await ask('Back up and modify boot settings? Reboot manually afterwards.'))return
 const order=$('hotspot').value?[...[...$('order').children].map(el=>el.read()),$('hotspot').value]:[]
 return host(op,{port:Number($('port').value),release_console:$('release').checked,order})
})
net.onsubmit=async e=>{
 e.preventDefault()
 const data=Object.fromEntries(new FormData(net))
 if(data.mode==='static')data.address=localAddress.value()
 data.routes=[...$('staticRoutes').children].map(el=>el.value()).join(',')
 data.dns=[...$('dnsRows').querySelectorAll('input')].map(el=>el.value).join(',')
 net.elements.password.value=''
 if(await ask('Change this interface? Reconnect and confirm within 90 seconds.'))task(()=>host('stage',data))
}

function deviceSummary(){
 const board=catalog.sitl?'WSL · ArduCopter simulator':catalog.board||catalog.architecture
 const detected=catalog.serial.length?'Serial devices · '+catalog.serial.map(s=>s.split('/').pop()).join(', '):'No serial devices detected'
 txt('deviceHint',board+' · '+catalog.interfaces.filter(x=>x!=='lo').join(', ')+'\n'+(catalog.sitl?'Use the SITL presets for primary and backup.':detected))
}
function setupCompanion(kind,address){
 return task(async()=>{
  if(catalog.sitl){
   txt('probeResult','This simulator uses loopback networking. Choose ArduCopter SITL in the connection list. Hardware configuration is available on the Pi.')
   return
  }
  await openHost()
  if(!hostState)return
  const sections=$('hostDialog').querySelectorAll(':scope > details')
  for(const section of sections)section.open=false
  if(kind==='uart'){
   sections[2].open=true
   const port=address.match(/ttyAMA(\d+)$/)?.[1]||($('port').options[0]?.value)
   $('port').value=port
   if(!hostState.allowed?.uart){txt('hostResult','Enable UART management in the local administrator policy first.');return}
   await host('uart-plan',{port:Number(port)})
   return
  }
  const devices=hostState.allowed?.flight?.filter(x=>hostState.allowed.interfaces.includes(x))||[]
  if(!devices.length){txt('hostResult','Approve a dedicated Ethernet interface in the local administrator policy. Keep the SSH interface separate.');return}
  sections[0].open=true
  net.reset()
  $('dnsRows').replaceChildren();$('staticRoutes').replaceChildren()
  net.elements.mode.value='static';modeChanged()
  options(net.elements.dev,devices)
  net.elements.name.value=('fc-'+identity().drone).slice(0,32)
  net.elements.flight.checked=true
  const tcp=address&&address!=='0.0.0.0'&&address!=='127.0.0.1'
  const octets=(tcp?address:'192.168.144.1').split('.')
  octets[3]=octets[3]==='2'?'3':'2'
  $('addressFields').querySelector('input').value=octets.join('.')
  $('addressFields').querySelector('select').value='24'
  txt('hostResult','Example for an isolated /24 network. Verify the subnet and choose an unused Pi address that matches the controller’s destination. Confirm the change within 90 seconds. Rotor will select the saved network for this profile.')
 })
}
$('scan').onclick=()=>task(async()=>{
 const old=[...$('connections').children].map(el=>el.read())
 catalog=await api('inventory')
 deviceSummary()
 $('connections').replaceChildren()
 for(const link of old)endpoint(false,link.startsWith(':')?'':link)
 txt('probeResult','Devices refreshed. Select a connection to test.')
})
$('probe').onclick=()=>task(async()=>{
 txt('wizardError','')
 if(!inherited('links')){
  for(const input of $('connections').querySelectorAll('select,input'))if(!input.hidden&&!input.reportValidity())return
  if(unique(values().links).length!==values().links.length)throw Error('Choose distinct connections before testing.')
 }
 if(state.router){
  if(!await ask('Stop active services to test these connections? Resume them manually afterwards.'))return
  await api('stop');await refresh()
 }
 txt('probeResult','Checking each link for a heartbeat and matching controller identity…')
 try{
  const result=await api('probe',{data:values(),create:!editing})
  txt('probeResult',result.checks.map((r,i)=>(i?'Backup '+i:'Primary')+' · '+describe(r.via)+'\n'+(r.ok?'Verified':r.error)).join('\n')+(result.checks.some(r=>!r.ok)?'\nCheck the cable, serial speed or MAVLink destination and retry.':'\nAll links verified. Continue to read parameters.'))
 }catch(e){txt('probeResult','');throw e}
})
for(const event of ['input','change'])$('connections').addEventListener(event,()=>txt('probeResult',''))
$('connections').addEventListener('click',e=>{if(e.target.closest('.mini'))txt('probeResult','')})
$('backup').addEventListener('click',()=>txt('probeResult',''))
for(const k of ['network','signed','sys'])$(k).addEventListener('change',()=>txt('probeResult',''))
