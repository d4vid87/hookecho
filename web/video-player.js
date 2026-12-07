// HLS is loaded only when someone opens a live camera. The radar startup path stays unchanged.
// The pinned Apache-2.0 hls.js distribution and its license live in /vendor/.
let library;
let closeActive;
let activeCamera;
const stallAfterMs = 12000;

globalThis.__hookechoCameraHealth = (url) => {
  if (activeCamera?.url !== url) return { state: "unknown" };
  const { state, capturedAt, receivedAt } = activeCamera;
  const current = state === "live" && Date.now() - receivedAt >= stallAfterMs ? "stalled" : state;
  return { state: current, capturedAt, receivedAt };
};

function loadHls() {
  if (globalThis.Hls) return Promise.resolve(globalThis.Hls);
  if (!library) {
    library = new Promise((resolve, reject) => {
      const script = document.createElement("script");
      script.src = "/vendor/hls-1.7.3.min.js";
      script.onload = () => globalThis.Hls ? resolve(globalThis.Hls) : reject(new Error("HLS player did not initialize"));
      script.onerror = () => reject(new Error("Could not load HLS player"));
      document.head.append(script);
    }).catch((error) => {
      library = undefined;
      throw error;
    });
  }
  return library;
}

function make(tag, className, text) {
  const element = document.createElement(tag);
  element.className = className;
  if (text !== undefined) element.textContent = text;
  return element;
}

function ensureStyle() {
  if (document.getElementById("hookecho-video-style")) return;
  const style = document.createElement("style");
  style.id = "hookecho-video-style";
  style.textContent = `
    .hookecho-video-shade { position: fixed; inset: 0; z-index: 30; display: grid;
      place-items: center; padding: 16px; background: #030b16c9; }
    .hookecho-video-card { width: min(720px, 100%); max-height: min(90vh, 820px);
      overflow: auto; box-sizing: border-box; padding: 16px; border: 1px solid #37668b;
      border-radius: 14px; background: #10283d; color: #eaf5ff;
      box-shadow: 0 20px 60px #000b; font: 14px system-ui, sans-serif; }
    .hookecho-video-head { display: flex; align-items: center; justify-content: space-between;
      gap: 12px; margin-bottom: 12px; }
    .hookecho-video-head strong { font-size: 17px; }
    .hookecho-video-card button, .hookecho-video-card a { min-height: 40px; padding: 8px 12px;
      box-sizing: border-box; border: 1px solid #4b82ab; border-radius: 8px;
      background: #19466a; color: #eaf5ff; font: inherit; text-decoration: none; cursor: pointer; }
    .hookecho-video-card button:hover, .hookecho-video-card a:hover { background: #21608f; }
    .hookecho-video-card video { display: block; width: 100%; max-height: 60vh;
      aspect-ratio: 4 / 3; background: #050b12; border-radius: 8px; }
    .hookecho-video-status { margin: 10px 0; min-height: 20px; color: #bdd4e5; }
    .hookecho-video-foot { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
    .hookecho-video-foot span { color: #bdd4e5; font-size: 12px; }
  `;
  document.head.append(style);
}

