import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from "react";
import { createRoot, type Root } from "react-dom/client";
import {
  ArrowRight,
  ArrowLeft,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  CloudRain,
  Crosshair,
  LayoutDashboard,
  MapPin,
  Monitor,
  RadioTower,
  Search,
  Smartphone,
  Star,
  TriangleAlert,
  X,
  Maximize2,
  Pause,
  Play,
  BookOpen,
  Download,
} from "lucide-react";
import { desktopTemplates as desktop, findTemplate } from "./templates";
import { defaultDesktopLayout, opensTemplate, rememberTemplate } from "./dock-preference";
import styles from "./startup.css";
import { sample, type Theme } from "./themes";

const phones = [
  ["Midnight", "Everyday radar with a thumb dock."],
  ["Arc", "Full map with a one-hand fan."],
  ["Beacon", "Places and nearby alerts first."],
  ["Reel", "Scrub radar and model forecasts."],
  ["Tandem", "Compare two scans in sync."],
];
const midnight: Theme = [
  "Midnight",
  "Midnight",
  "OLED black with yellow text and neon green selections.",
  ["#000", "#000", "#fff", "#f8ea70", "#475349"],
];
type Place = [string, [number, number]];
type State = {
  done: boolean;
  linked: boolean;
  allowMobile: boolean;
  mobile: boolean;
  theme: string;
  phone: string;
  profile: string;
  sites: [string, string, number, number][];
  current: string | null;
  saved: Place[];
  themes: Theme[];
};
type Saved = {
  phone_on_desktop?: boolean;
  phone_layout?: string;
  colorway?: string;
};
type Engine = { search: (q: string) => Promise<string>; repaint?: () => void };
type Form = {
  mobile: boolean;
  phone: string;
  selected: string;
  theme: string;
  theme_chosen: boolean;
  location?: Place;
};
type Bridge = { submit: (form?: Form) => void; urls: Record<string, string>; search: Engine["search"] };
const scope = (profile: string) =>
  matchMedia("(min-width:820px) and (min-height:400px)").matches ? profile : profile + "::phone";
function lastLayout(profile: string) {
  const dock = new URLSearchParams(location.search).get("dock");
  const key = scope(profile);
  try {
    if (dock !== null || opensTemplate(key))
      return findTemplate(dock || localStorage.getItem("hookecho-dock-active-v1:" + key))?.id ?? defaultDesktopLayout;
  } catch {
    /* Setup also works without persistent storage. */
  }
  return defaultDesktopLayout;
}

export function mount(engine: Engine, urls: Record<string, string>) {
  let root: Root | undefined, dialog: HTMLDialogElement, saved: Saved | undefined, state: State | undefined;
  let command = "",
    committed: Form | undefined,
    family = false,
    error: { message: string } | undefined;
  const bridge: Bridge = {
    urls,
    search: (q) => engine.search(q),
    submit(form) {
      committed = form;
      command = form ? JSON.stringify(form) : "cancel";
      engine.repaint?.();
    },
  };
  function paint() {
    if (!root) {
      dialog = document.createElement("dialog");
      dialog.id = "he-setup";
      dialog.setAttribute("aria-labelledby", "setup-welcome");
      document.body.append(dialog);
      root = createRoot(dialog);
      dialog.showModal();
    }
    root.render(<Startup bridge={bridge} family={family} state={state} saved={saved} error={error} />);
  }
  return {
    preview(config: Saved, hub: boolean) {
      if (!root) {
        saved = config;
        family = hub;
        paint();
      }
    },
    show(config: State) {
      state = config;
      paint();
    },
    take() {
      const pending = command;
      command = "";
      return pending;
    },
    error(message: string) {
      committed = undefined;
      error = { message };
      paint();
    },
    close(success = true) {
      if (!root) return;
      // Resolve first launch here, even when the radar UI is still loading.
      // A late import must never override an explicit layout choice.
      const firstSkip = !committed && command === "" && state && !state.done && !state.mobile &&
        !family && !new URLSearchParams(location.search).has("dock") && scope("") === "" &&
        !opensTemplate(state.profile);
      if (state && success && (committed || firstSkip)) {
        const ui = (window as Window & { __radarUI?: { restartLayout: () => void } }).__radarUI;
        ui?.restartLayout();
        const url = new URL(location.href);
        const id = committed ? (committed.mobile ? "" : findTemplate(committed.selected)?.id) : defaultDesktopLayout;
        if (id) url.searchParams.set("dock", id);
        else {
          url.searchParams.delete("dock");
          rememberTemplate(scope(state.profile), false);
        }
        history.replaceState(history.state, "", url);
      }
      dialog.close();
      root.unmount();
      dialog.remove();
      const status = document.getElementById("radar-tour");
      if (status) status.textContent = "";
      root = state = saved = committed = undefined;
      command = "";
      error = undefined;
      document.getElementById("hookecho")?.focus({ preventScroll: true });
    },
  };
}

