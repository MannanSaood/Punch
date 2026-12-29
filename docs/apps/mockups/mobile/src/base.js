const $=(s,r=document)=>r.querySelector(s);
const F={
 invoice:{name:'invoice.pdf',size:'2.4 MB',type:'PDF document',fp:'3f9a-17c2-e04b'},
 setup:{name:'setup.exe',size:'42 MB',type:'Windows program',fp:'a81c-55d0-9e72',high:true},
};
const CODE='7421-K7M-Q2X',WORDS=['amber','canal','piano','rocket'];
const S={file:'setup',dir:'receive',who:'code',picked:{invoice:true,setup:false},perms:{files:false,ports:false,chat:false},set:{direct:false,data:true,keep:true},ctrl:false,alt:false,typed:''};
/* icons: square ends, one weight */
const I={up:'M12 20V4M5 11l7-7 7 7',down:'M12 4v16M5 13l7 7 7-7',back:'M20 12H4M11 5l-7 7 7 7',go:'M9 5l7 7-7 7',left:'M19 12H5M11 6l-6 6 6 6',right:'M5 12h14M13 6l6 6-6 6',
 home:'M4 11l8-7 8 7v9H4z',dev:'M3 5h18v11H3zM8 20h8M12 16v4',phone:'M7 3h10v18H7zM11 18h2',hist:'M12 4a8 8 0 1 0 8 8M12 8v4l3 2M20 4v5h-5',set:'M4 7h9M17 7h3M4 17h3M11 17h9M13 4.500h4v5h-4zM7 14.500h4v5H7z',
 term:'M4 5h16v14H4zM7 9l3 3-3 3M12 15h5',port:'M8 4v5M16 4v5M5 9h14v4a7 7 0 0 1-14 0zM12 20v2',chat:'M4 5h16v11H10l-5 4v-4H4z',file:'M6 3h8l4 4v14H6zM14 3v4h4',stop:'M6 6h12v12H6z',copy:'M8 8h12v12H8zM16 8V4H4v12h4',share:'M12 15V4M7 9l5-5 5 5M5 13v7h14v-7',x:'M5 5l14 14M19 5L5 19',ok:'M4 13l5 5L20 7',warn:'M12 3l10 18H2zM12 10v5M12 17.500v1',plus:'M12 4v16M4 12h16',lock:'M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3',net:'M12 19v.1M8 15a6 6 0 0 1 8 0M5 11.500a10 10 0 0 1 14 0',off:'M4 4l16 16M12 19v.1M9 14.500a6 6 0 0 1 6 .300M5 11.500a10 10 0 0 1 4-2.300M14 9a10 10 0 0 1 5 2.5'};
