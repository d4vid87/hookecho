import { createPortal } from "react-dom";
import { useEffect, useLayoutEffect, useState, useSyncExternalStore, useRef } from "react";
import {
  BookOpen,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ChevronUp,
  Columns2,
  FileText,
  Layers,
  Maximize2,
  Minimize2,
  Pause,
  Play,
  Radio,
  Scan,
  SlidersHorizontal,
  Wind,
  X,
} from "lucide-react";
import type { Arrangement } from "./arrange";
import type { RadarDock } from "./dock";
import css from "./national.css";

const models = ["HRRR", "Euro", "GFS", "RRFS", "GEFS", "EPS"] as const;
type Model = (typeof models)[number];
type Forecast = {
  name: Model;
  label: string;
  title: string;
  reflectivity: boolean;
  estimated: boolean;
  hours: number[];
  window?: number[] | null;
  index: number;
  run: string | null;
  interval: number | null;
  status: string;
  reading: string | null;
  loop: string | null;
  playing: boolean;
  failed: boolean;
  radar: boolean;
  stops: [number, number[]][];
  ticks: [number, number, string][];
};
type Overview = {
  model: Forecast | null;
  quick: boolean;
  playing: boolean;
  rate: string;
  progress: number | null;
  unavailable: boolean;
  failed: boolean;
  loading: boolean;
  status: string;
  label: string;
  index: number;
  run: string | null;
  base: string | null;
  compare: boolean;
  error: string | null;
  fronts: boolean;
  jet: boolean;
  alerts: boolean;
  wind: string | null;
  wpc: string | null;
  windFailed: boolean;
  wpcFailed: boolean;
  colors: number[][] | null;
  focused: boolean;
  host: [number, number, number, number] | null;
};
type Offer = [string, number, number, number, number, number];

// The wind overlay repaints frequently. Only notify React when the controls change.
export class NationalStore {
  private last?: Offer;
  private listeners = new Set<() => void>();
  subscribe = (fn: () => void) => {
    this.listeners.add(fn);
    return () => {
      this.listeners.delete(fn);
    };
  };
  snapshot = () => this.last;
  update = (next?: Offer) => {
    if (next === this.last || next?.every((v, i) => v === this.last?.[i])) return;
    this.last = next;
    this.listeners.forEach((fn) => fn());
  };
}

type Slot = { slot: HTMLDivElement | null; railSlot: HTMLDivElement | null; arrange?: Arrangement };
export function National({
  store,
  command,
  slot,
  railSlot,
  arrange,
}: Slot & { store: NationalStore; command: RadarDock }) {
  const offer = useSyncExternalStore(store.subscribe, store.snapshot);
  if (!offer) return null;
  const [raw, left, top, width, height, scale] = offer;
  return (
    <section
      aria-label="National overview"
      className="rn"
      style={{ left: left * scale, top: top * scale, width, height, transform: "scale(" + scale + ")" }}
    >
      <style>{css}</style>
      <ConsoleView
        arrange={arrange}
        left={left}
        top={top}
        state={JSON.parse(raw)}
        command={command}
        height={height}
        slot={slot}
        railSlot={railSlot}
      />
    </section>
  );
}

const near = ["−60m", "−45m", "−30m", "−15m", "Now", "+15m", "+30m"];
const quick = Array.from({ length: 16 }, (_, i) => i + 3);
const legend = [
  ["▼", "Cold front", "Cold air advances under warm air.", "#70afff"],
  ["◠", "Warm front", "Warm air advances over cooler air.", "#ff7979"],
  ["◠▼", "Stationary front", "The boundary barely moves.", "#c2cffd"],
  ["◠▼", "Occluded front", "A cold front overtakes a warm front.", "#ca93ff"],
  ["┄", "Trough", "An elongated area of lower pressure.", "#ffcf76"],
  ["H", "High pressure", "Sinking air often clears skies.", "#70afff"],
  ["L", "Low pressure", "Rising air can form clouds and rain.", "#ff7979"],
  ["➝", "Jet stream", "GFS winds at 250 hPa from 70 kt. Brighter trails show faster winds.", "white"],
];

