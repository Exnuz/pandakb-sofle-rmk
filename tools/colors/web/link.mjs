// SPDX-License-Identifier: MIT
const limits=[2,2,1,100,100,200,200,3,3,3,1];
export function validateLink(v){
 if(!Array.isArray(v)||v.length!==11||v[10]!==1||limits.some((max,i)=>!Number.isInteger(v[i])||v[i]<0||v[i]>max)) throw new Error('Invalid link settings');
 return [...v];
}
const word=(p,i)=>p[i]|p[i+1]<<8;
export function decodeLink(p,f){
 if(p.length!==32||f.length!==32||p[2]!==1||f[2]!==1||p[5]>8||(p[4]>100&&p[4]!==255))throw new Error('Unsupported diagnostics');
 const fresh=!!(p[3]&4);
 return {usbLeft:!!(p[3]&1),usbRight:fresh?!!(p[3]&2):null,visibleRight:fresh?!!(p[3]&8):null,
 quality:p[4]===255?null:p[4],fault:p[5],rttUs:word(p,6)||null,radioFirst:word(p,8),
 mvLeft:word(p,10)||null,mvRight:fresh?word(p,12)||null:null,valid:word(p,14),errors:word(p,16),
 crcOrInvalid:word(p,18),timeouts:word(p,20),scanUs:word(p,22),scanMaxUs:word(p,24),rightMaxUs:fresh?word(p,26):null,
 stackBytes:word(p,28)*4||null,rightStackBytes:fresh?word(p,30)*4||null:null,
 counters:Object.fromEntries(['ok','timeoutOrAbsent','invalidOrCRC','dmaStop','busy','clock','late','uart','degraded'].map((k,i)=>[k,word(f,3+i*2)]))};
}
export function attachLink(root,session,run,notify){
 if(!root?.querySelector)return;
 let bound,values,dirty=false,samples=[],timer,watch=false,loading=false,language;
 const el=id=>root.querySelector('#'+id);
 function mount(ru){
  const t=(a,b)=>ru?b:a;
  const power=[t('Inherit','Наследовать'),'Auto','Eco','Normal'];
  const labels=[
   [t('Link','Связь'),['Auto',t('BLE only','Только BLE'),t('Prefer wire','Приоритет TRRS')]],
   [t('Left OLED','Левый OLED'),[t('Panda','Панда'),t('Overview','Обзор'),t('Diagnostics','Диагностика')]],
   [t('Sleep timers','Таймеры сна'),[t('Independent','Раздельные'),t('Follow LEFT','Как на LEFT')]],
   ['RGB LEFT %'],['RGB RIGHT %'],['VDDH LEFT ±mV'],['VDDH RIGHT ±mV'],
   [t('USB power profile','Профиль USB'),power],[t('Battery profile','Профиль батареи'),power],
   [t('Link alert','Уведомление'),['Off','0.9 s','1.8 s','3 s']]];
  const open=el('link-panel')?.open;
  root.innerHTML='<details id="link-panel"><summary>'+t('Connection, screens & power','Связь, экраны и питание')+'</summary><div id="link-fields"></div><div class="toolbar"><button id="link-apply">'+t('Preview settings','Применить в ОЗУ')+'</button><button id="link-save">'+t('Save all','Сохранить всё')+'</button><button id="link-refresh">'+t('Read status','Прочитать статус')+'</button><label><input id="link-watch" type="checkbox"> '+t('Monitor · 2 s','Мониторинг · 2 с')+'</label></div><p id="link-note" class="hint"></p><pre id="link-info"></pre><canvas id="link-graph" height="76" width="650"></canvas><p class="hint">'+t('TRRS response rate · last 60 samples. VDDH is a rail estimate. Shared timers never connect batteries. Save all writes settings and statistics.','Ответы TRRS · 60 последних замеров. VDDH — оценка питания. Общие таймеры не управляют цепью питания. «Сохранить всё» записывает настройки и статистику.')+'</p></details>';
  labels.forEach(([text,choices],i)=>{
    const label=document.createElement('label');label.textContent=text;
    const field=document.createElement(choices?'select':'input');field.id='link-'+i;
    if(choices)choices.forEach((v,j)=>field.add(new Option(v,String(j))));
    else {field.type='number';field.min=i<5?0:-100;field.max=100;field.step=1;}
    field.value=String(values[i]-([5,6].includes(i)?100:0));
    field.oninput=()=>{dirty=true;bound.linkEdited=true;el('link-save').disabled=true;document.getElementById('save-all').disabled=true;el('link-note').textContent=t('Preview changes before saving.','Сначала примените изменения.');};
    label.append(field);el('link-fields').append(label);
  });
  el('link-apply').onclick=()=>{
   const next=labels.map((_,i)=>Number(el('link-'+i).value||'NaN')+([5,6].includes(i)?100:0));next.push(1);
   try{validateLink(next);}catch{notify(t('Check numeric ranges','Проверьте диапазоны'));return;}
   const c=bound;
   run(async()=>{await c.previewLink(next);if(session()!==c)return;
     values=next;dirty=false;c.linkEdited=false;c.linkUnsaved=true;
     el('link-note').textContent=t('In RAM. Use Save all to keep.','В ОЗУ. Для записи выберите «Сохранить всё».');notify(el('link-note').textContent);});
  };
  el('link-save').onclick=()=>document.getElementById('save-all').click();
  el('link-refresh').onclick=()=>refresh();
  el('link-watch').checked=watch;el('link-watch').onchange=()=>{watch=el('link-watch').checked;schedule();};
  el('link-panel').open=!!open;el('link-panel').ontoggle=schedule;
 }
 function paint(){
  const m=bound.linkStats,s=bound.statusSnapshot?.splitLink;if(!m||!s)return;
  const mark=x=>x==null?'—':x?'ON':'OFF',v=x=>x?(x/1000).toFixed(3)+' V':'—';
  const lines=[
    'LEFT USB '+mark(m.usbLeft)+'   RIGHT USB '+mark(m.usbRight)+'   RIGHT RGB '+mark(m.visibleRight),
    'VDDH   L '+v(m.mvLeft)+'   R '+v(m.mvRight),
    'TRRS '+mark(s.trrs)+'   BLE '+mark(s.ble)+'   Q '+(m.quality??'—')+'%   RTT '+(s.trrs&&m.rttUs?(m.rttUs/1000).toFixed(1)+' ms':'—'),
    'RIGHT → TRRS '+s.wireFirstPresses+'   BLE '+m.radioFirst+'   CRC/invalid '+m.crcOrInvalid+'   timeout '+m.timeouts,
    'Scan max L/R µs   '+m.scanMaxUs+' / '+(m.rightMaxUs??'—')+'   Stack L/R B   '+(m.stackBytes??'—')+' / '+(m.rightStackBytes??'—'),
    'UART '+m.counters.uart+'   DMA '+m.counters.dmaStop+'   late '+m.counters.late+'   clock '+m.counters.clock];
  el('link-info').textContent=lines.join('\n');
  const g=el('link-graph').getContext('2d');g.fillStyle='#101822';g.fillRect(0,0,650,76);
  samples.forEach((q,i)=>{g.fillStyle=q==null?'#62778a':q>=80?'#43d9b8':'#f3af54';const h=q==null?2:2+q*.68;g.fillRect(5+i*10.65,73-h,8,h);});
 }
 function schedule(){
  clearTimeout(timer);
  if(watch&&bound&&el('link-panel')?.open&&!document.hidden)timer=setTimeout(refresh,2000);
 }
 async function refresh(){
  const c=bound;if(!c||loading||c.busy||session()!==c){schedule();return;}
  loading=true;
  try{await run(async()=>{await c.readLink();if(session()!==c)return;
    samples.push(c.linkStats.quality);samples=samples.slice(-60);paint();});}
  finally{loading=false;schedule();}
 }
 document.addEventListener('visibilitychange',schedule);
 return (client,busy)=>{
  const c=client?.linkStats?client:null;
  root.hidden=!c;
  if(!c){bound=null;watch=false;clearTimeout(timer);return;}
  const lang=document.documentElement.lang;
  if(bound!==c||(!dirty&&lang!==language)){
   if(bound!==c){values=[...c.linkSettings];samples=[c.linkStats.quality];watch=false;dirty=false;}
   bound=c;language=lang;mount(lang==='ru');
  }
  for(const field of root.querySelectorAll('input,select,button'))field.disabled=busy;
  el('link-save').disabled=busy||dirty||document.getElementById('save-all').disabled;
  if(!dirty&&!c.linkUnsaved)el('link-note').textContent='';
  if(!busy)paint();
 };
}
