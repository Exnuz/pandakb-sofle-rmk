// SPDX-License-Identifier: MIT
if ('serviceWorker' in navigator) {
  navigator.serviceWorker.register('./offline.js', {scope:'./',updateViaCache:'none'})
    .then(() => navigator.serviceWorker.ready)
    .then(() => {
      const note=document.createElement('small');
      note.className='hint';
      note.textContent='Offline ready · Доступно офлайн';
      document.querySelector('header').append(note);
    }).catch(()=>{ /* The loopback editor also works without a worker. */ });
}