async function showHls(title, url) {
  closeActive?.();
  ensureStyle();
  const shade = make("div", "hookecho-video-shade");
  shade.setAttribute("role", "dialog");
  shade.setAttribute("aria-modal", "true");
  shade.setAttribute("aria-label", `${title} camera`);
  const card = make("div", "hookecho-video-card");
  const head = make("div", "hookecho-video-head");
  const heading = make("strong", "", title);
  head.append(heading);
  const closeButton = make("button", "", "Close ×");
  closeButton.type = "button";
  head.append(closeButton);
  const video = make("video", "");
  video.controls = true;
  video.autoplay = true;
  video.muted = true;
  video.playsInline = true;
  const status = make("p", "hookecho-video-status", "Connecting to camera…");
  status.setAttribute("role", "status");
  const foot = make("div", "hookecho-video-foot");
  const source = make("a", "", "Open source stream");
  source.href = url;
  source.target = "_blank";
  source.rel = "noopener noreferrer";
  foot.append(source, make("span", "", "Public fixed camera · video availability depends on the provider"));
  card.append(head, video, status, foot);
  shade.append(card);
  document.body.append(shade);
  let hls;
  let closed = false;
  let frameCallback;
  let lastProgress = performance.now();
  let priorTime = -1;
  let permanentlyFailed = false;
  const health = { url, state: "connecting", capturedAt: null, receivedAt: null };
  activeCamera = health;
  const update = (state, message) => {
    health.state = state;
    heading.textContent = state === "live" ? `${title} · Live` : title;
    status.textContent = message;
  };
  const lastFrameText = () => health.capturedAt
    ? ` Last capture ${new Date(health.capturedAt).toISOString()}.`
    : health.receivedAt ? ` Last frame received ${new Date(health.receivedAt).toISOString()}.` : "";
  const fail = (message) => {
    permanentlyFailed = true;
    update("stalled", `${message}${lastFrameText()}`);
  };
  const frame = () => {
    if (closed || permanentlyFailed) return;
    if (video.currentTime !== priorTime && video.readyState >= 2) {
      priorTime = video.currentTime;
      lastProgress = performance.now();
      health.receivedAt = Date.now();
      const playingDate = hls?.playingDate;
      health.capturedAt = playingDate instanceof Date && Number.isFinite(playingDate.getTime())
        ? playingDate.getTime() : null;
      if (!video.paused && health.state !== "live") update("live", "Receiving video");
    }
  };
  const nextFrame = () => {
    frame();
    if (!closed) frameCallback = video.requestVideoFrameCallback(nextFrame);
  };
  if (typeof video.requestVideoFrameCallback === "function") {
    frameCallback = video.requestVideoFrameCallback(nextFrame);
  } else {
    video.addEventListener("timeupdate", frame);
  }
  video.addEventListener("pause", () => {
    if (health.state === "live" && !permanentlyFailed) update("unknown", `Playback paused.${lastFrameText()}`);
  });
  video.addEventListener("playing", () => { lastProgress = performance.now(); });
  video.addEventListener("error", () => { if (!closed) fail("Stream unavailable."); });
  const stallTimer = setInterval(() => {
    if (permanentlyFailed || health.state === "stalled") return;
    if (performance.now() - lastProgress >= stallAfterMs && (health.state === "connecting" || !video.paused)) {
      update("stalled", `Camera signal stalled.${lastFrameText()}`);
    }
  }, 1000);
  const onKey = (event) => { if (event.key === "Escape") close(); };
  function close() {
    if (closed) return;
    closed = true;
    clearInterval(stallTimer);
    if (frameCallback != null) video.cancelVideoFrameCallback(frameCallback);
    hls?.destroy();
    video.pause();
    video.removeAttribute("src");
    video.load();
    shade.remove();
    document.removeEventListener("keydown", onKey, true);
    if (closeActive === close) closeActive = undefined;
    if (activeCamera === health) activeCamera = undefined;
  }
  closeActive = close;
  closeButton.addEventListener("click", close);
  shade.addEventListener("click", (event) => { if (event.target === shade) close(); });
  document.addEventListener("keydown", onKey, true);
  closeButton.focus();

  try {
    const Hls = await loadHls();
    if (closed) return;
    if (Hls.isSupported()) {
      hls = new Hls({ enableWorker: true, lowLatencyMode: true, backBufferLength: 30 });
      hls.on(Hls.Events.MANIFEST_PARSED, () => {
        video.play().catch(() => { if (!closed && !permanentlyFailed) update("unknown", "Press Play to start video"); });
      });
      hls.on(Hls.Events.ERROR, (_event, data) => {
        if (data.fatal && !closed) fail("Stream unavailable.");
      });
      hls.loadSource(url);
      hls.attachMedia(video);
    } else if (video.canPlayType("application/vnd.apple.mpegurl")) {
      video.src = url;
      video.play().catch(() => { if (!closed && !permanentlyFailed) update("unknown", "Press Play to start video"); });
    } else {
      fail("This browser cannot play HLS video. Open the source stream in a compatible player.");
    }
  } catch {
    if (!closed) fail("Stream unavailable.");
  }
}

globalThis.__hookechoPlayHls = (title, url) => {
  void showHls(title, url);
  return true;
};