function Scale({ state: s }: { state: Overview }) {
  const m = s.model;
  if (!m && !s.colors) return null;
  const stops = m
    ? m.stops.map(([pos, c]) => "rgb(" + c.join(",") + ") " + 100 * pos + "%")
    : s.colors?.map(([r, g, b, a]) => "rgba(" + [r, g, b, a / 255].join(",") + ")");
  const ticks = m
    ? m.ticks
    : ([
        [0, 10, "dBZ"],
        [0.25, 25, "dBZ"],
        [0.5, 40, "dBZ"],
        [0.75, 55, "dBZ"],
        [1, 70, "dBZ"],
      ] as [number, number, string][]);
  return (
    <div className="rn-scale">
      <div style={{ background: "linear-gradient(90deg," + stops?.join(",") + ")" }} />
      <div className="rn-ticks">
        {ticks.map(([pos, v], i) => (
          <span
            key={i}
            style={{
              left: 100 * pos + "%",
              transform: "translateX(" + (i === 0 ? 0 : i === ticks.length - 1 ? -100 : -50) + "%)",
            }}
          >
            {Number(v.toFixed(2))}
          </span>
        ))}
      </div>
    </div>
  );
}

function ConsoleView({
  state: s,
  command,
  height,
  slot,
  railSlot,
  arrange,
  left,
  top,
}: Slot & { left: number; top: number; state: Overview; command: RadarDock; height: number }) {
  const m = s.model,
    isRadar = !m && !s.quick,
    live = isRadar && s.index === 4;
  const [collapsed, fold] = useState(false),
    [guide, showGuide] = useState(false),
    [replay, loop] = useState(false);
  const send = (action: string, value = 0) => command(`national:${action}`, value);
  const playing = m ? m.playing : s.quick ? s.playing : replay;
  const [fullRange, setFullRange] = useState(false);
  const window = m?.window;
  // Seeking changes the native cache from a loop to manual leads. Keep
  // the drag on its original time scale until the pointer is released.
  const [drag, setDrag] = useState<number | null>(null);
  const inLoop = !!(m && window && window.length > 1 && window.includes(m.hours[m.index]) && !fullRange);
  const hours = inLoop ? window! : (m?.hours ?? quick);
  const labels = isRadar ? near : hours.map((h) => "+" + h + "h");
  const index = m ? hours.indexOf(m.hours[m.index]) : s.index,
    last = labels.length - 1;
  const seek = (i: number) => {
    loop(false);
    send("seek", m ? m.hours.indexOf(hours[i]) : i);
  };
  const choose = (name: string) => {
    loop(false);
    setDrag(null);
    showGuide(false);
    showDetails(false);
    setFullRange(false);
    send(name);
  };
  const failed = m?.failed ?? s.failed;
  const title = m?.title ?? (s.quick ? "Simulated reflectivity" : "Reflectivity");
  const host = s.host;
  const [details, showDetails] = useState(false);
  const header = useRef<HTMLDivElement>(null);
  const rail = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (!arrange || slot) return;
    const report = () => {
      const h = header.current,
        r = rail.current;
      if (h)
        arrange.measure("National controls", {
          x: left + h.offsetLeft,
          y: top + h.offsetTop,
          w: h.offsetWidth,
          h: h.offsetHeight,
        });
      if (r)
        arrange.measure("Model playback", {
          x: left + r.offsetLeft - r.offsetWidth / 2,
          y: top + r.offsetTop,
          w: r.offsetWidth,
          h: r.offsetHeight,
        });
    };
    const observer = new ResizeObserver(report);
    if (header.current) observer.observe(header.current);
    if (rail.current) observer.observe(rail.current);
    report();
    return () => {
      observer.disconnect();
      arrange.measure("National controls");
      arrange.measure("Model playback");
    };
  }, [arrange, slot, left, top, height, !!host]);
  const railStyle = arrange?.style("Model playback");
  const popup = useRef<HTMLElement>(null);
  const expanded = !host && !collapsed && (guide || details);
  // A docked canvas sits above FlexLayout. Put only the open menu in
  // the browser's top layer so it is clickable across the canvas edge.
  useLayoutEffect(() => {
    if (!expanded || !popup.current || !header.current) return;
    const menu = popup.current;
    const bar = header.current;
    const position = () => {
      const rect = bar.getBoundingClientRect();
      const origin = bar.querySelector("[aria-expanded=true]")?.getBoundingClientRect().left ?? rect.left;
      menu.style.left = Math.max(8, Math.min(origin, innerWidth - 304)) + "px";
      const above = rect.bottom + 300 > innerHeight && rect.top > innerHeight - rect.bottom;
      menu.style.top = above ? "auto" : rect.bottom + 4 + "px";
      menu.style.bottom = above ? innerHeight - rect.top + 4 + "px" : "auto";
      menu.style.maxHeight = Math.max(96, (above ? rect.top : innerHeight - rect.bottom) - 16) + "px";
    };
    position();
    menu.showPopover?.();
    globalThis.addEventListener("resize", position);
    return () => {
      globalThis.removeEventListener("resize", position);
      menu.hidePopover?.();
    };
  }, [expanded, guide, slot]);
  useEffect(() => {
    if (!expanded) return;
    const dismiss = () => {
      showDetails(false);
      showGuide(false);
    };
    const outside = (e: PointerEvent) => {
      if (!header.current?.contains(e.target as Node)) dismiss();
    };
    const escape = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        dismiss();
        header.current?.querySelector<HTMLButtonElement>("[aria-expanded=true]")?.focus();
      }
    };
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("keydown", escape);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      document.removeEventListener("keydown", escape);
    };
  }, [expanded]);
  const detail = m
    ? m.estimated
      ? m.name === "GEFS"
        ? ((m.hours[m.index] - 1) % 6) + 1 + " h avg"
        : "Surface"
      : m.interval != null
        ? m.interval + " h total"
        : m.reflectivity
          ? "Composite"
          : "Forecast"
    : s.quick
      ? "Short loop"
      : live
        ? "Mosaic"
        : s.label;
  const source = m?.label ?? (s.quick ? "HRRR" : "MRMS");
  const time = m?.status ?? s.status,
    run = m?.run ?? (s.quick ? s.run : null);
  const layer = (jet: boolean) => {
    const active = jet ? s.jet : s.fronts;
    const time = jet ? s.wind : s.wpc;
    const error = jet ? s.windFailed : s.wpcFailed;
    const name = jet ? "Jet stream" : "Fronts & pressure";
    return (
      <button
        className="rn-layer"
        data-target={jet ? "Jet stream" : "Fronts and pressure"}
        role="switch"
        aria-label={name}
        title={name}
        aria-checked={active}
        onClick={() => send(jet ? "jet" : "fronts")}
      >
        {jet ? (
          <Wind />
        ) : (
          <span className="rn-front">
            ▼<b>◠</b>
          </span>
        )}
        <span>
          {name}
          <small>
            {jet ? "GFS 250 hPa" : "WPC"} ·{" "}
            {active ? (error ? (time ? "Cached" : "Unavailable") : (time ?? "Loading…")) : "Off"}
          </small>
        </span>
        <i />
      </button>
    );
  };
  // Only observations participate in radar replay. Motion projections are
  // individually selectable. Forecast clocks belong to the native decoder.
  useEffect(() => {
    if (!isRadar || s.failed || s.compare) {
      loop(false);
      return;
    }
    if (!replay || s.loading) return;
    const timer = setTimeout(
      () => command("national:seek", index >= 4 ? 0 : index + 1),
      1000 / parseFloat(s.rate),
    );
    return () => clearTimeout(timer);
  }, [replay, isRadar, s.failed, s.loading, s.compare, index, s.rate, command]);
  const ticks = Array.from(
    new Set(
      Array.from({ length: Math.min(7, last + 1) }, (_, i) => Math.round((i * last) / Math.min(6, last))),
    ),
  );
  const actions = (
    <div className="rn-actions">
      <button
        data-target="Compare forecast with radar"
        onClick={() => {
          loop(false);
          send("compare");
        }}
        aria-label={s.compare ? "Cancel comparison" : "Compare"}
        title="Verify the earlier 3-hour HRRR forecast against radar"
      >
        <Columns2 />
        <span>{s.compare ? "Cancel" : "Compare"}</span>
      </button>
      <button
        aria-label="Briefing"
        title="Briefing"
        data-target="Forecast briefing"
        onClick={() => send("briefing")}
      >
        <FileText />
        <span>Briefing</span>
      </button>
      <button
        onClick={() => send("fit")}
        data-target="Fit U.S. to map"
        aria-label="Fit national map"
        title="Fit national map"
      >
        <Scan />
      </button>
    </div>
  );
  const description = (
    <small>
      {source} · {detail} · {m?.ticks[0]?.[2] ?? "dBZ"}
    </small>
  );
  const leads = s.quick && (
    <div className="rn-leads">
      {[3, 6, 9, 12, 18].map((h) => (
        <button
          key={h}
          data-target={"Forecast hour " + h}
          onClick={() => seek(h - 3)}
          aria-pressed={h === index + 3}
        >
          +{h}h
        </button>
      ))}
    </div>
  );
  const layers = (
    <div className="rn-block">
      {live ? (
        <>
          {layer(false)}
          {layer(true)}
        </>
      ) : (
        <>
          {run && <small>Run · {run}</small>}
          {m?.estimated && (
            <p>
              Estimated from{" "}
              {m.name === "GEFS"
                ? "the " + detail + " ensemble surface rate"
                : m.name === "EPS"
                  ? "the ensemble mean surface rate"
                  : "the surface precipitation rate"}{" "}
              using the Marshall–Palmer rain relation. This can miss hail, snow and peak intensity.
            </p>
          )}
          {m?.reading && <p>{m.reading}</p>}
          {m?.radar && (
            <p className="rn-note">{s.loading || s.failed ? "Radar layer pending" : "Radar layer visible"}</p>
          )}
          {(m?.name === "Euro" || m?.name === "EPS") && (
            <small>
              © ECMWF ·{" "}
              <a href="https://creativecommons.org/licenses/by/4.0/" target="_blank" rel="noreferrer">
                CC BY 4.0
              </a>
            </small>
          )}
          {s.base && isRadar && (
            <p>
              Motion from MRMS at {s.base}. Only tracked echoes ≥16 dBZ are shown. Storms may grow or fade.
            </p>
          )}
          {s.alerts && <small>Warnings remain live</small>}
          {m?.name === "HRRR" && (
            <button data-target="HRRR short loop" onClick={() => choose("quick")}>
              HRRR short loop · +3–18h
            </button>
          )}
          {leads}
        </>
      )}
    </div>
  );
  const more = isRadar ? (
    <button
      data-target="Weather legend"
      className="rn-more"
      aria-label="Weather legend"
      title="Weather legend"
      aria-expanded={guide}
      onClick={() => {
        showDetails(false);
        showGuide(!guide);
      }}
    >
      <BookOpen />
      <span>Weather legend</span>
      <ChevronRight />
    </button>
  ) : s.quick ? (
    <button
      className="rn-more"
      aria-label="Full HRRR forecast"
      title="Full HRRR forecast"
      onClick={() => choose("HRRR")}
    >
      <Layers />
      <span>Full HRRR forecast</span>
      <ChevronRight />
    </button>
  ) : (
    <button
      className="rn-more"
      title="Model settings"
      aria-label="Model settings"
      onClick={() => send("options")}
    >
      <SlidersHorizontal />
      <span>Model settings</span>
      <ChevronRight />
    </button>
  );
  const status = (
    <>
      {s.error && (
        <p className="rn-note" role="status">
          {s.error}
        </p>
      )}
      {s.compare && <p role="status">Loading earlier HRRR forecast…</p>}
    </>
  );
  const symbols = (
    <>
      <div className="rn-heading">
        Weather legend
        <button
          data-target="Close weather legend"
          aria-label="Close weather legend"
          onClick={() => showGuide(false)}
        >
          <X />
        </button>
      </div>
      {legend.map(([symbol, text, description, color]) => (
        <div className="rn-symbol" key={text}>
          <b style={{ color }}>{symbol}</b>
          <div>
            {text}
            <small>{description}</small>
          </div>
        </div>
      ))}
    </>
  );
  const expand = (
    <button
      className="rn-expand"
      onClick={() => fold(false)}
      data-target="Expand national controls"
      aria-label="Expand national controls"
    >
      <Layers />
      {live ? "Layers" : title}
      <ChevronDown />
    </button>
  );
  const collapse = (
    <button
      onClick={() => {
        showDetails(false);
        showGuide(false);
        fold(true);
      }}
      data-target="Collapse national controls"
      aria-label="Collapse national controls"
      title="Collapse national controls"
    >
      <ChevronUp />
    </button>
  );
  // An explicitly placed panel still belongs to the user's custom layout.
  const bar = host ? (
    <aside
      className="rn-box rn-panel"
      style={{
        left: host[0],
        top: Math.min(host[1], height - 192),
        bottom: "auto",
        width: host[2],
        maxHeight: Math.max(64, Math.min(host[3], height - host[1] - 124)),
      }}
    >
      {collapsed ? (
        expand
      ) : guide ? (
        symbols
      ) : (
        <>
          <div className="rn-heading">
            <span>{title}</span>
            <button
              data-target={s.focused ? "Restore National" : "Focus National"}
              aria-label={s.focused ? "Restore National" : "Focus National"}
              onClick={() => send("focus")}
            >
              {s.focused ? <Minimize2 /> : <Maximize2 />}
            </button>
            {collapse}
          </div>
          {description}
          <Scale state={s} />
          {layers}
          {more}
          {actions}
          {status}
        </>
      )}
    </aside>
  ) : (
    <div
      ref={header}
      style={arrange?.style("National controls")}
      className="rn-top"
      aria-label="National controls"
      role="group"
    >
      {collapsed ? (
        expand
      ) : (
        <>
          <div className="rn-line">
            <button
              className="rn-product"
              aria-expanded={details && !guide}
              onClick={() => {
                showGuide(false);
                showDetails(guide || !details);
              }}
              title="National details"
            >
              <span>
                <b>{title}</b>
                {description}
              </span>
              <ChevronDown />
            </button>
            <Scale state={s} />
            {live && <div className="rn-switches">{layers}</div>}
            {!live && (
              <div className="rn-summary">
                {run && <small>Run · {run}</small>}
                {m?.reading && <b>{m.reading}</b>}
                {m?.radar && (
                  <small className="rn-note">
                    {s.loading || s.failed ? "Radar pending" : "Radar visible"}
                  </small>
                )}
                {s.alerts && <small>Warnings remain live</small>}
              </div>
            )}
            {!expanded && leads}
            {!expanded && m?.name === "HRRR" && (
              <button
                className="rn-short"
                data-target="HRRR short loop"
                onClick={() => choose("quick")}
                title="HRRR short loop · +3–18h"
              >
                Short loop
              </button>
            )}
            {more}
            {actions}
            {collapse}
          </div>
          {expanded && (
            <aside ref={popup} popover="manual" className="rn-box rn-panel rn-dropdown">
              {guide ? (
                symbols
              ) : (
                <>
                  <div className="rn-heading">
                    {title}
                    <button aria-label="Close details" onClick={() => showDetails(false)}>
                      <X />
                    </button>
                  </div>
                  {description}
                  <Scale state={s} />
                  {layers}
                  {actions}
                </>
              )}
            </aside>
          )}
        </>
      )}
    </div>
  );
  const playback = (
    <div
      ref={rail}
      style={railStyle && { ...railStyle, transform: "translateX(-50%) " + railStyle.transform }}
      className="rn-box rn-rail"
    >
      <div className="rn-row">
        <div role="group" className="rn-models" aria-label="Radar and forecast models">
          <button data-target="Live radar" aria-pressed={live} onClick={() => choose("live")}>
            <Radio />
            Live radar
          </button>
          {models.map((name) => (
            <button
              key={name}
              data-target={name + " forecast"}
              aria-pressed={name === (m?.name ?? (s.quick ? "HRRR" : ""))}
              onClick={() => choose(name)}
              title={
                name === "Euro"
                  ? "ECMWF IFS"
                  : name === "EPS" || name === "GEFS"
                    ? name + " ensemble mean"
                    : name
              }
            >
              {name}
            </button>
          ))}
        </div>
        <div className="rn-clock">
          <div>
            {time} <strong>{live && !failed && !s.loading ? "Latest" : labels[index]}</strong>
          </div>
          <small>
            {isRadar ? s.label : source} ·{" "}
            {s.progress !== null && !m
              ? "Preparing " + s.progress + "/5"
              : s.unavailable && !m
                ? "Loop unavailable"
                : (m?.loop ??
                  (playing
                    ? m && !run
                      ? "Waiting for data"
                      : "Playing"
                    : live
                      ? "Observations"
                      : "Paused"))}
            {m?.loop && !playing ? " · Paused" : ""}
          </small>
        </div>
        {failed && (
          <button data-target="Retry national data" className="rn-retry" onClick={() => send("retry")}>
            Retry
          </button>
        )}
      </div>
      {!host && (s.error || s.compare) && <div className="rn-message">{status}</div>}
      <div className="rn-row rn-transport">
        <button
          data-target="Earlier frame"
          aria-label="Earlier frame"
          disabled={index === 0}
          onClick={() => seek(index - 1)}
        >
          <ChevronLeft />
        </button>
        <button
          className="rn-play"
          data-target={(playing ? "Pause " : "Play ") + (s.quick ? "HRRR " : "") + "loop"}
          aria-label={playing ? "Pause loop" : "Play loop"}
          onClick={() => (isRadar ? loop(!replay) : send("play"))}
        >
          {playing ? <Pause /> : <Play />}
        </button>
        <button
          data-target="Later frame"
          aria-label="Later frame"
          disabled={index === last}
          onClick={() => seek(index + 1)}
        >
          <ChevronRight />
        </button>
        <div className="rn-slider">
          <input
            type="range"
            aria-label="National timeline"
            min={0}
            max={last}
            value={drag ?? index}
            aria-valuetext={labels[drag ?? index]}
            onPointerDown={(e) => {
              if (!e.isPrimary) return;
              e.currentTarget.setPointerCapture(e.pointerId);
              if (playing) {
                if (isRadar) loop(false);
                else send("play");
              }
              setDrag(index);
            }}
            onPointerUp={(e) => {
              if (!e.isPrimary) return;
              seek(e.currentTarget.valueAsNumber);
              setDrag(null);
            }}
            onPointerCancel={() => setDrag(null)}
            onChange={(e) => {
              if (drag !== null) setDrag(e.target.valueAsNumber);
              else seek(e.target.valueAsNumber);
            }}
          />
          <div className="rn-ticks">
            {ticks.map((i) => (
              <button
                key={i}
                onClick={() => seek(i)}
                style={{
                  left: (i * 100) / last + "%",
                  transform: "translateX(" + (i === 0 ? 0 : i === last ? -100 : -50) + "%)",
                }}
              >
                {labels[i]}
              </button>
            ))}
          </div>
        </div>
        {window && window.length > 1 && (
          <button
            className="rn-range"
            onClick={() => setFullRange(inLoop)}
            title={inLoop ? "Scrub all forecast hours" : "Show the loop timeline"}
          >
            {inLoop ? "All hours" : "Loop"}
          </button>
        )}
        {!s.quick && (
          <button
            className="rn-rate"
            onClick={() => send("speed")}
            aria-label={"Change playback speed, " + s.rate}
          >
            {s.rate}
          </button>
        )}
      </div>
    </div>
  );
  return (
    <>
      {slot && !host ? createPortal(bar, slot) : bar}
      {railSlot && !host ? createPortal(playback, railSlot) : playback}
    </>
  );
}
