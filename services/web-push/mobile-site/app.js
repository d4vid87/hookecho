const claim = location.hash.slice(1);
history.replaceState(null, '', '/');
const button = document.querySelector('button');
function status(title, detail) {
  document.querySelector('#state').textContent = title;
  document.querySelector('#detail').textContent = detail;
}
async function start() {
  if (!/^[a-f0-9]{64}$/.test(claim)) {
    status('Manage in HookEcho', 'Go to Places → Chrome push to connect or send a test.');
    return;
  }
  const config = await (await fetch('/key')).json();
  if (!config.key) throw new Error();
  const bytes = Uint8Array.from(atob(config.key.replaceAll('-', '+').replaceAll('_', '/')), c=>c.charCodeAt(0));
  await navigator.serviceWorker.register('/sw.js');
  const registration=await navigator.serviceWorker.ready;
  status('Connect this phone', 'Allow notifications in Chrome. Your one-time link expires in five minutes.');
  button.hidden=false;
  let reset=false;
  button.onclick=async()=>{
    button.disabled=true;
    try {
      if (await Notification.requestPermission() !== 'granted') {
        status('Permission needed','Allow notifications for this site in Chrome, then try again.');
        return;
      }
      status('Connecting…','Waiting for Chrome and HookEcho.');
      if (reset) {
        const old=await registration.pushManager.getSubscription();
        if (old && !await old.unsubscribe()) throw new Error();
        reset=false;
        button.textContent='Allow warning push';
      }
      const subscription=await registration.pushManager.subscribe({userVisibleOnly:true,applicationServerKey:bytes});
      const response=await fetch('/connect',{method:'POST',headers:{'content-type':'application/json'},
        body:JSON.stringify({claim,subscription})});
      if (response.status===409) {
        status('Chrome is already linked','Disconnect from the previous HookEcho install first. If you no longer have it, reset this site’s Chrome subscription. The previous install will stop receiving push here.');
        button.textContent='Reset subscription and connect';
        reset=true;
        return;
      }
      if (!response.ok) {
        const details={
          429:'Wait one minute before trying again.',
          502:'Chrome could not receive the connection test. Check permissions, then open a fresh link in HookEcho.',
        };
        status('Unable to pair',details[response.status]??'Open a fresh connection link from Places in HookEcho.');
        return;
      }
      const result=await response.json();
      button.hidden=true;
      status('Connected',result.count ? 'Check for the connection test notification. Return to HookEcho to manage your saved areas.'
        : 'Return to HookEcho and save a place to start receiving warnings.');
    } catch {
      status('Connection failed','Check your internet connection and Chrome notification settings.');
    } finally { button.disabled=false; }
  };
}
start().catch(()=>status('Push unavailable','Use Chrome on Android and open a new link from HookEcho.'));
