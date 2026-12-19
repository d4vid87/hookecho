const localKey = 'hookecho-web-push-v1';
const API = '/web-push/';
const day = 86400000;
const randomHex = size => Array.from(crypto.getRandomValues(new Uint8Array(size)),
  bit => bit.toString(16).padStart(2, '0')).join('');
// eslint-disable-next-line no-control-regex -- Strip ASCII controls and bidi overrides from notification labels.
const localName = name => name.replace(/[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/g, ' ').trim().slice(0, 70);

export function preview(name, showName) {
  return 'Tornado Warning — ' + (showName && localName(name) ? localName(name) : 'one of your saved places');
}

export function serverPlaces(places) {
  return places.map(({id, lat, lon, revision}) => ({id, lat, lon, revision}));
}

export function reconcilePlaces(places, markers, revision = () => randomHex(16)) {
  const byId = new Map(markers.map(row => [row[0], row]));
  return places.flatMap(place => {
    const marker = byId.get(place.id);
    if (!marker) return [];
    const [, name, lat, lon] = marker;
    if (!Number.isFinite(lat) || !Number.isFinite(lon) || Math.abs(lat) > 90 || Math.abs(lon) > 180) return [];
    if (lat === place.lat && lon === place.lon && name === place.name) return [place];
    return [{...place, name, lat, lon,
      revision: lat === place.lat && lon === place.lon ? place.revision : revision()}];
  });
}

function state() {
  try { return JSON.parse(localStorage.getItem(localKey)) ?? null; } catch { return null; }
}

let hasPlaces = typeof document !== 'undefined' && Boolean(state()?.places?.length);

function permission() {
  return globalThis.Notification?.permission;
}

async function request(path, init = {}) {
  return fetch(API + path, {cache: 'no-store', credentials: 'same-origin', signal: AbortSignal.timeout(8000), ...init});
}

async function persist(current) {
  const cache = await caches.open(localKey);
  await cache.put(API + 'local-state', Response.json(current.places.map(({id, revision, showName, name}) =>
    ({id, revision, nickname: showName ? localName(name) : ''}))));
  localStorage.setItem(localKey, JSON.stringify(current));
  hasPlaces = current.places.length > 0;
}

async function closeOldNotifications(registration, placeId) {
  try {
    for (const item of await registration?.getNotifications?.() ?? []) {
      if (item.data?.hookechoPush && item.data?.places?.includes(placeId)) item.close();
    }
  } catch { /* Already dismissed or permission has been revoked. */ }
}

let pending = Promise.resolve();
function serialize(task) {
  const run = () => navigator.locks?.request(localKey, task) ?? task();
  const result = pending.then(run);
  pending = result.catch(() => {});
  return result;
}

async function sync(registration, subscription) {
  let current = state();
  if (!current) return;
  if (current.places.length && permission() === 'granted') {
    subscription ??= await registration?.pushManager?.getSubscription();
  }
  if (current.places.length && (permission() !== 'granted' || !subscription)) {
    current = {...current, places: [], syncedAt: 0};
    await persist(current);
  }
  const removing = !current.places.length;
  if (removing) {
    try { await (await registration?.pushManager?.getSubscription())?.unsubscribe(); }
    catch { /* The local display preference still takes effect offline. */ }
  } else if (current.syncedAt > Date.now() - day) {
    return;
  }
  const body = removing ? {owner: current.owner} : {
    owner: current.owner, subscription: subscription.toJSON(), places: serverPlaces(current.places),
  };
  const response = await request('subscription', {
    method: removing ? 'DELETE' : 'PUT',
    headers: {'content-type': 'application/json'},
    body: JSON.stringify(body),
  });
  if (!response.ok) {
    const message = (await response.json().catch(() => ({}))).error;
    throw new Error(message ?? 'Notification service is unavailable');
  }
  if (removing) localStorage.removeItem(localKey);
  else localStorage.setItem(localKey, JSON.stringify({...current, syncedAt: Date.now()}));
}

if (typeof document !== 'undefined') {
  const dialog = document.getElementById('place-push');
  const status = document.getElementById('place-push-status');
  const enable = document.getElementById('place-push-enable');
  const disable = document.getElementById('place-push-disable');
  const checkbox = document.getElementById('place-push-nickname');
  const example = document.getElementById('place-push-example-title');
  const name = document.getElementById('place-push-name');
  let marker, registration, subscription, vapidKey, timer, openVersion = 0;
  let watchedMarkers;

  function supported() {
    return globalThis.isSecureContext && 'serviceWorker' in navigator && 'Notification' in globalThis && 'PushManager' in globalThis;
  }

  const refresh = () => {
    if (!state()) return;
    serialize(async () => {
      let ready;
      if (supported()) ready = await navigator.serviceWorker.getRegistration();
      if (ready || permission() === 'denied') await sync(ready);
    }).catch(() => {});
  };
  addEventListener('online', refresh);
  addEventListener('focus', refresh);
  addEventListener('storage', event => {
    if (!event.key || event.key === localKey) hasPlaces = Boolean(state()?.places?.length);
  });
  navigator.serviceWorker?.addEventListener('controllerchange', refresh);
  navigator.permissions?.query({name: 'notifications'}).then(result => result.addEventListener('change', refresh)).catch(() => {});
  refresh();

  globalThis.hookechoHasPlacePush = () => hasPlaces;
  globalThis.hookechoSyncPlacePush = raw => {
    if (raw === watchedMarkers) return;
    watchedMarkers = raw;
    if (!state()?.places.length) return;
    serialize(async () => {
      const current = state();
      if (!current?.places.length) return;
      const places = reconcilePlaces(current.places, JSON.parse(raw));
      if (places.length === current.places.length && places.every((place, i) => place === current.places[i])) return;
      const changed = JSON.stringify(serverPlaces(places)) !== JSON.stringify(serverPlaces(current.places));
      await persist({...current, places, syncedAt: changed ? 0 : current.syncedAt});
      for (const previous of current.places) {
        if (!places.some(place => place === previous)) await closeOldNotifications(await navigator.serviceWorker.getRegistration(), previous.id);
      }
      if (changed) {
        clearTimeout(timer);
        timer = setTimeout(refresh, 500);
      }
    }).catch(() => {
      // A failed cache/storage write must not suppress a retry of this snapshot.
      if (watchedMarkers === raw) watchedMarkers = undefined;
    });
  };

  globalThis.hookechoPlacePush = async (id, placeName, lat, lon) => {
    const version = ++openVersion;
    marker = {id, name: placeName, lat, lon};
    const current = state();
    const existing = current?.places.find(place => place.id === id);
    checkbox.checked = existing?.showName ?? false;
    example.textContent = preview(placeName, checkbox.checked);
    name.textContent = localName(placeName) || 'Saved place';
    disable.hidden = !existing;
    disable.disabled = false;
    enable.textContent = existing ? 'Save notification preference' : 'Enable notifications';
    enable.disabled = true;
    vapidKey = null;
    if (!dialog.open) dialog.showModal();
    if (!supported()) {
      status.textContent = /iPhone|iPad|iPod/.test(navigator.userAgent) ||
          (navigator.platform === 'MacIntel' && navigator.maxTouchPoints > 1)
        ? 'Add HookEcho to your Home Screen, then open it there to enable alerts.'
        : 'This browser or connection does not support closed-tab notifications.';
      return;
    }
    if (permission() === 'denied') {
      status.textContent = 'Notifications are blocked. Change your browser or device settings to enable them.';
      return;
    }
    status.textContent = 'Checking notification availability…';
    try {
      const [config, ready] = await Promise.all([request('config'), navigator.serviceWorker.getRegistration()]);
      const publicKey = config.ok && config.headers.get('content-type')?.includes('application/json') &&
        (await config.json()).publicKey;
      if (!publicKey) throw new Error('Closed-tab notifications are unavailable on this site.');
      if (!ready?.active) throw new Error('Notifications are getting ready. Reopen this dialog after the app finishes installing.');
      const activeSubscription = await ready.pushManager.getSubscription();
      if (version !== openVersion) return;
      registration = ready;
      subscription = activeSubscription;
      vapidKey = Uint8Array.from(atob(publicKey.replaceAll('-', '+').replaceAll('_', '/')), bit => bit.charCodeAt(0));
      enable.disabled = false;
      status.textContent = existing && activeSubscription
        ? (current.syncedAt ? 'Notifications are enabled for this place.' : 'Notification changes are waiting to sync.')
        : '';
    } catch (error) {
      if (version === openVersion) status.textContent = error.message;
    }
  };

  dialog.addEventListener('close', () => { openVersion++; });
  checkbox.addEventListener('change', () => {
    example.textContent = preview(marker.name, checkbox.checked);
  });
  enable.addEventListener('click', async () => {
    if (enable.disabled) return;
    const selected = {...marker, showName: checkbox.checked};
    const version = openVersion;
    const ready = registration;
    enable.disabled = true;
    disable.disabled = true;
    status.textContent = 'Enabling notifications…';
    try {
      // Safari must be asked directly from the button gesture, before any asynchronous work.
      const active = subscription ?? await ready.pushManager.subscribe({userVisibleOnly: true, applicationServerKey: vapidKey});
      await serialize(async () => {
        const current = state() ?? {owner: randomHex(32), places: []};
        const old = current.places.find(place => place.id === selected.id);
        if (!old && current.places.length >= 20) throw new Error('Turn off notifications for a place before adding another.');
        const revision = old && old.lat === selected.lat && old.lon === selected.lon ? old.revision : randomHex(16);
        const places = [...current.places.filter(place => place.id !== selected.id), {...selected, revision}];
        await persist({...current, places, syncedAt: 0});
        if (old && (old.showName !== selected.showName || old.name !== selected.name || old.revision !== revision)) {
          await closeOldNotifications(ready, selected.id);
        }
        await sync(ready, active);
        // Permission may have changed while the browser was subscribing. In that
        // case sync removes the preference even when the server request succeeds.
        if (permission() !== 'granted' || !state()?.places.some(place => place.id === selected.id)) {
          throw new Error('The notification preference was not saved.');
        }
      });
      if (version !== openVersion) return;
      subscription = active;
      disable.hidden = false;
      enable.textContent = 'Save notification preference';
      status.textContent = 'Notifications are enabled for this place.';
    } catch (error) {
      if (version !== openVersion) return;
      disable.hidden = !state()?.places.some(place => place.id === selected.id);
      status.textContent = permission() !== 'granted' ? 'Notifications are off. Allow them to enable alerts for this place.'
        : error.message + (disable.hidden ? '' : ' Changes will retry when you reopen HookEcho or reconnect.');
    } finally {
      if (version === openVersion) {
        enable.disabled = permission() === 'denied';
        disable.disabled = false;
      }
    }
  });

  disable.addEventListener('click', async () => {
    const {id} = marker;
    const version = openVersion;
    enable.disabled = true;
    disable.disabled = true;
    try {
      await serialize(async () => {
        const current = state();
        if (!current) return;
        await persist({...current, places: current.places.filter(place => place.id !== id), syncedAt: 0});
        const ready = await navigator.serviceWorker.getRegistration();
        await closeOldNotifications(ready, id);
        await sync(ready);
      });
      if (version === openVersion) void globalThis.hookechoPlacePush(marker.id, marker.name, marker.lat, marker.lon);
    } catch {
      if (version === openVersion) {
        const removed = !state()?.places.some(place => place.id === id);
        disable.hidden = removed;
        enable.disabled = !vapidKey || permission() === 'denied';
        status.textContent = removed
          ? 'Notifications are off for this place on this device. Server removal will retry when HookEcho reconnects.'
          : 'Could not turn off notifications. Try again.';
      }
    } finally {
      if (version === openVersion) disable.disabled = false;
    }
  });
}
