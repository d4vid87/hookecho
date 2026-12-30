import { useEffect, useRef, useState, type PointerEvent } from "react";
import { createPortal } from "react-dom";
import { Mic, X, Square, Download, Check, Undo2, AudioLines, ShieldCheck } from "lucide-react";
import type { RadarDock } from "./dock";
import css from "./voice.css";

const root = "/voice/tinyasr-0b8ad96c-v1/";
const cache = "voice-tinyasr-0b8ad96c";
// Version the worker and decoder independently of the cached 33.7 MiB pack.
const workerURL = root + "worker.js?v=7";
type Stage =
  | "closed"
  | "install"
  | "loading"
  | "ready"
  | "permission"
  | "waiting"
  | "listening"
  | "checking"
  | "applying"
  | "review"
  | "undo"
  | "done"
  | "error";
type Result = { id: number; state: Stage | "started"; label: string };
let sequence = 0;
// The same-origin Storm volume frame shares the map's spoken alerts.
const speaking = () =>
  !!((window.frameElement ? window.parent : window) as Window & { __hookechoAmySpeaking?: boolean })
    .__hookechoAmySpeaking;

class Talk {
  constructor(readonly volume: boolean) {}
  command!: RadarDock;
  render!: () => void;
  stage: Stage = "closed";
  installed = false;
  enabled = false;
  label = "";
  text = "";
  level = 0;
  id = 0;
  worker?: Worker;
  stream?: MediaStream;
  audio?: AudioContext;
  port?: MessagePort;
  draining = false;
  samples?: Float32Array;
  count = 0;
  stopTimer = 0;
  idle = 0;
  press?: number | "M";
  pressedAt = 0;