const ico=(n,z=24,w=1.6)=>`<svg width="${z}" height="${z}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="${w}" stroke-linecap="square" aria-hidden="true"><path d="${I[n]}"/></svg>`;
/* small parts */
const btn=(t,go,c='',i='')=>`<button class="btn ${c}" ${go}>${i?ico(i,20):''}<span>${t}</span></button>`;
const G=(id,x='')=>`data-go="${id}" ${x}`;
const sw=(k,on,label)=>`<button class="sw" role="switch" aria-checked="${on}" aria-label="${label}" data-act="${k}"><span class="n">${on?'On':'Off'}</span><span class="k"></span></button>`;
const WAITW='Wait for <span style="white-space:nowrap">Wi-Fi</span>';
const who=()=>S.who==='code'?'Someone with your code':S.who;
const senderLine=()=>S.who==='code'?'Someone whose code you typed':S.who;
const P={
 risk(f){return f.high
  ?`<div class="risk high"><span class="w">${ico('warn')}</span><div><p class="b">High risk</p><p>This is a program. It can change anything on the computer that opens it.</p></div></div>`
  :`<div class="risk">${ico('file')}<div><p class="b">No known risk</p><p class="t2">This type of file does not normally run programs. Open it only if you expected it.</p></div></div>`},
 accept(k){const f=F[k];return `<div class="stack">
  <div><p class="n t2">From</p><p class="b">${senderLine()}</p>${S.who==='code'?'<p class="n t2">Not a paired device. Punch cannot tell who it is.</p>':'<p class="n t2">Paired and verified</p>'}</div>
  <div><p class="n t2">File</p><p class="name" style="font-size:calc(22px*min(var(--s),1.5));line-height:1.25">${f.name}</p><p>${f.size}, ${f.type}</p></div>
  ${P.risk(f)}
  <div><p class="n t2">File fingerprint</p><p class="fp">${f.fp}</p><p class="n t2">The sender should see the same.</p></div></div>`},
 many(){return `<div class="stack"><div><p class="n t2">From</p><p class="b">Studio PC</p><p class="n t2">Paired and verified</p></div>
  <p>3 files, 46.1 MB. Two are high risk.</p>
  <div>${[['invoice.pdf','2.4 MB','No known risk','a'],['setup.exe','42 MB','High risk','b'],['photo<span class="mk">hidden mark</span>gpj.exe','1.7 MB','High risk','c']].map(([n,z,r,k])=>`<div class="item"><div class="g"><p class="name">${n}</p><p class="n t2">${z}</p><p class="n ${r[0]==='H'?'w b':''}">${r}</p></div>${sw('many:'+k,!!S['many'+k],'Accept this file')}</div>`).join('')}</div>
  <p class="n t2">Files that are off are declined. The last name contains a hidden character that makes its ending look like a picture.</p></div>`},
 words(){return `<div class="stack"><p>Compare these words with <b>Studio PC</b>, face to face or on a call.</p>
  <div class="words" role="group" aria-label="Verification words">${WORDS.map((w,i)=>`<div><small>${i+1}</small>${w}</div>`).join('')}</div>
  <div class="box"><p class="b">Did you start this?</p><p class="t2">If someone asked you to do it, stop here. The words cannot protect you from a person you let in.</p></div></div>`},
 perm(k,t){return `<div class="item"><p class="g">${t}</p>${sw('perm:'+k,S.perms[k],t)}</div>`},
 perms(){return P.perm('files','Can send files to this phone. You still accept each one.')+P.perm('ports','Can open ports that this phone shares.')+P.perm('chat','Can send chat messages to this phone.')},
 theirs(){return `<div class="stack"><p class="lab">On Studio PC, this phone</p><p class="note">Can send files. Studio PC accepts each one.</p><p class="note">Can open a terminal, if someone at Studio PC approves each time.</p><p class="n t2">Only Studio PC can change these.</p></div>`},
 xfer(kind){const recv=S.dir==='receive',f=F[S.file];return {
  name:f.name,verb:recv?'Receiving':'Sending',peer:recv?senderLine():(S.who==='code'?'Someone with your code':S.who),
  pct:kind==='relay'?19:62,done:kind==='relay'?'8.0':'26.1',total:f.high?'42':'2.4',rate:kind==='relay'?'1.2 MB/s':'3.1 MB/s',left:kind==='relay'?'about 28 seconds left':'about 5 seconds left'}},
 bar:(p)=>`<div class="bar" role="progressbar" aria-valuenow="${p}" aria-valuemin="0" aria-valuemax="100"><i data-w style="width:${p}%"></i></div>`,
 indet:(t)=>`<div class="bar indet" role="progressbar" aria-label="${t}"><i></i></div>`,
 relay:()=>`<div class="note"><p class="b" style="color:var(--text)">Through a relay (encrypted)</p><p>Your network blocks direct connections. Still trying.</p><button class="btn s" style="margin-top:8px" ${G('doctor')}>Check my network</button></div>`,
 direct:()=>`<p class="row"><span class="dot on"></span><span><b>Direct</b><span class="t2">, encrypted</span></span></p>`,
 term(){return `<div class="term" tabindex="0" role="log" aria-label="Terminal on Studio PC"><span class="t2">studio@studio-pc:~$</span> ls projects
album   client-site   notes.txt
<span class="t2">studio@studio-pc:~$</span> tail -n 3 backup.log
21:04  copied 1,204 files
21:04  verified
21:05  done
<span class="t2">Punch: the terminal tried to write to your clipboard. Blocked.</span>
<span class="t2">studio@studio-pc:~$</span> ${S.ctrl?'<b>^</b>':''}<span class="cur"></span></div>`},
 keys(){const k=[['ESC'],['/'],['-'],['HOME'],['up','Up'],['END'],['PGUP'],['TAB'],['CTRL','','ctrl'],['ALT','','alt'],['left','Left'],['down','Down'],['right','Right'],['PGDN']];
  return `<div class="keys" role="toolbar" aria-label="Terminal keys">${k.map(([t,l,a])=>`<button ${l?`aria-label="${l}"`:''} ${a?`aria-pressed="${S[a]}" data-act="key:${a}"`:'data-act="key"'}>${l?ico(t,20,2):t}</button>`).join('')}</div>`},
 live:(t='02:14')=>`<div class="live"><span class="pulse"></span><div class="g"><p class="b name">Studio PC</p><p class="n">Terminal open, direct, ${t}</p></div>${btn('Stop',G('shell-ended','data-set="ended=me"'),'s warn')}</div>`,
 unlock:(back)=>`<div class="sys" role="dialog" aria-modal="true" aria-label="Android unlock"><div class="card"><p style="font-size:1.25em;font-weight:600">Open a terminal on Studio PC</p><p>Confirm that it is you</p>
  <button aria-label="Touch the fingerprint sensor" ${G('shell-wait')} style="width:84px;height:84px;border:2px solid #c7d7ff;border-radius:50%;display:grid;place-items:center">${ico('ok',34)}</button><p>Touch the fingerprint sensor</p><button ${G(back)}>Cancel</button></div></div>`,
 notif:()=>`<div class="sys shade"><p style="color:#ececec;padding:6px 8px">Unlocked phone</p><div class="card"><p>Punch</p><p style="font-weight:700">Receiving setup.exe</p><p>62%, direct, about 5 seconds left</p><div class="pb"><i></i></div><div><button ${G('progress')}>Open</button><button ${G('home')}>Cancel transfer</button></div></div>
  <p style="color:#ececec;padding:12px 8px 0">Lock screen</p><div class="card"><p>Punch</p><p style="font-weight:700">Receiving a file</p><p>62%</p><div class="pb"><i></i></div><div><button ${G('home')}>Cancel transfer</button></div></div>
  <p style="color:#b9b9b9;padding:8px">The lock screen hides the file name. A code never appears in a notification.</p></div>`,
 err:(h,t,x='')=>`<div class="err" role="alert"><p class="b">${h}</p><p class="t2">${t}</p>${x}</div>`,
 ports:[['8096','Jellyfin','Home server']],
 hist:[['Today','21:06','setup.exe','Received from Studio PC, 42 MB','Direct'],['Today','20:41','Terminal','On Studio PC, 12 minutes','Direct'],['Today','18:15','invoice.pdf','Sent with a code, 2.4 MB','Through a relay'],['Yesterday','22:30','Port 8096','Jellyfin from Home server, 1 hour 50 minutes','Direct'],['Yesterday','09:12','Chat','With a code, 4 minutes','Direct']],
 checks:[['UDP','Works','ok'],['IPv6','Works','ok'],['Router (IPv4)','Changes the port for every connection','x'],['Port mapping','The router did not answer','x']],
 fmt:v=>{v=v.toUpperCase().replace(/[^0-9A-Z]/g,'').slice(0,10);return [v.slice(0,4),v.slice(4,7),v.slice(7)].filter(Boolean).join('-')},
};
P.input=(err)=>`<input class="field code" id="codein" style="text-align:center;padding:10px 4px;font-size:calc((100cqw - 56px)/7.6)" value="${err?CODE.slice(0,-1)+'Y':S.typed}" placeholder="0000-XXX-XXX" aria-label="Code" autocapitalize="characters" autocomplete="off" spellcheck="false" inputmode="text">`;
P.doctor=()=>`<div class="stack"><p class="b">Direct connections will often fail from this network.</p><p class="t2">Punch works through a relay then. It is encrypted, but slower.</p><div>${P.checks.map(([a,b,c])=>`<div class="item">${ico(c)}<div class="g"><p class="b">${a}</p><p class="t2">${b}</p></div></div>`).join('')}</div><div class="note"><p class="b" style="color:var(--text)">What you can do</p><p>Turn on port mapping (UPnP) in your router, or use IPv6 on both devices.</p></div></div>`;
P.lan=()=>`<div class="stack"><p>Android will ask whether Punch may reach devices on your local network.</p><p class="t2">With it, files between devices on the same <span style="white-space:nowrap">Wi-Fi</span> stay on that <span style="white-space:nowrap">Wi-Fi</span>. Without it, Punch still works, but may be slower.</p></div>`;
const SETTINGS=[['Device name','Pixel'],['Save files in','Downloads/Punch'],['Server','Punch public server'],['Relay','Iroh public relays']];
/* what happens next without the user, only after a real tap */
const AUTO={checking:['code',1700],opening:[()=>S.file==='setup'?'accept-risk':'accept',1500],trying:['progress',2000],progress:['done',3800],'shell-wait':['shell',2400],approval:['device',3200]};
/* things the other device or the network does */
const SIM={pick:['The phone is on mobile data','data'],code:['The other device enters the code','trying','dir=send;who=code;file=invoice'],trying:['No direct path is found','progress-relay'],progress:['The connection drops','progress-lost'],'progress-relay':['A direct path is found','progress'],shell:['Studio PC stops the terminal','shell-ended','ended=pc'],home:['Studio PC sends 3 files','accept-many','dir=receive;who=Studio PC'],enter:['The code is wrong','enter-wrong'],chat:['The other side leaves','chat-left']};
/* fixed context so that a screen looks the same however it is reached from the list */
const CTX={pick:{who:'code'},accept:{file:'invoice',dir:'receive',who:'code'},'accept-risk':{file:'setup',dir:'receive',who:'code'},'accept-many':{who:'Studio PC'},progress:{file:'setup',dir:'receive',who:'Studio PC'},'progress-relay':{file:'setup',dir:'receive',who:'Studio PC'},'progress-lost':{file:'setup',dir:'receive',who:'Studio PC'},nodirect:{file:'setup',dir:'receive',who:'Studio PC'},trying:{file:'setup',dir:'receive',who:'Studio PC'},done:{file:'setup',dir:'receive',who:'Studio PC'},exists:{file:'invoice',dir:'receive',who:'Studio PC'},checking:{file:'invoice',dir:'send'},code:{file:'invoice',dir:'send'},enter:{typed:''},'shell-ended':{ended:'pc'}};
const PLAIN=new Set(['code','accept','accept-risk','accept-many','words','perms','pair','shell','unlock','enter','enter-wrong','enter-none','remove','code-port','code-chat','port-offer']);
/* approvals: when the content does not fit, the buttons come after it, so nobody accepts what they have not scrolled past */
const ASK=new Set(['accept','accept-risk','accept-many','words','port-offer','perms']);
let SCR={},cur='home',trail=[],timers=[];
const set=s=>s&&s.split(';').forEach(p=>{const[k,v]=p.split('=');S[k]=v==='true'?true:v==='false'?false:v});
function render(){const a=$('#app'),ph=$('#phone');a.innerHTML=SCR[cur]();ph.classList.toggle('plain',PLAIN.has(cur)||MOCK.id==='m3');
 document.querySelectorAll('#panel [data-jump]').forEach(b=>b.setAttribute('aria-current',b.dataset.jump===cur));
 const s=SIM[cur],b=$('#sim');b.hidden=!s;if(s){b.textContent='Simulate: '+s[0];b.onclick=()=>{set(s[2]);go(s[1],true)}}
 $('#burger b').textContent=LABEL[cur]||'';
 if(ASK.has(cur)){const f=a.querySelectorAll('.foot'),foot=f[f.length-1],sc=foot&&foot.parentNode.querySelector('.scroll');if(sc&&sc.scrollHeight>sc.clientHeight+2){sc.append(foot);foot.classList.add('after')}}
 if(window.after)after(cur)}
