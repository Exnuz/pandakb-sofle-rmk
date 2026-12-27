// SPDX-License-Identifier: MIT
// Optional real-browser check. Only the WebHID boundary is replaced.
const {chromium}=require('playwright');
const {spawn}=require('node:child_process');
const assert=require('node:assert/strict');
const path=require('node:path');
(async()=>{
 const server=spawn(process.env.PYTHON||'python',['-u',path.join(__dirname,'../serve.py'),'--port','0'],{windowsHide:true,stdio:['ignore','pipe','inherit']});
 let browser;
 try {
  const url=await new Promise((resolve,reject)=>{
   server.once('error',reject);server.once('exit',()=>reject(Error('server stopped')));
   server.stdout.once('data',d=>resolve(d.toString().split(' ')[1]));
  });
  browser=await chromium.launch({channel:process.env.BROWSER_CHANNEL||'chrome',headless:true});
  const context=await browser.newContext();const page=await context.newPage();page.setDefaultTimeout(5000);
  const errors=[];page.on('pageerror',e=>errors.push(e.message));
  await page.addInitScript(()=>{
    class Keyboard extends EventTarget {
      vendorId=0x4c4b;productId=0x5350;collections=[{usagePage:0xff60,usage:0x61}];
      async open(){} async close(){}
      async sendReport(id,r){
        const op=r[1],view=new DataView(r.buffer);
        if(r[0]===254)r.set([6,0,0,0,80,83,76,82,77,75,83,50]);
        else if(r[0]===17)r[1]=8;
        else if(op===172)r.set([2,172,80,67,79,76,1,2,1,8,72,1,153,1,1,1,1,1,17]);
        else if(op===167)r.fill(32,5,5+3*r[4]);
        else if(op===173){r.set([31,9,31,9,0,0,2,8,20,0,255,128,0,0,0],2);r.set([255,89],23);r.set([1,window.noWire?1:3],28);}
        else if(op===177)r.set(Array(5).fill([8,20,0,255,128]).flat(),2);
        else if(op===179){view.setUint16(30,2,true);r.set([0,0,0,128,1,0,0,0,0,1,1,1,0,0,0,0,1,1,0,255,0,1,2,3,4,5,6,7],2);}
        else if(op===174)view.setUint32(3,3119611764,true);
        else if(op===188&&view.getUint16(2,true)===2)window.legacyCount=(window.legacyCount||0)+1;
        else if(op===182)r.set([0,3,1,100,100,100,100,0,0,1,45,2,0,1,49,0,0],2);
        else if(op===184||op===185){r.set([1,5,99],2);if(op===185)r[26]=1;}
        else if(op===186){
          if(!r[2])r[27]=1;
          else if(r[2]===253){r[3]=49;r[4]=12;r.set([53,24,10,0,45,0,1,1,57],23);}
          else if(r[2]===252)r.set([57,window.noWire?1:3,1,3,0,2,0,0],3);
          else if(r[2]===254)view.setUint32(3,window.noWire?0:70000,true);
          else{r[30]=1;if(r[2]>=3)view.setUint32(4,10,true);}
        }else if(![169,171].includes(op))throw Error('unexpected write '+op);
        const event=new Event('inputreport');event.data=view;this.dispatchEvent(event);
      }
    }
    const hid=new EventTarget();hid.requestDevice=async()=>[new Keyboard()];
    Object.defineProperty(navigator,'hid',{value:hid});
  });
  await page.goto(url);await page.waitForSelector('.led');
  await page.selectOption('#language','ru');await page.click('#detect');
  await page.click('#tab-link');await page.waitForSelector('#link-result');
  assert.match(await page.textContent('#link-result'),/TRRS \+ BLE/);
  await page.click('#tab-keys');
  const positions=await page.locator('.underglow .led').evaluateAll(nodes=>Object.fromEntries(nodes.map(el=>{
    const b=el.getBoundingClientRect();return [el.dataset.led,[b.x+b.width/2,b.y+b.height/2]];
  })));
  assert.equal(Object.keys(positions).length,14);
  for(let i=0;i<7;i++){
    assert(Math.abs(positions[i][0]+positions[36+i][0]-positions[0][0]-positions[36][0])<1);
    assert.equal(positions[i][1],positions[36+i][1]);
  }
  assert(positions[2][1]<positions[1][1]&&positions[1][1]<positions[0][1]&&positions[0][1]<positions[4][1]);
  await page.click('[data-led="4"]');
  const pressed=await page.getAttribute('[data-led="4"]','aria-pressed');
  await page.click('#tab-effects');await page.waitForSelector('#sim-rgb');
  await page.click('#tab-keys');
  assert.equal(await page.getAttribute('[data-led="4"]','aria-pressed'),pressed);
  await page.click('#tab-link');
  assert(await page.isDisabled('#save'));
  assert.match(await page.textContent('#link-info'),/70000/);
  assert.match(await page.textContent('#link-info'),/RIGHT OLED FPS 24.*10 ms/);
  assert.match(await page.textContent('#link-info'),/45 ms.*257/);
  assert.match(await page.textContent('#link-info'),/RIGHT \(<2 .*?\)  BLE/);
  assert.match(await page.textContent('#link-info'),/RX\/TX   LEFT 3\/2   RIGHT —/);
  // Hold the real same-origin Web Lock from a second tab during a status read.
  const other=await page.context().newPage();
  await other.goto(url);
  await other.evaluate(()=>new Promise(ready=>{
    navigator.locks.request('pandakb-colors-hid',()=>new Promise(release=>{
      window.releaseUSB=release;ready();
    }));
  }));
  await page.click('#link-refresh');
  await page.waitForFunction(()=>/другой вкладкой|Another Colors tab/.test(document.querySelector('#status').textContent));
  assert(!(await page.isDisabled('#disconnect')));
  await other.evaluate(()=>window.releaseUSB());
  await other.close();
  await page.evaluate(()=>window.noWire=true);
  await page.click('#link-refresh');
  await page.waitForFunction(()=>document.querySelector('#link-result').dataset.live==='false');
  assert.match(await page.textContent('#link-result'),/Нет подтверждённого ответа TRRS/);
  assert.match(await page.textContent('#link-info'),/TRRS RX 0/);
  await page.evaluate(()=>window.noWire=false);
  await page.click('#link-refresh');
  await page.waitForFunction(()=>document.querySelector('#link-result').dataset.live==='true');
  await page.click('#link-activity');await page.waitForSelector('#link-heat span');
  assert.equal(await page.locator('#link-heat span').count(),60);
  assert.match(await page.textContent('#link-info'),/12\/64/);
  await page.selectOption('#link-12','1');
  await page.selectOption('#link-18','3');
  await page.click('#undo');assert.equal(await page.inputValue('#link-18'),'0');
  await page.click('#redo');assert.equal(await page.inputValue('#link-18'),'3');
  assert.equal(await page.inputValue('#link-12'),'1');
  await page.selectOption('#link-0','2');
  assert.match(await page.textContent('#link-result'),/Auto/);
  await page.click('#undo');assert.equal(await page.inputValue('#link-0'),'0');
  await page.click('#redo');assert.equal(await page.inputValue('#link-0'),'2');
  await page.click('#disconnect');await page.click('#detect');
  await page.waitForSelector('#link-panel');
  assert.equal(await page.inputValue('#link-0'),'2');
  assert(await page.isDisabled('#save-all'));
  assert(await page.isDisabled('#undo'));
  await page.waitForFunction(()=>document.querySelector('header').textContent.includes('Offline ready'));
  await page.context().setOffline(true);await page.reload();await page.waitForSelector('.led');
  assert.equal(await page.locator('.led').count(),72);
  await page.click('#detect');await page.click('#tab-link');await page.waitForSelector('#link-panel');
  assert.equal(await page.inputValue('#link-0'),'2');
  assert(await page.isDisabled('#save-all'));
  await page.evaluate(()=>document.querySelector('#link-discard').click());
  await page.waitForFunction(()=>!document.querySelector('#save-all').disabled);
  assert.equal(await page.inputValue('#link-0'),'0');
  for(const [id,bad] of [['sys-21','0'],['slot-brightness','']]){
    const set=value=>page.evaluate(([id,value])=>{
      const field=document.getElementById(id);field.value=value;
      field.dispatchEvent(new Event('input'));field.dispatchEvent(new Event('change'));
    },[id,value]);
    const old=await page.inputValue('#'+id);await set(bad);
    for(const action of ['preview-device','save-all','link-save','preview-preferences'])assert(await page.isDisabled('#'+action));
    await set(old);assert(!(await page.isDisabled('#save-all')));
  }
  async function exportAll(){
    const download=page.waitForEvent('download');
    await page.evaluate(()=>document.querySelector('#export-device').click());
    return JSON.parse(await require('node:fs/promises').readFile(await (await download).path(),'utf8'));
  }
  const live=await exportAll();assert.equal(live.linkReference.length,19);
  await page.click('#disconnect');
  assert.deepEqual(await exportAll(),live);
  await page.click('#detect');await page.waitForSelector('#link-panel');
  await page.waitForFunction(()=>!document.querySelector('#save-all').disabled);
  assert(await page.isDisabled('#prepare-legacy'));
  await page.evaluate(()=>document.querySelector('#export-device').click());
  await page.evaluate(()=>document.querySelector('#confirm-export').click());
  assert(!(await page.isDisabled('#prepare-legacy')));
  page.once('dialog',dialog=>dialog.accept());
  await page.evaluate(()=>document.querySelector('#prepare-legacy').click());
  await page.waitForFunction(()=>window.legacyCount===1&&!document.querySelector('#disconnect').disabled);
  await page.click('#tab-effects');
  for(let mode=10;mode<=16;mode++){
    await page.selectOption('#pref-mode',String(mode),{force:true});
    assert.equal(await page.inputValue('#slot-mode'),String(mode));
  }
  assert.deepEqual(errors,[]);console.log('PASS Chrome: mock WebHID, diagnostics, 60 positions, Undo/Redo, offline reload');
 }finally{await browser?.close();server.kill();}
})().catch(e=>{console.error(e);process.exitCode=1;});