function Weather() {
  return (
    <div className="su-weather" aria-hidden="true">
      <div className="su-rain" />
      <svg viewBox="0 0 120 188">
        <path d="M70 0 30 62h22L18 108h30L0 188l88-102H55l32-42H64L99 0Z" />
      </svg>
      <svg viewBox="0 0 120 188">
        <path d="M70 0 30 62h22L18 108h30L0 188l88-102H55l32-42H64L99 0Z" />
      </svg>
    </div>
  );
}

// A small, static pixel-art weather glyph. The background effects are separate.
function Storm() {
  return (
    <svg className="su-storm" aria-hidden="true" viewBox="0 0 240 88" shapeRendering="crispEdges">
      <defs>
        <pattern id="su-dots" width="6" height="6" patternUnits="userSpaceOnUse">
          <path fill="#1b662e" d="M0 0h3v3H0z" />
        </pattern>
      </defs>
      <path
        stroke="#247736"
        strokeWidth="2"
        fill="url(#su-dots)"
        d="M4 62V52h8v-6h16v-9h8v-7h27v6h8v14h26v12Z M143 61V36h14v-9h10v-7h18v6h9v9h17v6h8v8h9v12Z"
      />
      <path
        stroke="currentColor"
        strokeWidth="3"
        fill="#081d0e"
        d="M56 58V40h6v-8h12v-9h8v-5h11v-8h8V5h28v6h9v7h6v11h16v6h10v7h6v14h-7v6H61v-4Z"
      />
      <path fill="url(#su-dots)" d="M61 54V42h6v-7h14v5h13v7h38v-6h24v-4h5v6h11v10h-8v5H64v-4Z" />
      <path fill="#ffe668" stroke="#071408" strokeWidth="3" d="M111 37h23l-13 17h12L99 86l9-22H94Z" />
      <path
        stroke="currentColor"
        strokeWidth="3"
        d="M40 68v6m29-5v10m10-11v4m64-3v9m12-10v4m38-3v6M33 7v10m-5-5h10m169-7v9m-5-5h10"
      />
    </svg>
  );
}