function go(id,live,replace){if(!SCR[id])id='home';timers.forEach(clearTimeout);timers.forEach(clearInterval);timers=[];
 if(!live){Object.assign(S,CTX[id]||{});trail=[]}else if(!replace&&cur!==id)trail.push(cur);
 cur=id;if(!window.EMBED&&location.hash.slice(1)!==id)history.replaceState(null,'','#'+id);document.body.classList.remove('menu');render();
 const d=$('#app [data-focus]'),f=d&&!d.closest('.after')?d:$('#app .sheet h1,#app .ask h2')||$('#app h1');if(f&&live)f.focus({preventScroll:true});
 if(live&&AUTO[id]){let[to,ms]=AUTO[id];if(id==='trying'&&S.set.direct)to='nodirect';timers.push(setTimeout(()=>go(typeof to==='function'?to():to,true,true),ms))}
 if(live&&id==='progress'){let p=0;const t=setInterval(()=>{p=Math.min(100,p+3.4);document.querySelectorAll('[data-w]').forEach(e=>e.style.width=p+'%');document.querySelectorAll('[data-p]').forEach(e=>e.textContent=Math.round(p)+'%')},120);timers.push(t)}}
function back(){const t=trail.pop();if(t){cur=t;go(t,true,true)}else go(SCR[cur].back||'home',true,true)}
function act(a,el){const[k,v]=a.split(':');
 if(k==='perm')S.perms[v]=!S.perms[v];else if(k==='set')S.set[v]=!S.set[v];else if(k==='pick')S.picked[v]=!S.picked[v];else if(k==='many')S['many'+v]=!S['many'+v];
 else if(k==='key'){if(v)S[v]=!S[v];else S.ctrl=S.alt=false}
 else if(k==='paste'){S.typed=CODE;render();$('#codein')?.focus();return}
 else if(k==='copy'){el.querySelector('span').textContent='Copied';return}
 else if(k==='back')return back();else if(k==='none')return;
 const sel=`[data-act="${a}"]`;render();$(sel)?.focus({preventScroll:true})}
