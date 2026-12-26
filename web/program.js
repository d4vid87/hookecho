"use strict";

const status = document.getElementById("status");
let onAir, staged, lastState, fetching;
let hlsLibrary;
let appOrigin = "https://app.hookecho.io";

function discard(scene) {
  scene?.node.remove();
  scene?.camera?.close();
  scene?.forecast?.remove();
}

function prepare(snapshot) {
  const node = document.createElement("iframe");
  node.title = "HookEcho radar program";
  node.allow = "autoplay";
  node.referrerPolicy = "no-referrer";
  const url = new URL(appOrigin);
  url.searchParams.set("embed", "");
  url.searchParams.set("obs-output", String(snapshot.revision));
  url.hash = `scene=${snapshot.scene}`;
  node.src = url.href.replace(/([?&])embed=(?=&|#)/, "$1embed");
  document.body.append(node);
  const forecast = snapshot.forecast && document.createElement("aside");
  if (forecast) {
    const heading = document.createElement("strong");
    heading.textContent = snapshot.forecast[0] || "Forecast briefing";
    forecast.append(heading, document.createTextNode(snapshot.forecast[1]));
    forecast.hidden = true;
    document.body.append(forecast);
  }
  const camera = snapshot.camera && prepareCamera(snapshot.camera);
  return {node, snapshot, ready: false, acknowledged: false, forecast, camera};
}

function liveGraphic(state) {
  const card = document.getElementById("outlook");
  const current = state?.current?.revision === onAir?.snapshot.revision;
  const data = current && state?.outlook;
  card.hidden = !data;
  if (onAir?.forecast) onAir.forecast.hidden = Boolean(data);
  if (data && card.dataset.value !== JSON.stringify(data)) {
    card.dataset.value = JSON.stringify(data);
    const heading = document.createElement("strong");
    heading.textContent = data[0];
    card.replaceChildren(heading, document.createTextNode(data[1]));
  }
}

function updateOutput() {
  if (ready(staged) && staged.snapshot.revision === lastState?.current?.revision) {
    discard(onAir);
    onAir = staged;
    staged = undefined;
    onAir.node.classList.add("on-air");
    status.hidden = true;
    if (onAir.forecast) onAir.forecast.hidden = false;
    onAir.camera?.show();
  }
  liveGraphic(lastState);
}

window.addEventListener("message", event => {
  if (event.origin !== new URL(appOrigin).origin || event.source !== staged?.node.contentWindow) return;
  if (event.data?.hookechoProgramReady !== String(staged.snapshot.revision)) return;
  staged.ready = true;
  updateOutput();
});

function ready(source) {
  return source?.ready && (!source.camera || source.camera.ready());
}

function prepareCamera(source) {
  const panel = document.createElement("figure");
  panel.className = "camera";
  panel.hidden = true;
  const video = document.createElement("video");
  video.muted = true;
  video.autoplay = true;
  video.playsInline = true;
  const credit = document.createElement("figcaption");
  panel.append(video, credit);
  document.body.append(panel);
  const started = performance.now();
  let shown = false, last = 0, lastMedia = -1, hls, closed = false, capturedAt;
  function refresh() {
    if (closed) return;
    const now = performance.now();
    if (!video.paused && video.readyState >= 2 && video.currentTime !== lastMedia) {
      last = now;
      lastMedia = video.currentTime;
      const date = hls?.playingDate;
      if (date && Number.isFinite(date.getTime())) capturedAt = date.toISOString();
    }
    const advancing = last > 0 && now - last < 12000;
    video.hidden = !advancing;
    const timing = capturedAt ? ` · Captured ${capturedAt.replace("T", " ").replace("Z", " UTC")}`
      : " · Capture time unavailable";
    credit.textContent = `${source.credit} · ${advancing ? "Camera" : "Camera unavailable"}${timing}`;
    panel.hidden = !shown;
  }
  const timer = setInterval(refresh, 500);
  const attach = async () => {
    if (!new URL(source.url).pathname.endsWith(".m3u8") || video.canPlayType("application/vnd.apple.mpegurl")) {
      video.src = source.url;
      return;
    }
    hlsLibrary ||= new Promise(resolve => {
      const script = document.createElement("script");
      script.src = new URL("/vendor/hls-1.7.3.min.js", appOrigin).href;
      script.onload = () => resolve(globalThis.Hls);
      script.onerror = () => resolve(undefined);
      document.head.append(script);
    });
    const Hls = await hlsLibrary;
    if (!closed && Hls?.isSupported()) {
      hls = new Hls({enableWorker: true, backBufferLength: 6});
      hls.loadSource(source.url);
      hls.attachMedia(video);
    }
  };
  attach().catch(() => {});
  return {
    ready: () => last > 0 || performance.now() - started > 12000,
    show() { shown = true; refresh(); },
    close() {
      closed = true;
      clearInterval(timer);
      hls?.destroy();
      video.removeAttribute("src");
      video.load();
      panel.remove();
    },
  };
}

async function poll() {
  if (fetching) return;
  fetching = true;
  try {
    const response = await fetch("/program-state.json", {cache: "no-store"});
    if (!response.ok) throw new Error("Program feed unavailable");
    lastState = await response.json();
    const bulletin = document.getElementById("bulletin");
    bulletin.hidden = !lastState.banner;
    bulletin.textContent = lastState.banner || "";
    appOrigin = lastState.app_origin || appOrigin;
    const {current, pending} = lastState;
    const next = current && current.revision !== onAir?.snapshot.revision ? current : pending;
    if (next && (staged?.snapshot.revision !== next.revision
      || next.nonce && staged?.snapshot.nonce !== next.nonce)) {
      discard(staged);
      staged = prepare(next);
    } else if (!next) {
      discard(staged);
      staged = undefined;
    }
    if (pending && ready(staged) && !staged.acknowledged && staged.snapshot.revision === pending.revision) {
      const candidate = staged;
      const ack = await fetch("/program-ready", {
        method: "POST", headers: {"X-HookEcho-Ready": pending.nonce}, body: String(pending.revision),
      });
      if (ack.ok) candidate.acknowledged = true;
    }
    updateOutput();
  } catch {
    document.getElementById("bulletin").hidden = true;
    liveGraphic(null);
    // The last frame remains active while the program service reconnects.
  } finally {
    fetching = false;
  }
}

poll();
setInterval(poll, 750);
