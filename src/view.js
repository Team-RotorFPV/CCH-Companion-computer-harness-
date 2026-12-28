const paths={
 link:'M10 13a5 5 0 0 0 7 .3l3-3a5 5 0 0 0-7-7l-2 2 M14 11a5 5 0 0 0-7-.3l-3 3a5 5 0 0 0 7 7l2-2',
 sliders:'M3 6h4m4 0h10M3 12h10m4 0h4M3 18h2m4 0h12 M7 4h4v4H7zM13 10h4v4h-4zM5 16h4v4H5z',
 chip:'M5 5h14v14H5zM9 9h6v6H9zM9 2v3m6-3v3M9 19v3m6-3v3M2 9h3m-3 6h3M19 9h3m-3 6h3',
 wifi:'M2 8q10-9 20 0M5 12q7-6 14 0M8 16q4-4 8 0M12 19h.1',
 logs:'M4 3h16v18H4zM8 8h8M8 12h8M8 16h5',
 apps:'M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z',
 route:'M3 7h17m-5-5 5 5-5 5M21 17H4m5-5-5 5 5 5',
 refresh:'M20 10a8.5 8.5 0 1 0-.7 6M20 4v6h-6',
 profile:'M3 6l9-4 9 4-9 4zM3 11l9 4 9-4M3 16l9 4 9-4',
}
function icon(name){
 const el=document.createElementNS('http://www.w3.org/2000/svg','svg')
 el.setAttribute('viewBox','0 0 24 24');el.setAttribute('width',19);el.setAttribute('height',19);el.setAttribute('aria-hidden','true')
 el.innerHTML='<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d="'+paths[name]+'"/>'
 return el
}
document.querySelectorAll('[data-icon]').forEach(el=>el.prepend(icon(el.dataset.icon)))
for(const el of document.querySelectorAll('.mark'))el.innerHTML='<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M7 7l10 10M7 17L17 7"/><circle cx="6" cy="6" r="3.2"/><circle cx="18" cy="6" r="3.2"/><circle cx="6" cy="18" r="3.2"/><circle cx="18" cy="18" r="3.2"/></svg>'
$('closeOutput').onclick=()=>show('output',false)
function drawer(on){$('console').classList.toggle('open',on)}
$('drawer').onclick=()=>drawer(true);$('scrim').onclick=()=>drawer(false)
$('nav').addEventListener('click',e=>{if(e.target.closest('button'))drawer(false)})
document.addEventListener('keydown',e=>{if(e.key==='Escape')drawer(false)})
function profileStatus(){
 const active=state.active===id,live=active&&!!state.router,stale=live&&state.heartbeat_ms>=1000*(p?.loss_seconds||5)
 txt('stateLabel',stale?'Heartbeat lost':live?'Connected':state.reconnecting&&active?'Reconnecting':active?'Services stopped':'Saved profile')
 $('stateLabel').classList.toggle('good',live&&!stale)
 txt('health',stale?'Waiting for controller':live?(state.armed?'Armed':'Disarmed')+' · Heartbeat '+state.heartbeat_ms+' ms ago':active?'Resume without writing parameters.':p&&Object.keys(p.baseline).length?'Ready for review':'Capture defaults to enable activation.')
 for(const [op,visible] of Object.entries({resume:active&&!live&&!state.pending,activate:!!p&&Object.keys(p.baseline).length>0&&(!active||!!state.pending),diff:!!p&&Object.keys(p.baseline).length>0,stop:!!state.router&&active,fallback:live&&p?.links.length>1,restore:active})){
 const b=document.querySelector('[data-op="'+op+'"]');if(b)b.hidden=!visible||!!state.pending
 }
}
function present(result){
 if(result.lines)return result.lines
 if(result.message)return result.message
 if(result.captured)return result.captured+' settings saved from the controller.'
 if(result.selected)return result.selected+' is active.'
 if(result.ok)return 'Done'
 if(result.uid)return 'Connected through '+describe(result.via)+'\nController ID · '+result.uid
 if(result.architecture)return [result.board||result.architecture,result.os,'Interfaces · '+result.interfaces.join(', '),'Serial devices · '+(result.serial.join(', ')||'None'),result.addresses].join('\n')
 if(!Object.keys(result).length)return 'All selected settings match the controller.'
 return Object.entries(result).map(([key,v])=>key+'   '+(Array.isArray(v)?v.join(' → '):v)).join('\n')
}