function Location({
  state,
  bridge,
  choose: submit,
}: {
  state: State;
  bridge: Bridge;
  choose: (place: Place) => void;
}) {
  const results = useRef<HTMLDivElement>(null);
  const [query, setQuery] = useState(""),
    [hits, setHits] = useState<Place[]>([]),
    [notice, say] = useState("");
  const action = useRef(0);
  useEffect(
    () => () => {
      action.current++;
    },
    [],
  );
  function choose(place: Place) {
    action.current++;
    say("");
    submit(place);
  }
  const q = query.trim().toUpperCase();
  useLayoutEffect(() => {
    if (results.current) results.current.scrollTop = 0;
  }, [q, hits]);
  const sites = state.sites.filter(([id, name]) =>
    !q
      ? [state.current, "KTLX", "KFWS", "KLOT", "KTBW", "KRTX", "KOKX"].includes(id)
      : id.includes(q) || name.toUpperCase().includes(q),
  );
  async function search() {
    const id = ++action.current;
    setHits([]);
    if (sites.some(([key]) => key === q)) {
      say("Select the station below to open radar.");
      return;
    }
    say("Searching…");
    try {
      const data = JSON.parse(await bridge.search(query.trim()));
      if (id !== action.current) return;
      setHits(
        data.hits.map(([, address, lat, lon]: [string, string, number, number]) => [address, [lon, lat]]),
      );
      say(
        data.suggested
          ? "Suggested matches. Check the address before opening."
          : data.hits.length
            ? ""
            : "No matches. Try a different search.",
      );
    } catch (e) {
      if (id === action.current)
        say(typeof e === "string" ? e : "Search unavailable. Choose a station or try again.");
    }
  }
  function locate() {
    const id = ++action.current;
    const failed = () => {
      if (id === action.current) say("Location unavailable. Search or choose a station.");
    };
    if (!navigator.geolocation) return failed();
    say("Locating…");
    navigator.geolocation.getCurrentPosition(
      ({ coords }) => {
        if (id === action.current) choose(["Current location", [coords.longitude, coords.latitude]]);
      },
      failed,
      { timeout: 12000 },
    );
  }
  const row = (place: Place, i: number) => (
    <button key={i} data-target={place[0]} onClick={() => choose(place)}>
      <MapPin />
      {place[0]}
      <ChevronRight />
    </button>
  );
  return (
    <>
      <form
        role="search"
        onSubmit={(e) => {
          e.preventDefault();
          if (q) void search();
        }}
      >
        <input
          aria-label="Search workspace locations"
          data-target="Search workspace locations"
          type="search"
          placeholder="City, ZIP or radar ID"
          value={query}
          maxLength={160}
          onChange={(e) => {
            action.current++;
            setQuery(e.target.value);
            setHits([]);
            say("");
          }}
        />
        <button disabled={!q} data-target="Search" aria-label="Search">
          <Search />
        </button>
      </form>
      <button className="su-gps" data-target="Use my location" onClick={locate}>
        <Crosshair />
        Use my location
      </button>
      <div role="status" className="su-notice">
        {notice}
      </div>
      <div className="su-results" ref={results}>
        {hits.length > 0 && (
          <>
            <h3>Search results</h3>
            {hits.map(row)}
          </>
        )}
        {state.saved.length > 0 && (
          <>
            <h3>Saved places</h3>
            {state.saved.map(row)}
          </>
        )}
        {sites.length > 0 && (
          <>
            <h3>Radar stations</h3>
            <div className="su-sites">
              {sites.map(([id, city, lon, lat]) => (
                <button key={id} data-target={id} onClick={() => choose([id + " · " + city, [lon, lat]])}>
                  <strong>{id}</strong>
                  {city}
                </button>
              ))}
            </div>
          </>
        )}
      </div>
    </>
  );
}

