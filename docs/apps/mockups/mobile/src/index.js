const $=s=>document.querySelector(s),sel=$('#sel');
sel.innerHTML=SCREENS.map(([g,l])=>`<optgroup label="${g}">${l.map(([i,n])=>`<option value="${i}">${n}</option>`).join('')}</optgroup>`).join('');
const show=()=>{const f=['big','calm','hc'].filter(x=>$('#'+x).checked).map(x=>'&'+x).join('');
 document.querySelectorAll('iframe').forEach(e=>{const n=document.createElement('iframe');n.title=e.title;n.dataset.m=e.dataset.m;n.srcdoc=MOCKS[n.dataset.m].replace('/*FONTS*/',()=>FONTS).replace('<script>',()=>`<script>window.EMBED={search:'?bare${f}',hash:'${sel.value}'};`);e.replaceWith(n)});history.replaceState(null,'','#'+sel.value)};
const step=d=>{sel.selectedIndex=(sel.selectedIndex+d+sel.length)%sel.length;show()};
$('#prev').onclick=()=>step(-1);$('#next').onclick=()=>step(1);sel.onchange=show;['big','calm','hc'].forEach(x=>$('#'+x).onchange=show);
if(location.hash)sel.value=location.hash.slice(1);if(sel.selectedIndex<0)sel.selectedIndex=0;show();
