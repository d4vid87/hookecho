// Shared by the main site and both viewers. Tizen and SamsungBrowser alone also
// match TVs and phones. A bookmark can opt in on firmware with a generic UA.
const hubProfile = new URLSearchParams(location.search).get("hub");
window.hookechoRF27 = hubProfile === "rf27" || /\bRF27CG5900SR(?:AA)?\b/i.test(navigator.userAgent);
window.hookechoFamilyHub = window.hookechoRF27 || hubProfile === "1"
  || /\bFamily[ _-]*Hub\b|\bRF90F29EECR(?:AA)?\b/i.test(navigator.userAgent);

(function keepFamilyHubAwake() {
  // The visible top-level page owns the lock, including when it hosts the radar iframe.
  if (!window.hookechoFamilyHub || window.top !== window) return;
  const state = document.documentElement.dataset;
  let lock = null;
  let pending = false;
  let suspended = false;
  let timer;
  let retryMs = 1000;
  let notice;

  function visible() {
    return !suspended && document.visibilityState === "visible";
  }

  // Surface a firmware limitation once without putting a permanent control over the map.
  function showNotice() {
    if (!document.body) {
      document.addEventListener("DOMContentLoaded", showNotice, { once: true });
      return;
    }
    if (notice || !visible() || lock) return;
    notice = document.createElement("div");
    notice.setAttribute("role", "status");
    notice.style.cssText = "position:fixed;z-index:10000;bottom:12%;left:50%;transform:translateX(-50%);width:max-content;max-width:80%;padding:12px 18px;border-radius:10px;background:#102436;color:white;font:16px/1.4 system-ui;pointer-events:none";
    notice.textContent = state.screenWake === "unsupported"
      ? "This browser cannot keep the screen awake. Check the fridge’s display timeout."
      : "Screen wake lock unavailable. Tap the radar to retry.";
    document.body.appendChild(notice);
    setTimeout(() => notice.remove(), 8000);
  }

  if (typeof navigator.wakeLock?.request !== "function") {
    state.screenWake = "unsupported";
    showNotice();
    return;
  }

  function retry() {
    if (!visible()) return;
    clearTimeout(timer);
    timer = setTimeout(requestScreen, retryMs);
    retryMs = Math.min(30000, retryMs * 2);
  }

  async function requestScreen() {
    if (!visible() || lock || pending) return;
    clearTimeout(timer);
    pending = true;
    state.screenWake = "requesting";
    try {
      const granted = await navigator.wakeLock.request("screen");
      if (!visible() || granted.released) {
        if (!granted.released) await granted.release();
        retry();
        return;
      }
      lock = granted;
      const since = performance.now();
      state.screenWake = "held";
      notice?.remove();
      granted.addEventListener("release", () => {
        if (lock !== granted) return;
        lock = null;
        state.screenWake = "released";
        if (performance.now() - since > 30000) retryMs = 1000;
        retry();
      }, { once: true });
    } catch {
      if (visible()) {
        state.screenWake = "denied";
        showNotice();
        retry();
      }
    } finally {
      pending = false;
    }
  }

  function pause() {
    clearTimeout(timer);
    const previous = lock;
    lock = null;
    state.screenWake = "paused";
    if (previous && !previous.released) previous.release().catch(() => {});
  }

  document.addEventListener("visibilitychange", () => visible() ? requestScreen() : pause());
  window.addEventListener("pagehide", () => { suspended = true; pause(); });
  window.addEventListener("pageshow", () => { suspended = false; requestScreen(); });
  window.addEventListener("focus", requestScreen);
  // Some builds only grant the request during a user gesture.
  window.addEventListener("pointerdown", requestScreen, true);
  window.addEventListener("keydown", requestScreen, true);
  requestScreen();
})();
