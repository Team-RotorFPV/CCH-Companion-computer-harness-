for(const el of document.querySelectorAll('.mark'))el.innerHTML='<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M7 7l10 10M7 17L17 7"/><circle cx="6" cy="6" r="3.2"/><circle cx="18" cy="6" r="3.2"/><circle cx="6" cy="18" r="3.2"/><circle cx="18" cy="18" r="3.2"/></svg>'
$('closeOutput').onclick=()=>show('output',false)
function drawer(on){$('console').classList.toggle('open',on)}
$('drawer').onclick=()=>drawer(true);$('scrim').onclick=()=>drawer(false)
$('nav').addEventListener('click',e=>{if(e.target.closest('button'))drawer(false)})
document.addEventListener('keydown',e=>{if(e.key==='Escape')drawer(false)})
function profileStatus(){
 const active=state.active===id,live=active&&!!state.router,stale=live&&state.heartbeat_ms>=1000*(p?.loss_seconds||5)
 txt('stateLabel',stale?'Heartbeat lost':live?(state.armed?'Armed':'Connected'):state.reconnecting&&active?'Reconnecting':active?'Services stopped':'Saved profile')
 txt('health',stale?'Waiting for the controller. Check power and the link.':live?(state.armed?'Propellers can spin. ':'Disarmed. ')+'Last heartbeat '+state.heartbeat_ms+' ms ago.':active?'Resume reconnects without writing parameters.':p&&Object.keys(p.baseline).length?'Ready to review and activate.':'Capture defaults to enable activation.')
 show('elsewhere',!!state.active&&!active)
 if(p){
  const rows=p.links.map((link,i)=>{const row=make('li',describe(link));row.append(make('small',live&&state.router===link?'In use':i?'Backup':'Primary'));row.classList.toggle('using',live&&state.router===link);return row})
  if($('links').textContent!==rows.map(r=>r.textContent).join(''))$('links').replaceChildren(...rows)
 }
 $('detail').dataset.state=stale?'stale':live?(state.armed?'armed':'live'):'off'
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
