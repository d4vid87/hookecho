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
    .hookecho-video-shade { position:fixed; z-index:30; top:max(88px,env(safe-area-inset-top));
      right:12px; width:min(364px,calc(100vw - 24px)); }
    .hookecho-video-shade.left { right:auto; left:12px; }
    .hookecho-video-shade.large { width:min(720px,calc(100vw - 24px)); }
    .hookecho-video-shade.docked { top:calc(88px + env(safe-area-inset-top,0px)); width:248px; }
    .hookecho-video-shade.docked .hookecho-video-card { padding:6px; }
    @media(max-width:799px){
      .hookecho-video-shade.docked { right:auto; left:12px; width:min(248px,calc(100vw - 148px)); }
    }
    .hookecho-video-shade.docked .hookecho-video-head { margin:0; }
    .hookecho-video-shade.docked .hookecho-video-card > :not(.hookecho-video-head) { display:none; }
    .hookecho-video-card { max-height:calc(100dvh - 170px); overflow:auto; box-sizing:border-box;
      padding:10px; border:1px solid #3c536c; border-radius:14px; background:#0e1927; color:#f1f6ff;
      box-shadow:0 10px 36px #0008; font:13px system-ui,sans-serif; }
    .hookecho-video-head,.hookecho-video-foot { display:flex; align-items:center; gap:6px; }
    .hookecho-video-head { margin-bottom:8px; }
    .hookecho-video-head strong { font-size:15px; flex:1; padding-left:4px; overflow:hidden;
      text-overflow:ellipsis; white-space:nowrap; }
    .hookecho-video-card button,.hookecho-video-card a { min-height:35px; min-width:36px; padding:7px 9px;
      box-sizing:border-box; border:1px solid #32475d; border-radius:8px; background:#162638;
      color:#c7e3ff; font:inherit; text-decoration:none; cursor:pointer; }
    .hookecho-video-head button { font-size:18px; line-height:1; }
    .hookecho-video-card :is(button,a):hover { background:#264d75; }
    .hookecho-video-card video,.hookecho-video-card iframe { display:block; width:100%; max-height:55vh;
      aspect-ratio:16 / 9; background:#050b12; border:0; border-radius:8px; }
    .hookecho-video-status { margin:8px 3px; color:#afc3d9; }
    .hookecho-video-foot { flex-wrap:wrap; }
    @media(max-height:480px){.hookecho-video-shade{top:8px}
      .hookecho-video-card{max-height:calc(100dvh - 78px)}}
  `;
  document.head.append(style);
}

async function showHls(title, url, youtube) {
  closeActive?.();
  ensureStyle();
  const shade = make("div", "hookecho-video-shade");
  shade.setAttribute("role", "dialog");
  shade.setAttribute("aria-modal", "false");
  shade.setAttribute("aria-label", `${title} camera`);
  const card = make("div", "hookecho-video-card");
  const head = make("div", "hookecho-video-head");
  const heading = make("strong", "", title);
  head.append(heading);
  heading.title = title;
  function action(parent, icon, label, callback) {
    const button = make("button", "", icon);
    button.type = "button";
    button.title = label;
    button.setAttribute("aria-label", label);
    button.addEventListener("click", callback);
    parent.append(button);
    return button;
  }
  const dock = (on) => {
    shade.classList.toggle("docked", on);
    minimize.textContent = on ? "▢" : "−";
    minimize.title = on ? "Restore camera" : "Minimize camera";
    minimize.setAttribute("aria-label", minimize.title);
    move.hidden = size.hidden = on;
  };
  const move = action(head, "⇆", "Move camera to other side", () => shade.classList.toggle("left"));
  const minimize = action(head, "−", "Minimize camera", () => dock(!shade.classList.contains("docked")));
  const size = action(head, "⤢", "Expand camera", () => {
    const large = shade.classList.toggle("large");
    size.textContent = large ? "⤡" : "⤢";
    size.title = large ? "Shrink camera" : "Expand camera";
    size.setAttribute("aria-label", size.title);
  });
  const closeButton = action(head, "×", "Close camera", close);
  globalThis.__hookechoDockVideo = () => {
    if (window.innerWidth < 800) dock(true);
    else {
      shade.classList.add("left");
      if (shade.classList.contains("large")) size.click();
    }
  };
  const video = make("video", "");
  video.controls = true;
  video.autoplay = true;
  video.muted = true;
  video.playsInline = true;
  const status = make("p", "hookecho-video-status", "Connecting to camera…");
  status.setAttribute("role", "status");
  const foot = make("div", "hookecho-video-foot");
  const source = make("a", "", youtube ? "Open on YouTube ↗" : "Open source stream ↗");
  source.href = url;
  source.target = "_blank";
  source.rel = "noopener noreferrer";
  foot.append(source);
  if (!youtube && document.pictureInPictureEnabled && video.requestPictureInPicture) {
    action(foot, "Picture in picture", "Picture in picture", async () => {
      try {
        if (document.pictureInPictureElement === video) await document.exitPictureInPicture();
        else await video.requestPictureInPicture();
      } catch { status.textContent = "Play the video first or use the floating view."; }
    });
  }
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
    if (youtube || permanentlyFailed || health.state === "stalled") return;
    if (health.state === "live" && health.capturedAt) {
      const age = Math.floor((Date.now() - health.capturedAt) / 60000);
      status.textContent = age >= 2 ? `Delayed · Captured ${age} min ago` : "Receiving video";
    }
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
    if (closeActive === close) {
      closeActive = undefined;
      globalThis.__hookechoDockVideo = undefined;
    }
    if (activeCamera === health) activeCamera = undefined;
  }
  closeActive = close;
  shade.addEventListener("click", (event) => { if (event.target === shade) close(); });
  document.addEventListener("keydown", onKey, true);
  closeButton.focus();

  if (youtube) {
    const frame = make("iframe", "");
    frame.title = title;
    frame.allow = "fullscreen; picture-in-picture";
    frame.referrerPolicy = "strict-origin-when-cross-origin";
    frame.src = "https://www.youtube-nocookie.com/embed/" + youtube + "?playsinline=1";
    video.replaceWith(frame);
    update("unknown", "YouTube · Check the player for live status");
    return;
  }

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
  let parsed;
  try { parsed = new URL(url); } catch { return false; }
  if (!["https:", "http:"].includes(parsed.protocol) || parsed.username || parsed.password) return false;
  const youtube = /^https:\/\/www\.youtube\.com\/watch\?v=([a-zA-Z0-9_-]{11})$/.exec(url)?.[1];
  if (!youtube && !/\.m3u8$/i.test(parsed.pathname)) return false;
  void showHls(title, url, youtube);
  return true;
};

globalThis.__hookechoCloseVideo = () => closeActive?.();
