// Inlined into both viewers by build.sh, before either radar engine loads.
// SamsungBrowser and Tizen by themselves also match phones and TVs.
window.hookechoFamilyHub = /\bFamily[ _-]*Hub\b/i.test(navigator.userAgent);

function keepFamilyHubAwake() {
  if (!window.hookechoFamilyHub || window.top !== window || !navigator.wakeLock) return;
  let lock;
  let pending = false;
  async function requestScreen() {
    if (document.visibilityState !== "visible" || lock || pending) return;
    pending = true;
    try {
      const granted = await navigator.wakeLock.request("screen");
      lock = granted;
      granted.addEventListener("release", () => {
        if (lock === granted) lock = null;
      });
    } catch (error) {
      console.warn("Family Hub screen wake lock was denied", error);
    } finally {
      pending = false;
    }
  }
  document.addEventListener("visibilitychange", requestScreen);
  requestScreen();
}
