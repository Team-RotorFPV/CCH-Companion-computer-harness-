let parameterDocs={},wizardDocs={},edits={}
const guides=new Map()
async function metadata(uid,map){
 if(!map?.FLTMODE1)return {}
 const version=uid?.endsWith('-040703ff')&&map.RTL_ALT_M?'4.7.3':uid?.endsWith('-04060380')&&map.RTL_ALT?'4.6.3':null
 if(!version)return {}
 if(!guides.has(version)){
  const response=await fetch('/copter-'+version+'.json',{headers:{'X-Rotor':'dashboard'}})
  if(!response.ok)throw Error('Could not load the offline ArduCopter parameter guide. Refresh the dashboard.')
  const guide=await response.json()
  Object.defineProperty(guide,'version',{value:version})
  guides.set(version,guide)
 }
 return guides.get(version)
}
const sortedValues=values=>Object.entries(values||{}).sort(([a],[b])=>Number(a)-Number(b))
function labelValue(meta,value){
 const entry=sortedValues(meta?.Values).find(([v])=>Math.fround(+v)===Math.fround(value))
 if(entry)return entry[1]+' ('+entry[0]+')'
 if(meta?.Bitmask){
  const flags=sortedValues(meta.Bitmask).filter(([bit])=>value&(1<<Number(bit)))
  return flags.length?flags.length+' selected · '+value:String(value)
 }
 return value+(meta?.Units?' '+meta.Units:'')
}
function parameterMatch(key,meta,term){
 const text=[key,pretty(key),meta?.DisplayName,meta?.Description,...Object.values(meta?.Values||{}),...Object.values(meta?.Bitmask||{})].join(' ').toLowerCase()
 return term.trim().toLowerCase().split(/\s+/).every(word=>text.includes(word))
}
function parameterRows(){
 const root=$('params');root.replaceChildren()
 const term=$('filter').value.trim().toLowerCase()
 const items=Object.entries(p.baseline).filter(([k])=>{
  const m=parameterDocs[k]
  if($('paramType').value==='managed'&&(!p.full&&!p.managed.includes(k)||m?.ReadOnly==='True'))return false
  if($('paramType').value==='options'&&!m?.Values)return false
  if($('paramType').value==='flags'&&!m?.Bitmask)return false
  return parameterMatch(k,m,term)
 })
 const rank=k=>k.toLowerCase()===term?0:k.toLowerCase().startsWith(term)?1:pretty(k).toLowerCase().startsWith(term)?2:3
 if(term)items.sort(([a],[b])=>rank(a)-rank(b))
 show('more',items.length>limit)
 txt('paramStats',items.length+(items.length===1?' setting · ':' settings · ')+(parameterDocs.version?'ArduCopter '+parameterDocs.version:'No matching firmware guide'))
 if(!items.length)root.append(make('p',Object.keys(p.baseline).length?'No matches. Try another filter.':'Capture defaults to browse this controller.','muted'))
 for(const [name,[value,kind]] of items.slice(0,limit)){
  const m=parameterDocs[name]||{}
  const b=control(root,'',()=>editValue(name,value,kind),'setting')
  const desc=make('span','', 'desc')
  desc.append(make('b',m.DisplayName||pretty(name)),make('small',name+(m.ReadOnly==='True'?' · Read only':(p.full||p.managed.includes(name))?' · Managed':'')),make('span',m.Description||'No description for this firmware.','explain'))
  b.append(desc,make('span',labelValue(m,value)+'  ›','settingValue'))
 }
}
$('paramType').onchange=()=>{limit=100;params()}
function editValue(key,value,kind,inWizard=false){
 const m=(inWizard?wizardDocs:parameterDocs)[key]||{},d=$('valueDialog')
 const locked=!!state.pending||m.ReadOnly==='True',bits=sortedValues(m.Bitmask),values=sortedValues(m.Values)
 const range=m.Range
 txt('valueTitle',m.DisplayName||pretty(key));txt('valueName',key)
 txt('valueHelp',m.Description||'No matching description for this firmware. The raw saved value is shown.')
 const help=['Saved · '+labelValue(m,value)]
 if(range)help.push('Range · '+range.low+' to '+range.high+(m.Units?' '+m.Units:''))
 if(m.Increment)help.push('Increment · '+m.Increment)
 if(m.RebootRequired==='True')help.push('Reboot required after applying')
 if(m.Calibration==='True')help.push('Calibration')
 if(locked)help.push('Read only')
 txt('limits',help.join('   •   '))
 const pick=$('enumValue'),number=$('numeric')
 const selected=values.find(([v])=>Math.fround(+v)===Math.fround(value))
 const rows=values.map(([k,label])=>[k,label+' ('+k+')'])
 if(!selected&&!range&&values.length)rows.unshift([String(value),'Current value ('+value+')'])
 if(values.length&&range)rows.push(['custom','Custom value…'])
 options(pick,rows,selected?.[0]??(range?'custom':String(value)))
 show('enumLabel',!!values.length);pick.disabled=locked
 const update=()=>{
  const numeric=!bits.length&&(!values.length||pick.value==='custom')
  show('numLabel',numeric);number.disabled=locked||!numeric
 }
 number.value=value;number.step=kind===9?'any':'1'
 number.removeAttribute('min');number.removeAttribute('max')
 if(range&&Number.isFinite(+range.low)&&Number.isFinite(+range.high)){
  number.min=Math.min(+range.low,value);number.max=Math.max(+range.high,value)
 }
 pick.onchange=update;update()
 const flags=$('flags');flags.replaceChildren();show('flags',bits.length>0)
 let mask=value|0
 for(const [bit,label] of bits){
  const flag=1<<Number(bit)
  check(flags,label,!!(mask&flag),on=>{mask=on?mask|flag:mask&~flag},'Bit '+bit).disabled=locked
 }
 const allow=!locked&&(inWizard?$('policy').value==='pick'&&!inherited('managed'):!p.full&&!p.inherit.includes('managed'))
 show('manageLabel',allow)
 const original=inWizard?selection.has(key):p.managed.includes(key)
 $('manageValue').checked=original
 const explain=()=>txt('valueNote',state.pending?'Resolve the interrupted upload before editing.':locked?'This setting is read only. Rotor skips it during restoration.':(inWizard?'Changes stay in this draft until you save the profile.':'Saving does not change the flight controller.')+(allow&&!$('manageValue').checked?' Check Restore on activation to apply this setting on future profile switches.':''))
 $('manageValue').onchange=explain
 show('saveValue',!locked);txt('saveValue',inWizard?'Use value':'Save default')
 txt('dismiss',locked?'Close':'Cancel')
 explain()
 txt('valueError','')
 $('valueForm').onsubmit=async e=>{
  e.preventDefault()
  if(locked||busy)return
  const result=bits.length?(kind===2?mask<<24>>24:kind===4?mask<<16>>16:mask):Number(number.disabled?pick.value:number.value)
  const manage=$('manageValue').checked
  if(inWizard){
   edits[key]=result;available[key][0]=result
   if(allow){if(manage)selection.add(key);else selection.delete(key)}
   choices();d.close();return
  }
  $('saveValue').disabled=true
  try{
   await api('edit',{name:key,value:result,manage:allow?manage:undefined})
   await refresh();d.close()
   txt('msg',key+' saved. '+(manage||p.full?'Included on activation.':'Not selected for activation.'))
  }catch(e){txt('valueError',e.message)}
  finally{$('saveValue').disabled=false}
 }
 $('dismiss').onclick=()=>d.close()
 d.showModal();d.scrollTop=0
}
