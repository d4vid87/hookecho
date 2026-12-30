import { useLayoutEffect, useRef, useState } from "react";
import { Check, Palette, X } from "lucide-react";
import type { RadarDock } from "./dock";
import Midnight from "./previews/mapobsidian.webp";
import MidnightThumb from "./previews/mapobsidian-thumb.webp";
import BlueHour from "./previews/mapnocturne.webp";
import BlueHourThumb from "./previews/mapnocturne-thumb.webp";
import Dusk from "./previews/mapdusk.webp";
import DuskThumb from "./previews/mapdusk-thumb.webp";
import Porcelain from "./previews/mapfrost.webp";
import PorcelainThumb from "./previews/mapfrost-thumb.webp";
import Graphite from "./previews/mapgraphite.webp";
import GraphiteThumb from "./previews/mapgraphite-thumb.webp";
import Tungsten from "./previews/mapcopper.webp";
import TungstenThumb from "./previews/mapcopper-thumb.webp";
import Glacier from "./previews/maptidal.webp";
import GlacierThumb from "./previews/maptidal-thumb.webp";
import Electric from "./previews/mapelectric.webp";
import ElectricThumb from "./previews/mapelectric-thumb.webp";
import Mist from "./previews/mapmist.webp";
import MistThumb from "./previews/mapmist-thumb.webp";
import FrontPage from "./previews/mapnewsprint.webp";
import FrontPageThumb from "./previews/mapnewsprint-thumb.webp";
import Ridge from "./previews/mapridge.webp";
import RidgeThumb from "./previews/mapridge-thumb.webp";
import Orbit from "./previews/maporbit.webp";
import OrbitThumb from "./previews/maporbit-thumb.webp";

// Order and color values come from Colorway. Do not use display names as storage keys.
export type Theme = [string, string, string, string[], string?];
type Catalog = { current: string; themes: Theme[] };
const samples: Record<string, [string, string]> = {
  Midnight: [Midnight, MidnightThumb],
  BlueHour: [BlueHour, BlueHourThumb],
  Dusk: [Dusk, DuskThumb],
  Porcelain: [Porcelain, PorcelainThumb],
  Graphite: [Graphite, GraphiteThumb],
  Tungsten: [Tungsten, TungstenThumb],
  Glacier: [Glacier, GlacierThumb],
  Electric: [Electric, ElectricThumb],
  Mist: [Mist, MistThumb],
  FrontPage: [FrontPage, FrontPageThumb],
  Ridge: [Ridge, RidgeThumb],
  Orbit: [Orbit, OrbitThumb],
};
export function sample(key: string, small = false) {
  return new URL((samples[key] ?? samples.Midnight)[Number(small)], import.meta.url).href;
}

// Broadcast uses a separate loopback origin. Pass only the UI colors in a URL
// fragment, so neither the station nor any private preferences leave the viewer.
export function broadcastLink() {
  const data = (window as Window & { __hookechoTheme?: Catalog }).__hookechoTheme;
  const row = data?.themes.find(([key]) => key === data.current);
  if (!row || row[0] === "Midnight") return "/broadcast/";
  return "/broadcast/#ink=" + row[3].map(c => c.slice(1, 7)).join(",");
}

export function ThemeButton({ className, style, label }: {
  className: string; style?: React.CSSProperties; label?: boolean;
}) {
  return <button className={className} style={style} aria-label="Choose theme"
    title="Choose theme and basemap" aria-haspopup="dialog"
    onClick={() => window.dispatchEvent(new Event("show-radar-themes"))}>
    <Palette size={16} />{label && "Themes"}
  </button>;
}

export function ThemePicker({command}: {command: RadarDock}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [catalog, setCatalog] = useState<Catalog>();
  useLayoutEffect(() => {
    const open = () => {
      const data = (window as Window & { __hookechoTheme?: Catalog }).__hookechoTheme;
      if (data) setCatalog(data);
    };
    window.addEventListener("show-radar-themes", open);
    return () => window.removeEventListener("show-radar-themes", open);
  }, []);
  useLayoutEffect(() => {
    if (!catalog) return;
    dialog.current?.showModal();
    dialog.current?.querySelector<HTMLButtonElement>('[aria-pressed="true"]')?.focus();
  }, [catalog]);
  if (!catalog) return null;
  return <dialog ref={dialog} className="rr-theme-picker" aria-label="Radar themes"
    onClose={() => setCatalog(undefined)}
    onClick={e => { if (e.target === e.currentTarget) dialog.current?.close(); }}>
    <section>
      <header>
        <div><h2>Radar themes</h2>
          <p>Choose a map and matching controls. Radar and warning colors stay the same.</p>
        </div>
        <button aria-label="Close themes" onClick={() => dialog.current?.close()}><X size={19} /></button>
      </header>
      <div className="rr-samples">
        {catalog.themes.map(([key, name, mood, [bg, surface, text, accent, , selected]], index) => (
          <button key={key} title={mood} aria-pressed={key === catalog.current}
            style={{background: bg, color: text}}
            onClick={() => { command("theme", index); dialog.current?.close(); }}>
            <img src={sample(key, true)} alt="" />
            <span style={{background: surface}}>
              <i style={{background: selected || accent}} />
              {name}
              {key === "Midnight" && <small>Default</small>}
              {key === catalog.current && <Check size={15} style={{color:selected || accent}} />}
            </span>
          </button>
        ))}
      </div>
      <footer>KFWS · Dallas archive · Oct 20, 2019 <span>USGS · OpenMapTiles · © OpenStreetMap</span></footer>
    </section>
  </dialog>;
}