type Layout = { id: string; name: string; hint: string; screenshot: string; thumb: string };
function Preview({
  item,
  theme,
  mobile,
  map,
  urls,
}: {
  item: Layout;
  theme: Theme;
  mobile: boolean;
  map: boolean;
  urls: Bridge["urls"];
}) {
  const zoom = useRef<HTMLDialogElement>(null);
  const [compare, setCompare] = useState(false);
  const shown = map && compare ? midnight : theme;
  const [bg, surface, text, accent, line, selection] = shown[3];
  const [failed, setFailed] = useState(false);
  const station = mobile && !map ? "KRTX" : "KFWS";
  const title = item.name + " / " + shown[1];
  const screen = (
    <div className={"su-screen" + (map ? " su-map" : mobile ? " phone" : "")}>
      <img
        src={map ? sample(shown[0], failed) : failed ? item.thumb || urls.sample0 : item.screenshot}
        alt={map ? shown[1] + " basemap, Dallas archived scan" : item.name + " radar layout, " + station + " archived scan"}
        onError={() => setFailed(true)}
        draggable={false}
      />
      {map && <small>USGS · OpenMapTiles · © OpenStreetMap</small>}
    </div>
  );
  return (
    <figure
      className="su-preview"
      style={
        {
          "--screen": bg,
          "--panel": surface,
          "--ink": text,
          "--dial": selection ?? accent,
          "--edge": line,
        } as CSSProperties
      }
    >
      <div className="su-monitor">
        <div className="su-bar">
          <b>
            <RadioTower />
            {station}
          </b>
          <span>{map ? "Dallas replay" : "Archive preview"}</span>
          {map ? (
            <button className="su-compare" disabled={theme[0] === "Midnight"} aria-pressed={compare}
              onClick={() => {setFailed(false); setCompare(!compare);}}>
              {theme[0] === "Midnight" ? "Midnight · Default" : compare ? "Show " + theme[1] : "Compare to Midnight"}
            </button>
          ) : <span><TriangleAlert />Warnings</span>}
          <button
            aria-label="Enlarge preview"
            title="Enlarge preview"
            onClick={() => zoom.current?.showModal()}
          >
            <Maximize2 />
          </button>
        </div>
        {screen}
      </div>
      <figcaption aria-live="polite" aria-atomic="true">
        <strong>
          {item.name} <em>/</em> <span>{shown[1]}</span>
        </strong>
        <span>{map ? "Oct 20, 2019 · Reflectivity · Level II" : item.hint}</span>
      </figcaption>
      <dialog ref={zoom} aria-label={title + " preview"} className="su-zoom">
        <div className="su-row">
          <strong>{title}</strong> · Archive preview
          <button onClick={() => zoom.current?.close()} aria-label="Close preview">
            <X />
          </button>
        </div>
        {screen}
      </dialog>
    </figure>
  );
}