document.addEventListener('click',e=>{const b=e.target.closest('[data-go],[data-act]');if(!b||!b.closest('#app'))return;e.preventDefault();if(b.dataset.set)set(b.dataset.set);if(b.dataset.go)go(b.dataset.go,true);else act(b.dataset.act,b)});
document.addEventListener('input',e=>{if(e.target.id==='codein'){e.target.value=S.typed=P.fmt(e.target.value)}});
document.addEventListener('keydown',e=>{if(!e.target.closest('#app'))return;if(e.key==='Escape')back();if(e.key==='Enter'&&e.target.id==='codein')submitCode()});
function submitCode(){S.dir='receive';S.who='code';S.file='setup';if(S.typed.length<12)return go('enter-wrong',true);go(S.typed===CODE?'opening':'enter-wrong',true)}
function mode(k,on){const ph=$('#phone');if(k==='big'){ph.style.setProperty('--s',on?2:1);ph.classList.toggle('big',on)}else ph.classList.toggle(k,on)}
function start(){SCR=screens();const q=new URLSearchParams(window.EMBED?EMBED.search:location.search);
 document.body.insertAdjacentHTML('afterbegin',`<button id="burger"><b></b><span>Mockup ${MOCK.title}: screens</span></button><div id="stage"><div id="phone"><div id="fx"></div><div id="status" aria-hidden="true"><span>21:06</span><span>Wi-Fi &nbsp; 84%</span></div><main id="app"></main><div id="gest" aria-hidden="true"><i></i></div></div>
 <aside id="panel"><h1>${MOCK.title}</h1><p>A mockup for Android. Names, words, speeds and results are examples. This list is not part of the app.</p><div class="opt">${[['big','Text at 200%'],['calm','Reduce motion'],['hc','High contrast']].map(([k,t])=>`<button data-mode="${k}" aria-pressed="false">${t}</button>`).join('')}</div><button id="sim"></button>
 ${SCREENS.map(([g,l])=>`<h2>${g}</h2><div class="jump">${l.map(([i,t])=>`<button data-jump="${i}">${t}</button>`).join('')}</div>`).join('')}</aside></div>`);
 if(q.has('bare'))document.body.classList.add('bare');
 const set1=(k,on)=>{mode(k,on);const b=$(`[data-mode=${k}]`);b&&b.setAttribute('aria-pressed',on)};
 ['big','calm','hc'].forEach(k=>set1(k,q.has(k)));
 if(matchMedia('(prefers-reduced-motion: reduce)').matches)set1('calm',true);if(matchMedia('(prefers-contrast: more)').matches)set1('hc',true);
 $('#burger').onclick=()=>document.body.classList.toggle('menu');
 $('#panel').onclick=e=>{const b=e.target.closest('button');if(!b)return;if(b.dataset.jump)go(b.dataset.jump);if(b.dataset.mode){const on=b.getAttribute('aria-pressed')!=='true';set1(b.dataset.mode,on)}};
 addEventListener('hashchange',()=>{const h=location.hash.slice(1);if(h!==cur)go(h)});
 go((window.EMBED?EMBED.hash:location.hash.slice(1))||'home')}