  show(stage: Stage, label = "") {
    clearTimeout(this.stopTimer);
    clearTimeout(this.idle);
    this.stage = stage;
    this.label = label;
    if (stage === "undo" || stage === "done" || stage === "review")
      this.stopTimer = window.setTimeout(
        () => this.close(),
        stage === "review" ? 20000 : stage === "undo" ? 6000 : 2000,
      );
    if (this.worker && ["closed", "ready", "error", "done"].includes(stage))
      this.idle = window.setTimeout(() => {
        this.unload();
        if (this.stage !== "closed") this.close();
        else this.render();
      }, 90000);
    this.render();
  }
  unload() {
    this.worker?.terminate();
    this.worker = undefined;
    clearTimeout(this.idle);
  }
  stop() {
    this.draining = false;
    this.port?.close();
    this.port = undefined;
    this.stream?.getTracks().forEach((track) => track.stop());
    this.stream = undefined;
    void this.audio?.close().catch(() => {});
    this.audio = undefined;
    this.level = 0;
    this.press = undefined;
  }
  close() {
    if (this.stage === "loading" || this.stage === "checking") this.unload();
    if (this.id) this.command("voice:cancel", this.id);
    this.id = 0;
    this.text = "";
    this.samples = undefined;
    this.stop();
    this.show("closed");
  }
  fail(label: string) {
    this.stop();
    this.samples = undefined;
    if (this.id) this.command("voice:cancel", this.id);
    this.id = 0;
    this.show("error", label);
  }
  async open() {
    if (
      !window.isSecureContext ||
      !navigator.mediaDevices?.getUserMedia ||
      !window.AudioWorkletNode ||
      !window.caches
    )
      return this.fail("Use HTTPS or localhost in a browser with microphone access and local storage.");
    if (this.worker) return this.show("ready");
    this.show("loading", "Checking local storage…");
    try {
      this.installed =
        (await caches.has(cache)) &&
        !!(await (await caches.open(cache)).match(root + "silero_vad.onnx.gz.part-00"));
      if (this.stage !== "loading") return;
      if (!this.installed) {
        this.press = undefined;
        return this.show("install");
      }
      // Restore the browser's existing grant without prompting or opening a stream.
      if (!this.enabled) {
        const grant = await navigator.permissions
          ?.query({ name: "microphone" as PermissionName })
          .catch(() => undefined);
        if (this.stage !== "loading") return;
        this.enabled = grant?.state === "granted";
      }
      this.load(false);
    } catch {
      this.fail("Enable local storage for voice commands.");
    }
  }
  load(install: boolean) {
    this.unload();
    this.show("loading", install ? "Downloading English…" : "Starting TinyASR…");
    const failed = () => {
      this.unload();
      this.fail("Voice unavailable. Check your connection and browser support for WebAssembly.");
    };
    try {
      const worker = (this.worker = new Worker(workerURL, { type: "module" }));
      worker.onerror = () => {
        if (this.worker === worker) failed();
      };
      worker.onmessage = ({ data }) => {
        if (worker !== this.worker) return;
        if (data.state === "loading") {
          this.label = data.label;
          this.render();
          return;
        }
        if (data.state === "repair") {
          this.unload();
          this.installed = false;
          this.press = undefined;
          this.show("install", data.label);
          return;
        }
        if (data.state === "error") {
          this.unload();
          this.fail(data.label);
          return;
        }
        if (data.state === "ready") {
          this.installed = true;
          this.show("ready");
          // A cached pack can take a moment to wake up after idle.
          if (this.press !== undefined && this.enabled) void this.start(false);
          return;
        }
        if (!this.id || data.id !== this.id || this.stage !== "checking") return;
        this.text = data.text;
        if (data.key === "cancel") this.close();
        else if (!data.key)
          this.fail(
            this.text
              ? "No command matched. Try one of the examples."
              : "Couldn’t recognize a command. Try a longer phrase.",
          );
        else {
          // Give the canvas Places editor keyboard focus even after a mic button press.
          if (/^(places$|find:|(?:center|pin):$)/.test(data.key))
            document.getElementById("hookecho")?.focus({ preventScroll: true });
          this.command(`voice:heard:${data.key}`, this.id);
        }
      };
      worker.postMessage({ load: true, install });
      this.stopTimer = window.setTimeout(failed, 120000);
    } catch {
      failed();
    }
  }
  async remove() {
    this.close();
    this.unload();
    this.enabled = false;
    try {
      await caches.delete(cache);
      this.installed = false;
      this.show("done", "English voice pack removed");
    } catch {
      this.fail("Clear this site’s storage to remove the pack.");
    }
  }
  async start(permissionOnly: boolean) {
    if (!this.worker || !["ready", "closed"].includes(this.stage)) return;
    if (speaking()) return this.fail("Wait for the spoken alert to finish.");
    const id = (this.id = ++sequence);
    this.text = "";
    this.show(
      permissionOnly ? "permission" : "waiting",
      permissionOnly ? "Allow microphone access in your browser." : "Opening microphone…",
    );
    if (!permissionOnly) this.command("voice:begin", id);
    this.stopTimer = window.setTimeout(
      () => this.fail("Microphone request timed out. Try again."),
      30000,
    );
    try {
      if (!permissionOnly) {
        const audio = (this.audio = new AudioContext({ latencyHint: "interactive" }));
        await audio.resume();
        if (this.id !== id) return;
        await audio.audioWorklet.addModule(root + "capture.js?v=7");
        if (this.id !== id) return;
      }
      const stream = await navigator.mediaDevices.getUserMedia({
        // Gain ramp-up on a newly opened mic can obscure the Z in “zoom”.
        audio: { channelCount: 1, echoCancellation: true, noiseSuppression: true, autoGainControl: false },
        video: false,
      });
      if (this.id !== id) {
        stream.getTracks().forEach((t) => t.stop());
        return;
      }
      this.stream = stream;
      this.enabled = true;
      if (permissionOnly) {
        this.stop();
        this.id = 0;
        this.show("ready");
        return;
      }
      const audio = this.audio!;
      const sampleNode = new AudioWorkletNode(audio, "hookecho-ptt", {
        channelCount: 1,
        channelCountMode: "explicit",
      });
      this.samples = new Float32Array(80000);
      this.count = 0;
      stream.getAudioTracks()[0].onended = () => {
        if (id === this.id && this.stream) this.fail("Microphone disconnected.");
      };
      this.port = sampleNode.port;
      sampleNode.port.onmessage = ({ data }: { data: Float32Array | null }) => {
        if (id !== this.id || !this.samples || this.stage !== "listening") return;
        if (speaking()) return this.fail("Spoken alert interrupted recording. Try again.");
        if (data === null) return this.submit(id);
        this.samples.set(data, this.count);
        this.count += data.length;
        this.level = Math.min(1, Math.sqrt(data.reduce((sum, s) => sum + s * s, 0) / data.length) * 8);
        if (this.count === 80000) this.submit(id);
        else this.render();
      };
      audio.createMediaStreamSource(stream).connect(sampleNode).connect(audio.destination);
      this.show("listening");
      this.stopTimer = window.setTimeout(() => this.finish(), 5000);
    } catch (e) {
      if (this.id !== id) return;
      this.enabled = false;
      this.fail(
        e instanceof DOMException && e.name === "NotAllowedError"
          ? "Microphone blocked. Allow access in site settings or open this link in Chrome."
          : "No microphone available. Check your input device and browser permissions.",
      );
    }
  }
  finish() {
    if (
      this.press !== undefined &&
      (performance.now() - this.pressedAt < 230 || this.stage === "waiting")
    ) {
      // A tap opens instructions and the accessible start / stop alternative.
      this.close();
      this.show("ready");
      return;
    }
    if (this.stage !== "listening" || !this.samples) return;
    if (this.draining) return;
    this.draining = true;
    this.press = undefined;
    const id = this.id;
    clearTimeout(this.stopTimer);
    this.port?.postMessage("flush");
    // Release the hardware immediately. Keep the graph only long enough
    // to receive pending messages, even on a suspended AudioContext.
    this.stream?.getTracks().forEach((track) => track.stop());
    this.stream = undefined;
    this.stopTimer = window.setTimeout(() => this.submit(id), 250);
  }
  submit(id: number) {
    if (!id || id !== this.id || this.stage !== "listening" || !this.samples) return;
    const samples = this.samples.slice(0, this.count);
    this.samples = undefined;
    this.stop();
    if (samples.length < 2400) return this.fail("Hold the button while speaking, then release.");
    this.show("checking", "Recognizing on this device…");
    this.worker?.postMessage({ id: this.id, samples, volume: this.volume }, [samples.buffer]);
    this.stopTimer = window.setTimeout(() => {
      this.unload();
      this.fail("Recognition timed out. Try again.");
    }, 20000);
  }
  result = ({ detail: r }: CustomEvent<Result>) => {
    if (!this.id || this.id !== r.id || r.state === "started") return;
    if (r.state === "error") this.fail(r.label);
    else this.show(r.state, r.label);
  };
  // Start a new turn without waiting for the previous result to disappear.
  prepareHold() {
    if (["undo", "done", "error"].includes(this.stage)) this.close();
    return this.stage === "closed" || this.stage === "ready";
  }
  keyDown() {
    if (!this.prepareHold()) return;
    this.press = "M";
    this.pressedAt = performance.now();
    if (this.worker && this.enabled) void this.start(false);
    else void this.open();
  }
  keyUp() {
    if (this.press !== "M") return;
    if (this.stage === "waiting" || this.stage === "listening") this.finish();
    else this.press = undefined;
  }
  pressDown(e: PointerEvent<HTMLButtonElement>) {
    if (!e.isPrimary || e.button !== 0) return;
    if (this.stage === "waiting") {
      this.close();
      return;
    }
    if (this.stage === "listening") {
      this.finish();
      return;
    }
    if (!this.prepareHold()) return;
    // In a newly opened volume the pack may be cached but its worker is cold.
    // Only record if the same pointer is still held after the grant check.
    if (this.volume || (this.worker && this.enabled)) {
      e.currentTarget.setPointerCapture(e.pointerId);
      this.press = e.pointerId;
      this.pressedAt = performance.now();
    }
    if (this.worker && this.enabled) void this.start(false);
    else void this.open();
  }
}

