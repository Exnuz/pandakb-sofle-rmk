// SPDX-License-Identifier: MIT
const limits=[2,3,1,100,100,200,200,3,3,3,45];
export function validateLink(v){
 if(!Array.isArray(v)||v.length!==11||!(v[10]&1)||(v[10]&6)===6||limits.some((max,i)=>!Number.isInteger(v[i])||v[i]<0||v[i]>max)) throw new Error('Invalid link settings');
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
 wireState:f[21],receiverStack:word(f,22)*4||null,receiverVersion:word(f,24),counters:Object.fromEntries(['ok','timeoutOrAbsent','invalidOrCRC','dmaStop','busy','clock','late','uart','degraded'].map((k,i)=>[k,word(f,3+i*2)]))};
}
export function attachLink(root,session,run,notify,monitor){
 const key='sofle:link-draft:1';
 function readDraft(){try{return validateLink(JSON.parse(localStorage.getItem(key)));}catch{return null;}}
 let draft=readDraft();
 function store(v){draft=v;try{if(v)localStorage.setItem(key,JSON.stringify(v));else localStorage.removeItem(key);}catch{}}
 function fields(){
   const a=Array.from({length:10},(_,i)=>Number(el('link-'+i).value||'NaN')+([5,6].includes(i)?100:0));
   a.push(1+2*Number(el('link-10')?.value??0)+8*Number(el('link-11')?.value??0));
   return validateLink(a);
 }
 function stage(data){
   store(validateLink(data));
   if(!bound)return;
   if(bound.capability.link!==2&&(data[1]>2||data[10]!==1)){notify('Requires RC9.26');return;}
   values=[...data];dirty=true;bound.linkEdited=true;mount(language==='ru');
   el('link-panel').open=true;el('link-save').disabled=true;document.getElementById('save-all').disabled=true;
   el('link-note').textContent=language==='ru'?'Черновик загружен. Сначала примените изменения.':'Draft loaded. Preview before saving.';paint();
 }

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
  const advanced=bound.capability.link===2;
  if(advanced){
    labels[1][1].push(t('Auto · USB Panda / battery Overview','Авто · USB Панда / батарея Обзор'));
    labels.push([t('Performance','Режим работы'),[t('Balanced','Баланс'),t('Performance','Быстрый'),t('Battery Saver','Экономия')]],
      [t('RGB transition','Переход RGB'),['100 ms','0 ms','50 ms','150 ms','200 ms','300 ms']]);
  }
  const open=el('link-panel')?.open;
  root.innerHTML='<details id="link-panel"><summary>'+t('Connection, screens & power','Связь, экраны и питание')+'</summary><div id="link-fields"></div><div class="toolbar"><button id="link-apply">'+t('Preview settings','Применить в ОЗУ')+'</button><button id="link-save">'+t('Save all','Сохранить всё')+'</button><button id="link-refresh">'+t('Read status','Прочитать статус')+'</button><label><input id="link-watch" type="checkbox"> '+t('Monitor · 2 s','Мониторинг · 2 с')+'</label></div><p id="link-note" class="hint"></p><pre id="link-info"></pre><canvas id="link-graph" height="76" width="650"></canvas><p class="hint">'+t('TRRS response rate · last 60 samples. VDDH is a rail estimate. Shared timers never connect batteries. Save all writes settings and statistics.','Ответы TRRS · 60 последних замеров. VDDH — оценка питания. Общие таймеры не управляют цепью питания. «Сохранить всё» записывает настройки и статистику.')+'</p></details>';
  const row=el('link-apply').parentNode;
  if(advanced)el('link-panel').insertAdjacentHTML('beforeend','<p class="hint">'+t('Sync local date after LEFT restarts. Four dated records. Key counts by position reset on reboot.','После перезапуска LEFT сверьте дату. Хранятся 4 даты. Карта нажатий сбрасывается при перезапуске.')+'</p>');
  const button=(id,name,action)=>{const b=document.createElement('button');b.id=id;b.textContent=name;b.onclick=action;row.append(b);};
  button('link-draft',t('Restore draft','Из черновика'),()=>{if(draft)stage(draft);});
  button('link-discard',t('Discard edits','Отменить правки'),()=>{
    values=[...bound.linkSettings];dirty=false;bound.linkEdited=false;store(bound.linkUnsaved?values:null);
    mount(ru);paint();notify(t('Showing last read RAM settings','Показаны настройки из ОЗУ'));
    run(async()=>{});
  });
  if(advanced){
    button('link-activity',t('Activity & errors','Активность и ошибки'),()=>activity(false));
    button('link-clock',t('Sync local date','Сверить дату с ПК'),()=>activity(true));
    el('link-panel').insertAdjacentHTML('beforeend','<pre id="link-days"></pre><div id="link-heat"></div>');
  }
  if(watch){clearTimeout(timer);queueMicrotask(schedule);}
  labels.forEach(([text,choices],i)=>{
    const label=document.createElement('label');label.textContent=text;
    const field=document.createElement(choices?'select':'input');field.id='link-'+i;
    if(choices)choices.forEach((v,j)=>field.add(new Option(v,String(j))));
    else {field.type='number';field.min=i<5?0:-100;field.max=100;field.step=1;}
    field.value=String(i===10?(values[10]>>1)&3:i===11?values[10]>>3:values[i]-([5,6].includes(i)?100:0));
    field.oninput=()=>{try{store(fields());}catch{}dirty=true;bound.linkEdited=true;el('link-save').disabled=true;document.getElementById('save-all').disabled=true;el('link-note').textContent=t('Preview changes before saving.','Сначала примените изменения.');};
    label.append(field);el('link-fields').append(label);
  });
  el('link-apply').onclick=()=>{
   let next;try{next=fields();}catch{notify(t('Check numeric ranges','Проверьте диапазоны'));return;}
   const c=bound;
   run(async()=>{await c.previewLink(next);if(session()!==c)return;
     values=next;store(next);dirty=false;c.linkEdited=false;c.linkUnsaved=true;
     el('link-note').textContent=t('In RAM. Use Save all to keep.','В ОЗУ. Для записи выберите «Сохранить всё».');notify(el('link-note').textContent);});
  };
  el('link-save').onclick=()=>document.getElementById('save-all').click();
  el('link-refresh').onclick=()=>refresh();
  el('link-watch').checked=watch;el('link-watch').onchange=()=>{watch=el('link-watch').checked;schedule();};
  el('link-panel').open=!!open;el('link-panel').ontoggle=schedule;
 }
 async function activity(sync){
  const c=bound,ru=language==='ru';
  await run(async()=>{
    const data=await c.activity(sync);
    if(c!==session())return;
    const labels=['','timeout','CRC','DMA','busy','clock','late','UART','degraded'];
    labels[19]='link lost';labels[22]='wire stopped';
    const rows=[data.synced?(ru?'Дата синхронизирована':'Clock synced'):(ru?'Нажмите «Сверить дату с ПК» после перезагрузки LEFT':'Sync date after LEFT reboot'),
      ru?'Дата         Клавиши  Текст  Активность  Пик WPM':'Date         Presses  Text   Active     Peak WPM'];
    for(const d of data.days)rows.push([d.date,d.presses,d.chars,d.seconds+' s',d.peak].join('   '));
    rows.push(ru?'Последние события линии':'Recent wire events',...data.errors.map(e=>(labels[e.code]||e.code)+' · '+e.age+' s'));
    rows.push(ru?'Текущая сессия · физические нажатия':'Session · physical presses');
    el('link-days').textContent=rows.join('\n');
    const heat=el('link-heat'),max=Math.max(1,...data.heat);
    heat.replaceChildren();
    for(let row=0;row<5;row++)for(let col=0;col<12;col++){
      const n=data.heat[(row+(col>=6?5:0))*6+(col<6?col:11-col)];
      const cell=document.createElement('span');cell.textContent=String(n);
      cell.style.background='rgba(34,184,153,'+(.06+.7*Math.sqrt(n/max))+')';
      heat.append(cell);
    }
  });
 }
 function paint(){
  el('link-draft').disabled=!draft;

  const m=bound.linkStats,s=bound.statusSnapshot?.splitLink;if(!m||!s)return;
  const mark=x=>x==null?'—':x?'ON':'OFF',v=x=>x?(x/1000).toFixed(3)+' V':'—';
  const versions=bound.statusSnapshot.versions;
  const version=n=>n?(n>>8)+'.'+(n&255):'—';
  const lines=[
    'LEFT '+version(versions.left)+'   RIGHT '+version(versions.right)+'   RECEIVER '+version(m.receiverVersion||versions.receiver),
    ...(bound.capability.link===2?['TRRS '+(['—','probe','on','lost','error','off','stopped'][m.wireState]||'—')+'   Receiver stack '+(m.receiverStack?m.receiverStack+' B':'—')]:[]),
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
  try{await (monitor||run)(async()=>{await c.readLink();if(session()!==c)return;
    samples.push(c.linkStats.quality);samples=samples.slice(-60);paint();});}
  finally{loading=false;schedule();}
 }
 document.addEventListener('visibilitychange',schedule);
 const update=(client,busy)=>{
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
  if(!dirty&&!c.linkUnsaved){
    if(c.linkSaved){store(null);c.linkSaved=false;}
    el('link-note').textContent=draft?(lang==='ru'?'Есть черновик. Загрузите его вручную.':'A draft is available. Restore manually.'):'';
  }
  if(!busy)paint();
 };
 update.stage=stage;
 update.export=()=>bound?fields():draft??undefined;
 return update;
}
