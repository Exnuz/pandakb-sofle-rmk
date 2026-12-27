// SPDX-License-Identifier: MIT
import {frames} from './oled.mjs';

let state, timer;
const painted = new WeakMap();
function oled(canvas,index){
  if(painted.get(canvas)===index)return;
  const ctx=canvas.getContext('2d');
  ctx.fillStyle='#060b13';ctx.fillRect(0,0,32,128);
  ctx.fillStyle='#ddfbff';
  frames[index].match(/../g).forEach((byte,i)=>{
    const bits=parseInt(byte,16);
    for(let b=0;b<8;b++) if(bits&(1<<b))ctx.fillRect(i%32,Math.floor(i/32)*8+b,1,1);
  });
  painted.set(canvas,index);
}
// Same integer phase, mirrored strip layout and HSV wheel as the controller.
function scenery(i,p,time){
  const j=i%36,n=j-7,c=Math.floor(n/5);
  const x=j<7?Math.floor(j*15/6):3*c;
  const y=j<7?15:3*(c%2?n%5:4-n%5);
  const col=i<36?x:36-x;
  const phase=Math.floor(time/(10+Math.floor((80-Math.floor(p.speed*75/255))/2)))&0xffffff;
  const tri=n=>Math.abs((n&255)-128),noise=n=>Math.imul(n,2654435769)>>>24;
  let h=p.hue,v=255;
  switch(p.mode){
    case 10:h+=x*5;v=120+x*9;break;
    case 11:{const t=phase+noise(i)*13;v=noise((t>>>8)*73+i)<56?Math.max(0,48-tri(t))*5+8:8;break;}
    case 12:v=255-((phase+176-(15-x)*8)%176)*5;break;
    case 13:h+=tri(phase+col*5+y*3)>>1;v=88+tri((phase>>1)+col*7);break;
    case 14:v=255-Math.abs(tri(phase)-Math.floor(col*128/36))*12;break;
    case 15:v=255-((phase+noise(col+3)+192-y*8)%192)*6;break;
    case 16:{const k=(phase>>3)+i*13;v=144+Math.floor((noise(k)*(8-phase%8)+noise(k+1)*(phase%8))/20);break;}
  }
  h&=255;
  const r=h%43*6;
  return [[255,r,0],[255-r,255,0],[0,255,r],[0,255-r,255],[r,0,255],[255,0,255-r]][Math.floor(h/43)]
    .map(a=>Math.floor((255-Math.floor((255-a)*p.saturation/255))*Math.max(0,v)/255));
}
export function sampleColor(led,i,layer,p,time,caps=false){
  const {mode,brightness,saturation,speed,hue,zone}=p;
  const j=i%36, glow=j<7;
  if(mode===4||brightness===0||zone===1&&glow||zone===2&&!glow)return '#111824';
  const unit=80-Math.floor(speed*75/255), phase=Math.floor(time/unit);
  let rgb;
  if(mode>=10)rgb=scenery(i,p,time);
  else if(mode===8){
    if((led.flags&7)&&!(caps&&(led.flags&2)))return '#111824';
    rgb=(led.flags&8)&&Math.floor(time/800)%2?led.blink:led.rgb;
  }else if(mode===3)rgb=[255,255,255];
  else if(mode===1)rgb=[[180,210,255],[255,130,50],[80,190,255],[210,100,255],[100,230,120],[255,110,170],[240,210,70],[170,160,255]][layer];
  else if(mode===0){
    const group=[4,0,0,0,0,0,0,0,0,4,4,1,1,1,1,2,2,2,2,4,4,3,3,3,3,3,3,3,3];
    rgb=glow?[0,0,0]:[[185,160,196],[212,179,107],[128,170,167],[149,180,123],[199,214,194]][group[j-7]];
  }else{
    const h=(mode===2?phase+j*7:mode===7?phase:hue)%256;
    const wave=mode===6?1-Math.abs(1-(phase/4%510)/255):mode===9?Math.max(0,1-Math.abs(j-((time/45)%44))/5):1;
    rgb=[0,4,2].map(k=>255*wave*(1-saturation/255*Math.max(0,Math.min((k+h*6/256)%6,4-(k+h*6/256)%6,1))));
  }
  if(j===0&&caps&&(p.flags&1))rgb=[255,255,255];
  return 'rgb('+rgb.map(x=>Math.round(x*Math.sqrt(brightness/100))).join(',')+')';
}
function paint(){
  const {root,project,layer,p}=state;
  clearTimeout(timer);
  if(!root.querySelector('details').open||document.hidden)return;
  const nodes=document.querySelectorAll('#leds [data-led]');
  const ctx=root.querySelector('#sim-rgb').getContext('2d');
  ctx.fillStyle='#101824';ctx.fillRect(0,0,660,324);
  const t=root.querySelector('#sim-motion').checked?performance.now():1800;

  for(const node of nodes){
    const i=Number(node.dataset.led),glow=i%36<7;
    const x=glow?parseFloat(node.style.left)*6.6:20+parseFloat(node.style.left)*6.45;
    const y=glow?197+parseFloat(node.style.top)*1.25:17+parseFloat(node.style.top)*2;
    ctx.fillStyle=sampleColor(project.layers[layer][i],i,layer,p,t,root.querySelector('#sim-caps').checked);
    ctx.beginPath();ctx.roundRect(x-11,y-10,23,21,5);ctx.fill();
  }
  oled(root.querySelector('#sim-left'),+root.querySelector('#sim-gear').value);
  oled(root.querySelector('#sim-right'),7+Number(root.querySelector('#sim-page').value));
  if(root.querySelector('#sim-motion').checked&&[2,6,7,8,9,11,12,13,14,15,16].includes(p.mode))timer=setTimeout(paint,p.mode>=11?33:80);
}
export function simulate(project,layer,p){
  const root=document.getElementById('simulator');
  if(!root?.querySelector)return;
  state={root,project,layer,p};
  if(!root.querySelector('details')){
    root.innerHTML='<details><summary>RGB + OLED · Preview / Предпросмотр</summary><div class="toolbar"><select id="sim-gear" aria-label="Left OLED"></select><select id="sim-page" aria-label="Right OLED"></select><label><input id="sim-motion" type="checkbox"> Motion / Анимация</label><label><input id="sim-caps" type="checkbox"> Caps Lock</label></div><div style="display:flex;align-items:center;gap:2%;justify-content:center"><canvas width="32" height="128" id="sim-left" style="image-rendering:pixelated;width:9%"></canvas><canvas id="sim-rgb" width="660" height="324" style="width:76%"></canvas><canvas width="32" height="128" id="sim-right" style="image-rendering:pixelated;width:9%"></canvas></div><p class="hint">Sample firmware frames · RGB approximation / Примеры кадров прошивки · Цвета приблизительные</p></details>';
    ['Plain','Glasses','Headset','Crown','Top hat','Mic','Flower','Caps','Layer','Light','Vol +','Vol −','Wake','WPM USB / Обзор USB','Diagnostics / Диагностика','Cable / Кабель','BLE','Lost / Обрыв','Voltage / Напряжение','WPM battery / Обзор от АКБ'].forEach((v,i)=>root.querySelector('#sim-gear').add(new Option(v,String(i<7?i:i+8))));
    ['Speed','Session','Total','Level','Hands','Combo','Awards','Fingers','Live'].forEach((v,i)=>root.querySelector('#sim-page').add(new Option(v,String(i===8?21:i))));
    root.querySelector('details').ontoggle=paint;
    root.onchange=paint;
    document.addEventListener('visibilitychange',paint);
  }
  paint();
}