export function Voice({
  command,
  floating = false,
  volume = false,
}: { command: RadarDock; floating?: boolean; volume?: boolean }) {
  const [talk] = useState(() => new Talk(volume));
  const [, refresh] = useState(0);
  const anchor = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLElement>(null);
  talk.command = command;
  talk.render = () => refresh((n) => n + 1);
  useEffect(() => {
    const cancel = () => {
      if (talk.stage !== "closed") talk.close();
    };
    const reset = () => {
      cancel();
      talk.unload();
      talk.render();
    };
    const blur = () => {
      if (talk.press !== undefined || (talk.stage !== "permission" && talk.stage !== "loading")) cancel();
    };
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape" && talk.stage !== "closed") {
        // A completed action's toast must not swallow Escape in the opened editor.
        if (!talk.volume && talk.stage === "done" && !panel.current?.contains(e.target as Node)) {
          cancel();
          return;
        }
        e.preventDefault();
        e.stopImmediatePropagation();
        cancel();
        anchor.current?.focus();
        return;
      }
      if (
        e.key.toLowerCase() !== "m" ||
        e.defaultPrevented ||
        e.isComposing ||
        e.ctrlKey ||
        e.metaKey ||
        e.altKey ||
        e.shiftKey ||
        document.hidden ||
        document.querySelector('dialog[open], [aria-modal="true"]') ||
        (e.target instanceof HTMLElement &&
          (e.target.isContentEditable || e.target.closest("input, textarea, select, [role=textbox]")))
      )
        return;
      e.preventDefault();
      e.stopImmediatePropagation();
      if (!e.repeat) talk.keyDown();
    };
    const release = (e: KeyboardEvent) => {
      if (e.key.toLowerCase() === "m" || e.code === "KeyM") talk.keyUp();
    };
    const outside = (e: Event) => {
      if (!panel.current?.contains(e.target as Node) && !anchor.current?.contains(e.target as Node))
        cancel();
    };
    const event = talk.result as EventListener;
    window.addEventListener("hookecho-voice", event);
    window.addEventListener("keydown", key, true);
    window.addEventListener("keyup", release, true);
    window.addEventListener("blur", blur);
    window.addEventListener("pagehide", reset);
    window.addEventListener("hookecho-voice-reset", reset);
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("visibilitychange", cancel);
    return () => {
      window.removeEventListener("hookecho-voice", event);
      window.removeEventListener("keydown", key, true);
      window.removeEventListener("keyup", release, true);
      window.removeEventListener("blur", blur);
      window.removeEventListener("pagehide", reset);
      window.removeEventListener("hookecho-voice-reset", reset);
      document.removeEventListener("pointerdown", outside, true);
      document.removeEventListener("visibilitychange", cancel);
      talk.close();
      talk.unload();
    };
  }, [talk]);
  const s = talk.stage;
  const busy = ["listening", "waiting"].includes(s);
  const compact = s === "undo" || s === "done";
  const enabled = talk.enabled && !!talk.worker;
  const hold = {
    onPointerDown: (e: PointerEvent<HTMLButtonElement>) => talk.pressDown(e),
    onPointerUp: (e: PointerEvent<HTMLButtonElement>) => {
      if (talk.press === e.pointerId) {
        if (talk.stage === "loading" || talk.stage === "ready") talk.press = undefined;
        else talk.finish();
      }
    },
    onPointerCancel: () => talk.close(),
    onLostPointerCapture: (e: PointerEvent<HTMLButtonElement>) => {
      if (talk.press === e.pointerId) talk.close();
    },
    onContextMenu: (e: PointerEvent<HTMLButtonElement>) => e.preventDefault(),
    onClick: (e: { detail: number }) => {
      if (!e.detail) {
        if (s === "waiting") talk.close();
        else if (busy) talk.finish();
        else if (!talk.prepareHold()) return;
        else if (!enabled) void talk.open();
        else void talk.start(false);
      }
    },
  };
  const right =
    s === "closed" ? 10 : window.innerWidth - (anchor.current?.getBoundingClientRect().right ?? 0);
  return (
    <>
      <style>{css}</style>
      <button
        className={"he-talk" + (floating ? " he-float" : "")}
        ref={anchor}
        {...hold}
        aria-label="Voice commands"
        aria-keyshortcuts="M"
        title={enabled ? "Hold M or the mic to talk · 5 seconds" : "Set up voice commands (M)"}
        aria-expanded={s !== "closed"}
        data-active={busy}
      >
        <Mic size={16} />
        <span>{enabled ? "Hold" : "Voice"} <kbd>M</kbd></span>
      </button>
      {s !== "closed" &&
        createPortal(
          <section
            className="he-speech"
            data-compact={compact}
            role="dialog"
            aria-label="Voice commands"
            ref={panel}
            style={{ right: Math.max(10, Math.min(window.innerWidth - 346, right)) }}
          >
            <div className="he-heading">
              {!compact && (
                <>
                  <AudioLines size={19} />
                  Voice commands
                </>
              )}
              <button aria-label="Close voice commands" onClick={() => talk.close()}>
                <X size={17} />
              </button>
            </div>
            <div role="status">
              {talk.text && <div className="he-heard">Heard “{talk.text}”</div>}
              {s === "install" && !talk.label && (
                <p>
                  Download English once for this browser. Say a product or view to switch immediately.
                </p>
              )}
              {s === "ready" && (
                <p>
                  {enabled
                    ? volume
                      ? "Hold M or the mic, say “velocity”, “top view” or “draw a slice” and release."
                      : "Hold M or the mic, say “velocity”, “dual view” or “3D” and release to switch."
                    : "Allow the microphone, then hold M or the mic for up to 5 seconds."}
                </p>
              )}
              {s === "listening" && (
                <>
                  <div className="he-record">
                    Listening ·{" "}
                    {talk.press === undefined ? "Tap Stop when finished" : "Release to finish"}
                  </div>
                  <div className="he-meter">
                    <i style={{ width: talk.level * 100 + "%" }} />
                  </div>
                </>
              )}
              {talk.label && <div className={"he-result " + s}>{talk.label}</div>}
            </div>
            <div className="he-actions">
              {s === "install" && (
                <button className="yes" onClick={() => talk.load(true)}>
                  <Download size={16} />
                  Download English · 33.7 MiB
                </button>
              )}
              {s === "ready" && !enabled && (
                <button className="yes" onClick={() => void talk.start(true)}>
                  <Mic size={16} />
                  Allow microphone
                </button>
              )}
              {(s === "ready" || busy) && enabled && (
                <button className="yes" {...hold}>
                  {busy ? <Square size={14} /> : <Mic size={16} />}
                  {busy ? "Stop" : "Hold to talk"}
                </button>
              )}
              {s === "ready" && enabled && (
                <button onClick={() => void talk.start(false)}>Tap to start</button>
              )}
              {s === "review" && (
                <button className="yes" onClick={() => talk.command("voice:apply", talk.id)}>
                  <Check size={16} />
                  Apply
                </button>
              )}
              {s === "undo" && (
                <button onClick={() => talk.command("voice:undo", talk.id)}>
                  <Undo2 size={15} />
                  Undo
                </button>
              )}
              {s === "error" && (
                <button
                  className="yes"
                  onClick={() => (talk.worker ? talk.show("ready") : void talk.open())}
                >
                  Try again
                </button>
              )}
              {["listening", "waiting", "review", "checking", "loading", "permission"].includes(s) && (
                <button onClick={() => talk.close()}>Cancel</button>
              )}
            </div>
            {["install", "ready", "error"].includes(s) && (
              <>
                <details>
                  <summary>What can I say?</summary>
                  {volume ? (
                    <>
                      <p>3D · Top view · Slice · Draw a slice</p>
                      <p>Show reflectivity, velocity, storm-relative velocity, correlation coefficient,
                        ZDR, KDP, spectrum width or rotation</p>
                      <p>First scan · Previous scan · Next scan · Latest scan · Play or pause a live loop</p>
                      <p>Peak · Zoom in · Zoom out · Fit · Height two times</p>
                      <p>Show surface · Hide surface · Show outer shell · Hide outer shell</p>
                      <p>Show profile · Hide profile · Show trends · Hide trends</p>
                      <p>Split · Expand volume · Back to map · Cancel</p>
                      <p>Commands follow the controls available for this scan and view.</p>
                    </>
                  ) : (
                    <>
                      <p>Play radar · Pause radar · Next scan · Previous scan</p>
                      <p>
                        Show reflectivity, velocity, storm-relative velocity, correlation coefficient, ZDR,
                        KDP, PhiDP or spectrum width
                      </p>
                      <p>Radar · National · Dual view · Quad view · 2D · 3D</p>
                      <p>Zoom in · Zoom out</p>
                      <p>Zoom in all the way · Zoom out all the way</p>
                      <p>Maximum zoom · Minimum zoom</p>
                      <p>Tilt up · Tilt zero point five · Open station K F W S</p>
                      <p>Add place · Save this place as Home · Save pin as School · Go to Home</p>
                      <p>Say “add Dallas Texas” to fill in Places, then choose Search.</p>
                      <p>Show warnings · Open layers · Open storm volume · Cancel</p>
                    </>
                  )}
                </details>
                {talk.installed && (
                  <button className="he-delete" onClick={() => void talk.remove()}>
                    Remove English pack
                  </button>
                )}
              </>
            )}
            {!compact && (
              <div className="he-local">
                <ShieldCheck size={15} />
                Audio stays on this device
                <a
                  href={root + "licenses.txt"}
                  download="TinyASR-licenses.txt"
                  title="Download licenses and attribution"
                >
                  TinyASR
                </a>
              </div>
            )}
          </section>,
          document.body,
        )}
    </>
  );
}
