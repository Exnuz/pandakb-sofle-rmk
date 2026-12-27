// SPDX-License-Identifier: MIT
const version='sofle-colors-0.11-938.1'.replace(/[^a-z0-9.-]/g,'');
const assets=['index.html','app.mjs','link.mjs','protocol.mjs','board-map.json','editor.mjs','extended.mjs','i18n.mjs','previews.mjs','oled.mjs','legacy.mjs','drafts.mjs','style.css','pwa.js','manifest.webmanifest','icon-192.png','icon-512.png'];
self.addEventListener('install',event=>event.waitUntil(caches.open(version).then(cache=>cache.addAll(assets))));
self.addEventListener('activate',event=>event.waitUntil((async()=>{
  for(const name of await caches.keys())if(name.startsWith('sofle-colors-')&&name!==version)await caches.delete(name);
  await self.clients.claim();
})()));
self.addEventListener('fetch',event=>{
  const url=new URL(event.request.url);
  if(event.request.method!=='GET'||url.origin!==self.location.origin)return;
  const name=url.pathname===new URL('./',self.location).pathname?'index.html':url.pathname.split('/').pop();
  if(!assets.includes(name))return;
  event.respondWith(caches.open(version).then(async cache=>(await cache.match(name))||fetch(event.request)));
});
