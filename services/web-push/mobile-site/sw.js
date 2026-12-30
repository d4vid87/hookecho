self.addEventListener('install',event=>event.waitUntil(self.skipWaiting()));
self.addEventListener('activate',event=>event.waitUntil(self.clients.claim()));
self.addEventListener('push',event=>event.waitUntil((async()=>{
  const msg=event.data?.json();
  if (!msg || !Number.isFinite(msg.validUntil) || Date.now() >= Math.min(msg.expires,msg.validUntil)) return;
  if (msg.connected===true) {
    await self.registration.showNotification('HookEcho · Connection test',{
      body:'Chrome can receive push. Return to HookEcho to check your saved areas.',
      icon:'/icon.png',tag:'hookecho-connected',
    });
    return;
  }
  const test=msg.test===true;
  if (!test && (!/ (Warning|Emergency)$/.test(msg.hazard) || !/^[\w.:-]{1,256}$/.test(msg.bulletin))) return;
  const title=test ? 'HookEcho · Push test' : msg.hazard;
  const expiry=new Date(msg.expires).toLocaleTimeString([],{hour:'numeric',minute:'2-digit'});
  const body=test ? (msg.area ? 'Test only. A simulated warning matched your watch area.' : 'Test only. Server delivery is working.')
    : 'NWS · '+msg.change+' in a saved area until '+expiry+'. Tap for the bulletin.';
  await self.registration.showNotification(title,{body,icon:'/icon.png',tag:msg.tag,renotify:!test,
    data:test ? {} : {bulletin:msg.bulletin}});
})()));
self.addEventListener('notificationclick',event=>{
  event.notification.close();
  const id=event.notification.data?.bulletin;
  event.waitUntil(self.clients.openWindow(id ? 'https://app.hookecho.io/?bulletin='+encodeURIComponent(id) : self.location.origin));
});
