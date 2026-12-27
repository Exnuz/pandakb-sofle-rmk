// SPDX-License-Identifier: MIT
const limits=[2,3,1,100,100,200,200,3,3,3,45];
export function validateLink(v){
 if(!Array.isArray(v)||![11,19].includes(v.length)||v.slice(11).some((n,i)=>!Number.isInteger(n)||n<0||n>[2,3,3,1,1,1,3,1][i])||!(v[10]&1)||(v[10]&6)===6||limits.some((max,i)=>!Number.isInteger(v[i])||v[i]<0||v[i]>max)) throw new Error('Invalid link settings');
 return [...v];
}
const shifts=[0,2,4,6,7,8,9,11];
export function decodeDisplay(bits){
 if(!Number.isInteger(bits)||bits<0||bits>4095||(bits&3)===3)throw new Error('Unsupported display options');
 return shifts.map((s,i)=>(bits>>s)&([3,3,3,1,1,1,3,1][i]));
}
export function encodeDisplay(values){
 validateLink(values);
 if(values.length!==19)throw new Error('RC9.49 required');
 return shifts.reduce((bits,s,i)=>bits|(values[i+11]<<s),0);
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
export function activityMap(board,heat){
 const entries=board.leds.filter(p=>p.matrix).concat([
   {matrix:[4,5],x:96,y:40,encoder:true},{matrix:[9,5],x:128,y:40,encoder:true}
 ]);
 const total=heat.reduce((a,b)=>a+b,0);
 const left=heat.slice(0,30).reduce((a,b)=>a+b,0);
 return {total,left,right:total-left,keys:entries.map(p=>{
   const [r,c]=p.matrix,n=heat[r*6+c];
   return {...p,n,percent:total?100*n/total:0};
 })};
}
// A successful reply establishes a data path. No jack-detect signal exists.
export function connectionSummary(mode,s,m,ru=false){
 const t=(en,local)=>ru?local:en;
 const policy=['Auto',t('BLE only','Только BLE'),t('Prefer TRRS','Приоритет TRRS')][mode]??'—';
 const active=s.trrs?(s.ble?'TRRS + BLE':'TRRS'):s.ble?'BLE':t('No link','Нет связи');
 const info=s.trrs&&m.paths?t('TRRS replies confirmed.','Ответы TRRS подтверждены.'):
   s.trrs?t('TRRS data confirmed.','Передача данных по TRRS подтверждена.'):
   mode===1?t('Wire polling disabled by settings.','Опрос TRRS выключен в настройках.'):
   m.wireState===6?t('Wire task stopped. Restart LEFT.','Опрос остановлен. Перезапустите LEFT.'):
   m.wireState===5?t('Wire polling inactive. Check firmware versions.','Опрос выключен. Проверьте версии прошивок.'):
   m.wireState===1?t('Checking TRRS replies.','Проверяем ответы TRRS.'):
   m.wireState===4?t('TRRS exchange error. Check the counters below.','Ошибка обмена TRRS. Проверьте счётчики ниже.'):
   m.wireState===3?t('TRRS replies stopped.','Ответы по TRRS прекратились.'):
   t('No confirmed TRRS reply. Cable presence cannot be sensed.','Нет подтверждённого ответа TRRS. Наличие штекера не определяется.');
 return t('Device mode','Режим на плате')+' · '+policy+'   /   '+t('Active','Связь')+' · '+active+' — '+info;
}
export class LinkDraft {
 constructor(name,storage){
   this.key=name?'sofle:link-draft:2:rmk:'+encodeURIComponent(name):'sofle:link-draft:1';
   this.storage=storage;
 }
 read(){
   this.token=this.storage.getItem(this.key);
   return this.token===null?null:validateLink(JSON.parse(this.token));
 }
 write(value){
   const text=value?JSON.stringify(validateLink(value)):null;
   const live=this.storage.getItem(this.key);
   if(live!==this.token&&live!==text)throw new Error('Another tab changed this draft. Export before reloading.');
   if(text)this.storage.setItem(this.key,text);else this.storage.removeItem(this.key);
   this.token=text;
 }
}
export function attachLink(root,session,run,notify,monitor,board,remember){
 if(!root?.querySelector)return;
 let draft=null,slot,projectName,unsaved=false,storageWarning='';
 function warning(e){
   storageWarning=(document.documentElement.lang==='ru'?'Черновик недоступен. Экспортируйте настройки. ':'Draft unavailable. Export settings. ')+e.message;
   notify(storageWarning);
 }
 function store(v){
   draft=v;
   try{slot.write(v);storageWarning='';}catch(e){warning(e);}
 }
 function select(name,copy=false){
   if(projectName===name)return;
   if(!copy)offlineReference=undefined;
   projectName=name;const previous=draft;slot=null;draft=null;
   try{slot=new LinkDraft(name,localStorage);draft=slot.read();storageWarning='';}
   catch(e){slot=null;warning(e);}
   if(copy&&previous&&!draft)store(previous);
   if(draft && copy && JSON.stringify(previous)!==JSON.stringify(draft)){
     unsaved=true;dirty=true;
     if(bound){values=[...draft];bound.linkEdited=true;mount(language==='ru');}
     return;
   }
   if(!copy){
     dirty=false;unsaved=false;
     if(bound&&draft){values=[...draft];dirty=unsaved=bound.linkEdited=true;mount(language==='ru');return;}
     if(bound){values=[...bound.linkSettings];bound.linkEdited=false;mount(language==='ru');}
   }
 }
 function unsupported(data){
   return !!data&&((bound?.capability.link===1&&(data[1]>2||data[10]!==1))||(data.length===19&&bound?.linkSettings.length!==19));
 }
 function fields(){
   const a=Array.from({length:10},(_,i)=>Number(el('link-'+i).value||'NaN')+([5,6].includes(i)?100:0));
   a.push(1+2*Number(el('link-10')?.value??0)+8*Number(el('link-11')?.value??0));
   if(bound.linkSettings.length===19)for(let i=12;i<20;i++)a.push(Number(el('link-'+i).value));
   return validateLink(a);
 }
 function stage(data){
   store(validateLink(data));unsaved=true;
   if(!bound)return;
   if(unsupported(data)){dirty=bound.linkEdited=true;notify(data.length===19?'Requires RC9.49':'Requires RC9.26');return;}
   values=[...data];dirty=true;bound.linkEdited=true;mount(language==='ru');
   el('link-panel').open=true;el('link-save').disabled=true;document.getElementById('save-all').disabled=true;
   el('link-note').textContent=language==='ru'?'Черновик загружен. Сначала примените изменения.':'Draft loaded. Preview before saving.';paint();
 }

 let bound,values,offlineReference,dirty=false,samples=[],timer,watch=false,loading=false,language;
 const el=id=>root.querySelector('#'+id);
 function mount(ru){
  const t=(a,b)=>ru?b:a;
  const power=[t('Inherit','Наследовать'),'Auto','Eco','Normal'];
  const labels=[
   [t('Link','Связь'),['Auto',t('BLE only','Только BLE'),t('Prefer wire','Приоритет TRRS')]],
   [t('Left OLED','Левый OLED'),[t('Panda','Панда'),t('Overview · WPM + Live (9.43+)','Обзор · WPM + Live (9.43+)'),t('Diagnostics','Диагностика')]],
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
  const paired=bound.linkSettings.length===19;
  if(paired){
    labels[1][1][1]=t('Overview · WPM','Обзор · WPM');
    const on=[t('Show','Показать'),t('Hide','Скрыть')];
    labels.push([t('Right OLED · page 0','Правый OLED · стр. 0'),[t('Auto · Live with Overview','Авто · Live с обзором'),'Live','Speed']],
      [t('Tap visibility','Видимость нажатия'),['80 ms',t('Off','Выкл.'),'50 ms','120 ms']],
      [t('Live · FPS limit','Live · лимит FPS'),['30','20','15','10']],
      ['HELD',on],['PEAK',on],[t('RIGHT feedback','Отклик RIGHT'),[t('Local','Локальный'),t('Via LEFT','Через LEFT')]],
      [t('WPM window','Окно WPM'),['2 s','1 s','3 s','5 s']],
      [t('Numeric keypad · WPM','Цифровой блок · WPM'),[t('Always','Всегда'),t('With Num Lock','С Num Lock')]]);
  }
  const open=el('link-panel')?.open;
  root.innerHTML='<details id="link-panel"><summary>'+t('Connection, screens & power','Связь, экраны и питание')+'</summary><p id="link-result" role="status"></p><div id="link-fields"></div><div class="toolbar"><button id="link-apply">'+t('Preview settings','Применить в ОЗУ')+'</button><button id="link-save">'+t('Save all','Сохранить всё')+'</button><button id="link-refresh">'+t('Read status','Прочитать статус')+'</button><label><input id="link-watch" type="checkbox"> '+t('Monitor · 2 s','Мониторинг · 2 с')+'</label></div><p id="link-note" class="hint"></p><pre id="link-info"></pre><canvas id="link-graph" height="76" width="650"></canvas><p class="hint">'+t('TRRS response rate · last 60 samples. VDDH is a rail estimate. Shared timers never connect batteries. Save all writes settings and statistics.','Ответы TRRS · 60 последних замеров. VDDH — оценка питания. Общие таймеры не управляют цепью питания. «Сохранить всё» записывает настройки и статистику.')+'</p></details>';
  const row=el('link-apply').parentNode;
  if(advanced)el('link-panel').insertAdjacentHTML('beforeend','<p class="hint">'+t('Sync local date after LEFT restarts. Four dated records. Key counts by position reset on reboot.','После перезапуска LEFT сверьте дату. Хранятся 4 даты. Карта нажатий сбрасывается при перезапуске.')+'</p>');
  const button=(id,name,action)=>{const b=document.createElement('button');b.id=id;b.textContent=name;b.onclick=action;row.append(b);};
  button('link-draft',t('Restore draft','Из черновика'),()=>{if(draft){remember();stage(draft);run(async()=>{});}});
  button('link-discard',t('Discard edits','Отменить правки'),()=>{
    remember();if(bound.linkChanged){bound.linkChanged=false;bound.linkUnsaved=false;}unsaved=!!bound.linkUnsaved;values=[...bound.linkSettings];dirty=false;bound.linkEdited=false;store(bound.linkUnsaved?values:null);
    mount(ru);paint();notify(t('Showing last read RAM settings','Показаны настройки из ОЗУ'));
    run(async()=>{});
  });
  if(advanced){
    button('link-activity',t('Activity & errors','Активность и ошибки'),()=>activity(false));
    button('link-clock',t('Sync local date','Сверить дату с ПК'),()=>activity(true));
    el('link-panel').insertAdjacentHTML('beforeend','<pre id="link-days"></pre><div id="link-heat"></div>');
  }
  if(paired)button('link-peak',t('Reset PEAK','Сбросить PEAK'),()=>run(async()=>{
    const c=bound;await c.resetPeak();if(session()===c)notify(t('PEAK reset to current holds','PEAK сброшен до числа удерживаемых клавиш'));
  }));
  if(watch){clearTimeout(timer);queueMicrotask(schedule);}
  labels.forEach(([text,choices],i)=>{
    const label=document.createElement('label');label.textContent=text;
    const field=document.createElement(choices?'select':'input');field.id='link-'+i;
    if(choices)choices.forEach((v,j)=>field.add(new Option(v,String(j))));
    else {field.type='number';field.min=i<5?0:-100;field.max=100;field.step=1;}
    field.value=String(i>=12?(values[i-1]??bound.linkSettings[i-1]):i===10?(values[10]>>1)&3:i===11?values[10]>>3:values[i]-([5,6].includes(i)?100:0));
    field.oninput=()=>{
      try{const next=fields();remember();values=next;store(next);}
      catch{notify(t('Invalid setting','Некорректное значение'));}
      unsaved=true;dirty=true;bound.linkEdited=true;el('link-save').disabled=true;document.getElementById('save-all').disabled=true;el('link-note').textContent=storageWarning||t('Preview changes before saving.','Сначала примените изменения.');};
    label.append(field);el('link-fields').append(label);
  });
  el('link-apply').onclick=()=>{
   let next;try{next=fields();}catch{notify(t('Check numeric ranges','Проверьте диапазоны'));return;}
   const c=bound;
   if(c.linkChanged&&!globalThis.confirm(t('Settings changed on keyboard. Preview these local values anyway?','Настройки изменились на клавиатуре. Применить местные значения?')))return;
   run(async()=>{await c.previewLink(next);c.linkChanged=false;if(session()!==c)return;
     values=next;store(next);dirty=false;c.linkEdited=false;c.linkUnsaved=true;
     el('link-note').textContent=t('In RAM. Use Save all to keep.','В ОЗУ. Для записи выберите «Сохранить всё».');notify(el('link-note').textContent);});
  };
  el('link-save').onclick=()=>document.getElementById('save-all').click();
  el('link-refresh').onclick=()=>refresh();
  el('link-watch').checked=watch;el('link-watch').onchange=()=>{watch=el('link-watch').checked;schedule();};
  el('link-panel').open=open??!root.closest('[role=tabpanel]')?.hidden;el('link-panel').ontoggle=schedule;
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
    const map=activityMap(board,data.heat);
    const share=n=>map.total?(100*n/map.total).toFixed(1)+'%':'0%';
    rows.push('LEFT '+map.left+' ('+share(map.left)+')   RIGHT '+map.right+' ('+share(map.right)+')');
    rows.push((ru?'Не использовано · ':'Unused · ')+map.keys.filter(p=>!p.n).length+'/60');
    el('link-days').textContent=rows.join('\n');
    const heat=el('link-heat'),max=Math.max(1,...data.heat);
    heat.replaceChildren();
    for(const {x,y,matrix,n,encoder} of map.keys){
      const cell=document.createElement('span');
      cell.textContent=(encoder?'◉ ':'')+n;
      cell.title=matrix.join(',')+' · '+n+' · '+share(n);
      cell.setAttribute('aria-label',cell.title);
      cell.style.left=x/240*100+'%';cell.style.top=(y-7)/70*100+'%';
      cell.style.background='rgba(34,184,153,'+(.06+.7*Math.sqrt(n/max))+')';
      heat.append(cell);
    }
  });
 }
 function paint(){
  el('link-draft').disabled=!draft;

  const m=bound.linkStats,split=bound.statusSnapshot?.splitLink;if(!m||!split)return;
  const s=m.paths?{...split,ble:m.paths.ble,trrs:m.paths.trrs}:split;
  const mark=x=>x==null?'—':x?'ON':'OFF',v=x=>x?(x/1000).toFixed(3)+' V':'—';
  const versions=bound.statusSnapshot.versions;
  const version=n=>n?(n>>8)+'.'+(n&255):'—';
  const result=el('link-result');
  result.dataset.live=String(s.trrs);
  result.textContent=connectionSummary(bound.linkSettings[0],s,m,language==='ru');
  const lines=[
    'LEFT '+version(versions.left)+'   RIGHT '+version(versions.right)+'   RECEIVER '+version(m.receiverVersion||versions.receiver),
    ...(bound.capability.link===2?['TRRS '+(['no reply','probe','on','lost','error','off','stopped'][m.wireState]||'—')+'   Receiver stack '+(m.receiverStack?m.receiverStack+' B':'—')]:[]),
    'LEFT USB '+mark(m.usbLeft)+'   RIGHT USB '+mark(m.usbRight)+'   RIGHT RGB '+mark(m.visibleRight),
    'VDDH   L '+v(m.mvLeft)+'   R '+v(m.mvRight),
    ...(m.paths?[(language==='ru'?'Последний ввод RIGHT (<2 с)  ':'Last RIGHT input (<2 s)  ')+(m.paths.last??'—')]:[]),
    (m.paths?(language==='ru'?'Доступно  ':'Available  '):'')+'TRRS '+mark(s.trrs)+'   BLE '+mark(s.ble)+'   Q '+(m.quality==null?'—':m.quality+'%')+'   RTT '+(s.trrs&&m.rttUs?(m.rttUs/1000).toFixed(1)+' ms':'—'),
    'RIGHT → TRRS '+s.wireFirstPresses+'   BLE '+m.radioFirst+'   CRC/invalid '+m.crcOrInvalid+'   timeout '+m.timeouts,
    'Scan max L/R µs   '+m.scanMaxUs+' / '+(m.rightMaxUs??'—')+'   Stack L/R B   '+(m.stackBytes??'—')+' / '+(m.rightStackBytes??'—'),
    'UART '+m.counters.uart+'   DMA '+m.counters.dmaStop+'   late '+m.counters.late+'   clock '+m.counters.clock];
  if(m.frames){
    const f=m.frames;
    lines.push('TRRS RX '+f.physical+'   OK '+f.accepted+'   DUP '+f.duplicate+'   DROP '+f.rejected,
      'Fallback '+f.fallback+'   Errors '+f.errors+'   Pending '+f.pending);
  }
  if(m.live){
    const d=m.live;
    lines.push('BLE RTT '+(d.ble?d.ble+' ms':'—')+'   MAX '+(d.maxBle?d.maxBle+' ms':'—')+'   TRRS MAX '+(d.maxWire?(d.maxWire/1000).toFixed(1)+' ms':'—'),
      (language==='ru'?'Очередь MAX ':'Queue MAX ')+d.depth+'/64   '+(language==='ru'?'Восстановлено ':'Repaired ')+d.repairs+'   '+(language==='ru'?'Смен пути ':'Switches ')+d.switches+'   Live gaps ~'+d.gaps);
  }
  if(m.display){
    const d=m.display,ru=language==='ru';
    const ms=value=>value==null?'—':value+' ms';
    lines.push('RIGHT OLED FPS '+(d.fps??'—')+'   '+(ru?'Возраст':'Age')+' '+ms(d.ageMs),
      (ru?'Первая синхронизация':'Initial sync')+' '+ms(d.initialSyncMs)+'   '+(ru?'Переполнения очереди клавиш':'Key queue overflows')+' '+d.overflows);
  }
  if(m.paths){
    const drops=c=>c?c.rx+'/'+c.tx:'—';
    lines.push((language==='ru'?'Потери служебных сообщений TRRS':'TRRS control drops')+
      ' RX/TX   LEFT '+drops(m.paths.left)+'   RIGHT '+drops(m.paths.right));
  }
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
  if(!c){
    // Retain verified values in memory only, independent of optional draft storage.
    if(bound)offlineReference=[...bound.linkSettings];
    bound=null;watch=false;clearTimeout(timer);root.replaceChildren();return;}
  const lang=document.documentElement.lang;
  if(bound===c&&c.linkChanged&&!dirty&&!c.linkUnsaved){
    values=[...c.linkSettings];c.linkChanged=false;mount(lang==='ru');
  }
  if(bound!==c||(!dirty&&lang!==language)){
   if(bound!==c){
     dirty=!!draft&&(unsaved||JSON.stringify(draft)!==JSON.stringify(c.linkSettings));
     c.linkEdited=dirty;
     if(dirty)unsaved=true;
     values=[...(dirty&&!(c.capability.link===1&&(draft[1]>2||draft[10]!==1))?draft:c.linkSettings)];samples=[c.linkStats.quality];watch=false;
   }
   bound=c;language=lang;mount(lang==='ru');
  }
  for(const field of root.querySelectorAll('input,select,button'))field.disabled=busy;
  if(dirty){
    document.getElementById('save-all').disabled=true;
    el('link-note').textContent=storageWarning||(lang==='ru'?'Черновик. Примените или отмените правки.':'Draft pending. Preview or discard edits.');
  }
  if(dirty&&unsupported(draft)){
    el('link-apply').disabled=true;
    el('link-note').textContent=draft.length===19?'Draft requires RC9.49.':'Draft requires RC9.26. Export or discard it.';
  }
  if(c.linkChanged&&c.linkUnsaved){
    c.linkEdited=dirty=true;
    document.getElementById('save-all').disabled=true;
    el('link-note').textContent=lang==='ru'?'Параметры на клавиатуре изменились. Примените или отмените правки.':'Keyboard settings changed. Preview or discard edits.';
  }
  el('link-save').disabled=busy||dirty||document.getElementById('save-all').disabled;
  if(!dirty&&!c.linkUnsaved){
    if(c.linkSaved){
      if(unsaved&&JSON.stringify(draft)===JSON.stringify(c.linkSettings)){store(null);unsaved=false;}
      c.linkSaved=false;
    }
    el('link-note').textContent=storageWarning?storageWarning:draft?(lang==='ru'?'Есть черновик. Загрузите его вручную.':'A draft is available. Restore manually.'):'';
  }
  if(!busy)paint();
 };
 update.stage=stage;
 update.select=select;
 update.pending=()=>unsaved;
 update.resetReference=()=>{offlineReference=undefined;};
 update.snapshot=()=>({projectName,draft,unsaved,values:bound?values:offlineReference,dirty});
 update.restore=entry=>{
   if(!entry||entry.projectName!==projectName)return;
   if(JSON.stringify(entry.draft)!==JSON.stringify(draft))store(entry.draft);
   unsaved=entry.unsaved;
   if(!bound){offlineReference=entry.values;return;}
   values=[...(entry.values??(entry.unsaved?entry.draft:null)??bound.linkSettings)];
   dirty=entry.dirty||(!entry.values&&entry.unsaved)||JSON.stringify(values)!==JSON.stringify(bound.linkSettings);
   bound.linkEdited=dirty;
   mount(language==='ru');
 };
 select('');
 update.export=()=>{
   if(bound&&!unsupported(draft))return fields();
   if(draft?.length===11&&offlineReference?.length===19)return [...draft,...offlineReference.slice(11)];
   return draft??offlineReference;
 };
 return update;
}
