async function loadTerminalLibrary(){
 if(window.Terminal&&window.FitAddon)return
 const load=(tag,url)=>new Promise((resolve,reject)=>{
  const el=document.createElement(tag)
  el.onload=resolve
  el.onerror=()=>reject(Error('Unable to load terminal. Refresh this page.'))
  if(tag==='link'){el.rel='stylesheet';el.href=url}
  else el.src=url
  document.head.append(el)
 })
 await Promise.all([load('link','/terminal/xterm.css'),load('script','/terminal/xterm.js')])
 await load('script','/terminal/fit.js')
}
async function openTerminal(app){
 await loadTerminalLibrary()
 const dialog=$('terminalDialog'),screen=$('screen'),profile=id
 const term=new Terminal({
  cursorBlink:true,disableStdin:true,scrollback:1500,fontSize:14,
  fontFamily:'Consolas, Menlo, monospace',theme:{background:'#10141c',foreground:'#e0e9f5'}
 })
 const fit=new FitAddon.FitAddon()
 term.loadAddon(fit)
 txt('terminalTitle',app+' · Terminal')
 txt('terminalState','Connecting…')
 screen.replaceChildren()
 dialog.showModal()
 term.open(screen)
 const observer=new ResizeObserver(()=>fit.fit())
 observer.observe(screen)
 fit.fit()
 term.focus()
 let generation='',cursor=0,input=[],timer,closed=false,inFlight=false
 let lastSize='',running=false
 function queue(data){
  if(closed||!running)return
  const bytes=new TextEncoder().encode(data)
  if(input.length+bytes.length>65536){
   txt('terminalState','Input too long. Paste a smaller selection.')
   return
  }
  input=input.concat(Array.from(bytes))
  term.focus()
  schedule(0)
 }
 function schedule(delay){
  if(closed||inFlight)return
  clearTimeout(timer)
  timer=setTimeout(exchange,delay)
 }
 term.onData(queue)
 $('terminalInterrupt').onclick=()=>queue('\x03')
 $('terminalTab').onclick=()=>queue('\t')
 $('terminalEnter').onclick=()=>queue('\r')
 $('terminalClear').onclick=()=>{term.clear();term.focus()}
 $('terminalClose').onclick=()=>dialog.close()
 dialog.onclose=()=>{
  closed=true
  clearTimeout(timer)
  observer.disconnect()
  term.dispose()
  screen.replaceChildren()
 }
 async function exchange(){
  if(closed||inFlight)return
  inFlight=true
  let delay=180
  const size=term.cols+'x'+term.rows
  const request={id:profile,app,generation,cursor}
  if(input.length)request.input=input.slice(0,4096)
  if(size!==lastSize){request.cols=term.cols;request.rows=term.rows}
  try{
   const reply=await api('terminal',request)
   if(closed)return
   if(generation!==reply.generation){
    if(generation)term.reset()
    input=[]
    generation=reply.generation
    lastSize=''
   }else{
    lastSize=size
    input.splice(0,reply.written)
   }
   cursor=reply.cursor
   running=reply.running
   term.options.disableStdin=!running
   if(!running)input=[]
   if(reply.truncated)term.writeln('[Earlier output omitted]')
   if(reply.bytes.length)term.write(new Uint8Array(reply.bytes))
   txt('terminalState',profile+' · '+(running?'Live · Close to leave running':'Exited · Waiting for restart'))
   if(!running||document.hidden)delay=1000
   else if(input.length||reply.bytes.length)delay=45
  }catch(error){
   if(closed)return
   running=false
   term.options.disableStdin=true
   input=[]
   txt('terminalState',error.message+' · Input paused')
   delay=1800
  }finally{
   inFlight=false
   schedule(delay)
  }
 }
 schedule(0)
}