function Startup({
  state,
  saved,
  family,
  bridge,
  error,
}: {
  state?: State;
  saved?: Saved;
  family: boolean;
  bridge: Bridge;
  error?: { message: string };
}) {
  const [step, go] = useState(0);
  const [device, setDevice] = useState<boolean>();
  const [layout, select] = useState<string>();
  const [phone, setPhone] = useState<string>();
  const [theme, pick] = useState<string>();
  const [motion, setMotion] = useState(true);
  const [hidden, setHidden] = useState(document.hidden);
  const [handset, setHandset] = useState(small);
  const [waiting, wait] = useState(false);
  const [issue, showIssue] = useState("");
  const heading = useRef<HTMLHeadingElement>(null);
  const host = useRef<HTMLDivElement>(null);
  const allowMobile = state?.allowMobile ?? !family;
  const forced = allowMobile && handset;
  const mobile = forced || (allowMobile && (device ?? state?.mobile ?? saved?.phone_on_desktop ?? false));
  const selected = layout ?? lastLayout(state?.profile ?? "");
  const phoneChoice = phone ?? state?.phone ?? saved?.phone_layout ?? "Midnight";
  const choices: Layout[] = mobile
    ? phones.map(([name, hint]) => ({
        name,
        hint,
        id: name,
        screenshot: bridge.urls[name.toLowerCase()],
        thumb: "",
      }))
    : desktop;
  const item = choices.find((t) => t.id === (mobile ? phoneChoice : selected)) ?? choices[0];
  const index = choices.indexOf(item);
  const palette =
    state?.themes.find((t) => t[0] === (theme ?? state?.theme ?? saved?.colorway)) ??
    midnight;
  const page = step;
  const next = page === 0 ? "Choose theme" : "Choose location";
  const keep = state?.done ? "Keep current location" : state?.linked ? "Use linked location" : "";
  function small() {
    return (
      innerWidth < 600 ||
      ((navigator.maxTouchPoints > 0 || matchMedia("(pointer:coarse)").matches) &&
        innerHeight < 600 &&
        innerWidth < 1000)
    );
  }
  function change(id: string) {
    if (mobile) setPhone(id);
    else select(id);
  }
  function cycle(dx: number) {
    change(choices[(index + dx + choices.length) % choices.length].id);
  }
  function finish(location?: Place) {
    if (waiting || !state) return;
    wait(true);
    showIssue("");
    bridge.submit({
      mobile,
      selected,
      phone: mobile ? item.id : state.phone,
      theme: palette[0],
      theme_chosen: theme !== undefined,
      location,
    });
  }
  function cancel() {
    wait(true);
    bridge.submit();
  }
  function back() {
    if (page > 0) {
      go(page - 1);
      showIssue("");
    } else cancel();
  }
  useEffect(() => {
    // Allow magnification in the form. Restore the radar's touch viewport on exit.
    const viewport = document.querySelector<HTMLMetaElement>('meta[name="viewport"]');
    const original = viewport?.content;
    if (viewport) viewport.content = "width=device-width, initial-scale=1, viewport-fit=cover";
    const resize = () => setHandset(small());
    const visibility = () => setHidden(document.hidden);
    document.addEventListener("visibilitychange", visibility);
    window.addEventListener("resize", resize);
    return () => {
      if (viewport && original) viewport.content = original;
      document.removeEventListener("visibilitychange", visibility);
      window.removeEventListener("resize", resize);
    };
  }, []);
  useLayoutEffect(() => {
    const dialog = host.current!.closest("dialog")!;
    dialog.scrollTop = 0;
    heading.current?.focus({ preventScroll: true });
    const status = document.getElementById("radar-tour");
    if (status) status.textContent = heading.current?.textContent ?? "";
  }, [page]);
  useEffect(() => {
    const dialog = host.current!.closest("dialog")!;
    function escape(e: Event) {
      e.preventDefault();
      if (!waiting) back();
    }
    dialog.addEventListener("cancel", escape);
    return () => dialog.removeEventListener("cancel", escape);
  });
  useEffect(() => {
    if (error) {
      showIssue(error.message);
      wait(false);
    }
  }, [error]);
  return (
    <div ref={host} className="su" data-paused={hidden || !motion} data-page={page}>
      <style>{styles}</style>
      <Weather />
      <header>
        <div className="su-width">
          <div className="su-brand">
            <img src={bridge.urls.mark} alt="" />
            HOOKECHO
          </div>
          <nav aria-label="Setup progress">
            {["Layout", "Theme", "Location"].map((name, i) => {
              const disabled = waiting || i >= page;
              return (
                <button
                  key={i}
                  disabled={disabled}
                  aria-current={i === page ? "step" : undefined}
                  className={i === page ? "active" : i < page ? "done" : ""}
                  onClick={() => go(i)}
                >
                  <span>{i < page ? <Check /> : i + 1}</span>
                  {name}
                </button>
              );
            })}
          </nav>
          <div className="su-actions">
            <a
              className="su-star"
              href="https://github.com/d4vid87/hookecho"
              target="_blank"
              rel="noopener noreferrer"
              aria-label="Star on GitHub (opens in a new tab)"
            >
              <Star />
              Star on GitHub
            </a>
            <button className="su-cancel" data-target="Cancel changes" onClick={cancel} disabled={waiting}>
              <X />
              Cancel
            </button>
          </div>
        </div>
      </header>
      <main className="su-width">
        <div className="su-intro">
          <div>
            <h1 id="setup-welcome">
              <span aria-hidden="true" />
              Welcome to <b>HOOKECHO</b>
              <i aria-hidden="true" />
            </h1>
            <p>Set up your free, open-source NEXRAD radar.</p>
          </div>
          <Storm />
        </div>
        <div className="su-grid">
          <section className="su-card" aria-labelledby="setup-heading">
            <h2 id="setup-heading" ref={heading} tabIndex={-1}>
              {["Choose your layout", "Choose your theme", "Choose your location"][page]}
            </h2>
            {page === 0 && (
              <>
                <div className="su-switch" role="group" aria-label="Device">
                  <button
                    data-target="Desktop"
                    aria-pressed={!mobile}
                    disabled={forced}
                    title={forced ? "Desktop needs a wider screen" : undefined}
                    onClick={() => setDevice(false)}
                  >
                    <Monitor />
                    Desktop
                  </button>
                  <button
                    data-target="Mobile"
                    aria-pressed={mobile}
                    disabled={!allowMobile}
                    onClick={() => setDevice(true)}
                  >
                    <Smartphone />
                    Mobile
                  </button>
                </div>
                <div className="su-layout">
                  <div className="su-row">
                    <label htmlFor="su-layout">
                      Layout{item.id === defaultDesktopLayout && " · Default"}
                    </label>
                    <small>
                      {String(index + 1).padStart(2, "0")} / {String(choices.length).padStart(2, "0")}
                    </small>
                  </div>
                  <div className="su-picker">
                    <div>
                      <LayoutDashboard />
                      <select id="su-layout" value={item.id} onChange={(e) => change(e.target.value)}>
                        {choices.map((t) => (
                          <option key={t.id} value={t.id}>
                            {t.name}
                          </option>
                        ))}
                      </select>
                      <ChevronDown />
                    </div>
                    <button aria-label="Previous layout" onClick={() => cycle(-1)}>
                      <ChevronLeft />
                    </button>
                    <button aria-label="Next layout" onClick={() => cycle(1)}>
                      <ChevronRight />
                    </button>
                  </div>
                  <p key={item.id}>{item.hint}</p>
                </div>
              </>
            )}
            {page === 1 && (
              <>
                <div className="su-themes" role="group" aria-label="Radar themes">
                  {state?.themes.map(([key, name, mood, [bg, , , accent, line, selected]]) => (
                    <button
                      data-target={name}
                      title={mood}
                      key={key}
                      aria-pressed={palette[0] === key}
                      onClick={() => pick(key)}
                    >
                      <i style={{backgroundColor: bg, borderColor: line, borderBottomColor: selected || accent}}>
                        <img src={sample(key, true)} alt="" />
                      </i>
                      {name}
                      {palette[0] === key && <Check />}
                    </button>
                  )) ?? <p role="status">Loading themes…</p>}
                </div>
                <p role="status">
                  {palette[2]} Radar colors stay the same.
                </p>
              </>
            )}
            {page === 2 && (
              <>
                <p>Search an address or choose a station to open live radar.</p>
                {issue && (
                  <p className="su-error" role="alert">
                    {issue}
                  </p>
                )}
                {waiting && <p role="status">Opening radar…</p>}
                {state ? (
                  <Location state={state} bridge={bridge} choose={finish} />
                ) : (
                  <p role="status">Loading stations…</p>
                )}
              </>
            )}
            <div className="su-next">
              {page > 0 && (
                <button onClick={back} disabled={waiting} data-target="Back">
                  <ArrowLeft />
                  Back
                </button>
              )}
              {page < 2 ? (
                <button
                  className="su-primary"
                  disabled={waiting}
                  data-target={next}
                  onClick={() => go(next === "Choose theme" ? 1 : 2)}
                >
                  {next}
                  <ArrowRight />
                </button>
              ) : (
                keep && (
                  <button
                    className="su-primary"
                    data-target={keep}
                    onClick={() => finish()}
                    disabled={waiting}
                  >
                    {keep}
                    <ArrowRight />
                  </button>
                )
              )}
            </div>
          </section>
          <Preview key={item.id + page + palette[0]} item={item} theme={palette} mobile={mobile} map={page === 1 || (page === 2 && palette[0] !== "Midnight")} urls={bridge.urls} />
        </div>
      </main>
      <footer>
        <div className="su-width">
          <button
            className="su-motion"
            aria-pressed={motion}
            aria-label="Weather effects"
            onClick={() => setMotion(!motion)}
          >
            <CloudRain />
            Weather effects {motion ? <Pause /> : <Play />}
          </button>
          <a href="https://hookecho.io/docs/install/" target="_blank" rel="noopener noreferrer">
            <BookOpen />
            Guide
          </a>
          <a className="su-download" href="https://hookecho.io/download/" target="_blank" rel="noopener noreferrer">
            <Download />
            Download
          </a>
        </div>
      </footer>
    </div>
  );
}
