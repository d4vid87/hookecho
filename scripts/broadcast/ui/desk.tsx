import { createRoot } from 'react-dom/client';
import { createPortal, flushSync } from 'react-dom';
import { memo, useLayoutEffect, useRef, useState, type CSSProperties } from 'react';

type Layout = { tools: string[]; products: string[]; tabs: string[]; other: string[] };
type Site = { id: string; city: string; state: string };
type Warning = {
  id: string;
  label: string;
  title: string;
  color: string;
  km: number;
  evidence: string;
  expires: number;
};
type Shot = { id: number; image: string; label: string; when: string; title: string };
type View = {
  product: string;
  site: string;
  scenario: string;
  compare: boolean;
  second: string;
  wipe: number;
  tilt: number;
  view: string;
  iso: boolean;
  angle: number;
  pitch: number;
  floor: number;
  slice: number;
  place: string;
  brand: string;
  headline: string;
  labels: boolean;
  polys: boolean;
  alt: boolean;
  side: string;
  focusId: string;
};
type Desk = {
  layout: Layout;
  opened: string[];
  tool: string;
  view: View;
  canTake: boolean;
  canRestore: boolean;
  canSave: boolean;
  canUndo: boolean;
  hasPreview: boolean;
  source: string;
  local: boolean;
  playing: boolean;
  angles: number[];
  index: number;
  scans: number;
  when: string;
  alerts: Warning[];
  failed: boolean;
  at: number;
  evidence: string;
  shots: Shot[];
  selected: number | null;
  sequence: 'idle' | 'preparing' | 'playing';
  recap: string;
  connecting: boolean;
};
type Actions = {
  tool(id: string): void;
  zoom(delta: number): void;
  erase(all: boolean): void;
  product(id: string): void;
  tab(id: string, collapse: boolean): void;
  step(by: number): void;
  loop(): void;
  scan(index: number): void;
  tilt(index: number): void;
  take(): void;
  back(): void;
  safe(): void;
  scenario(id: string): void;
  site(id: string): void;
  region(): void;
  compare(second?: string): void;
  volume(): void;
  change(patch: Partial<View>): void;
  follow(value: boolean): void;
  frame(id?: string): void;
  diagnose(): void;
  connect(): void;
  drop(): void;
  save(): void;
  cue(id?: number): void;
  run(): void;
  move(id: number, by: number): void;
  reports(): void;
  bind(index: number, name: string): void;
  reset(): void;
};
type Props = { state: Desk; actions: Actions };
type Options = {
  sites: Site[];
  commands: Record<string, string>;
  labels: Record<string, string>;
};

const icons: Record<string, string> = {
  pan: 'M12 2v20M2 12h20M9 5l3-3 3 3M9 19l3 3 3-3M5 9l-3 3 3 3M19 9l3 3-3 3',
  pen: 'M4 16 17 3l4 4L8 20l-6 2zM14 6l4 4',
  arrow: 'M4 20 20 4M6 4h14v14',
  circle: 'M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0',
  path: 'M4 16a2 2 0 1 0 0 4 2 2 0 0 0 0-4M6 16l2-2m3-2 2-2m3-2 5-5m-7 0h7v7',
  probe: 'M12 2v5m0 10v5M2 12h5m10 0h5M20 12a8 8 0 1 1-16 0 8 8 0 1 1 16 0M12 12h.1',
  track: 'M2 5h11a3 3 0 1 0-3-3M2 11h17a3 3 0 1 0-3-3M2 17h11a3 3 0 1 1-3 3',
  undo: 'M9 5l-6 6 6 6M3 11h11q7 0 7 8',
  clear: 'M3 6h18M9 6V3h6v3M6 6l1 15h10l1-15M10 10v7m4-7v7',
  warnings: 'M3 20h18c1 0 1-1.2.5-2L13 3a1 1 0 0 0-2 0L2.5 18c-.5.8-.5 2 .5 2ZM12 9v4m0 3v.3',
  radar: 'M22 12a10 10 0 1 1-10-10m6 10a6 6 0 1 1-6-6m0 6L21 3',
  graphics: 'M2 4h20v16H2zM6 14h9m-9 3h5',
  media: 'M2 6h13v12H2zM15 10l7-4v12l-7-4',
  depth: 'M2 7l10-5 10 5v10l-10 5-10-5zM2 7l10 5 10-5m-10 5v10',
  settings: 'M3 7h4m4 0h10M3 17h10m4 0h4M7 5h4v4H7zm6 10h4v4h-4z',
  take: 'M4 12h16m-7-7 7 7-7 7',
  rundown: 'M4 5h2v2H4zM4 11h2v2H4zM4 17h2v2H4zM10 6h11M10 12h11M10 18h11',
};
function Icon({ name }: { name: string }) {
  return (
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <path d={icons[name]} />
    </svg>
  );
}
const pressed = (value: boolean) => ({ 'aria-pressed': value, className: value ? 'on' : '' });

function Tools({ state, actions, labels }: Props & Pick<Options, 'labels'>) {
  const volume = state.view.product === 'VOLUME';
  return (
    <>
      {state.layout.tools.map((id) => (
        <button
          key={id}
          data-tool={id}
          title={labels[id]}
          {...pressed(state.tool === id)}
          onClick={() => actions.tool(id)}
        >
          <Icon name={id} />
          <span>{labels[id]}</span>
        </button>
      ))}
      <button
        id="undo"
        title="Undo last mark"
        disabled={!state.canUndo}
        onClick={() => actions.erase(false)}
      >
        <Icon name="undo" />
        <span>Undo</span>
      </button>
      <button
        id="clear"
        title="Clear marks"
        disabled={!state.canUndo}
        onClick={() => actions.erase(true)}
      >
        <Icon name="clear" />
        <span>Clear</span>
      </button>
      <button
        id="minus"
        title="Zoom out"
        aria-label="Zoom out"
        disabled={volume}
        onClick={() => actions.zoom(-0.6)}
      >
        −
      </button>
      <button
        id="plus"
        title="Zoom in"
        aria-label="Zoom in"
        disabled={volume}
        onClick={() => actions.zoom(0.6)}
      >
        +
      </button>
    </>
  );
}

const descriptions: Record<string, string> = {
  CC: 'Correlation coefficient',
  ZDR: 'Differential reflectivity',
  SW: 'Spectrum width',
  KDP: 'Specific differential phase',
};
function Products({ state, actions, labels }: Props & Pick<Options, 'labels'>) {
  return (
    <>
      <div className="label">Preview product</div>
      <div className="group products" id="products">
        {state.layout.products.map((id) => (
          <button
            key={id}
            data-product={id}
            title={descriptions[id]}
            {...pressed(state.view.product === id)}
            onClick={() => actions.product(id)}
          >
            {labels[id]}
          </button>
        ))}
      </div>
    </>
  );
}

// Scrubbing a slider should request a single scan/volume on commit, not one per pointer move.
function Slider({
  value,
  commit,
  ...props
}: {
  id: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  disabled?: boolean;
  'aria-label'?: string;
  commit(value: number): void;
}) {
  const ref = useRef<HTMLInputElement>(null);
  useLayoutEffect(() => {
    const el = ref.current!;
    const change = () => commit(el.valueAsNumber);
    el.addEventListener('change', change);
    return () => el.removeEventListener('change', change);
  }, [commit]);
  useLayoutEffect(() => {
    ref.current!.value = String(value);
  }, [value, props.max]);
  return <input type="range" {...props} ref={ref} defaultValue={value} />;
}

function Playback({ state, actions }: Props) {
  const { scans, index, playing } = state;
  return (
    <>
      <button
        id="prev"
        aria-label="Previous scan"
        title="Previous scan"
        disabled={!scans || index <= 0}
        onClick={() => actions.step(-1)}
      >
        ‹
      </button>
      <button
        id="loop"
        aria-label={playing ? 'Pause Preview' : 'Loop Preview'}
        title="Loop Preview"
        aria-pressed={playing}
        disabled={scans < 2}
        onClick={actions.loop}
      >
        {playing ? 'Ⅱ' : '▶'}
      </button>
      <button
        id="next"
        aria-label="Next scan"
        title="Next scan"
        disabled={index < 0 || index >= scans - 1}
        onClick={() => actions.step(1)}
      >
        ›
      </button>
      <Slider
        id="scan"
        aria-label="Scan"
        min={0}
        max={Math.max(0, scans - 1)}
        value={Math.max(0, index)}
        disabled={!scans || index < 0}
        commit={actions.scan}
      />
      <span id="when">{state.when}</span>
      <select
        id="tilt"
        aria-label="Tilt"
        value={state.view.tilt}
        disabled={!state.local}
        onChange={(e) => actions.tilt(+e.target.value)}
      >
        {state.angles.map((v, i) => (
          <option key={i} value={i}>
            {v.toFixed(1)}°
          </option>
        ))}
      </select>
    </>
  );
}

function Commands({ state, actions }: Props) {
  return (
    <>
      <button id="take" disabled={!state.canTake} onClick={actions.take}>
        Take to Program <Icon name="take" />
      </button>
      <button id="back" disabled={!state.canRestore} onClick={actions.back}>
        Restore previous
      </button>
      <button id="safe" onClick={actions.safe}>
        Standby
      </button>
    </>
  );
}

function Tabs({
  state,
  actions,
  labels,
  ids,
}: Props & Pick<Options, 'labels'> & { ids: string[] }) {
  return ids.map((id) => {
    const open = state.opened.includes(id);
    return (
      <button
        key={id}
        data-tab={id}
        aria-controls={id}
        aria-expanded={open}
        {...pressed(open)}
        onClick={() => actions.tab(id, open)}
      >
        <Icon name={id} />
        {labels[id]}
        {id === 'warnings' && (
          <span id="count">{state.failed || !state.hasPreview ? '—' : state.alerts.length}</span>
        )}
      </button>
    );
  });
}

function Warnings({ state, actions }: Props) {
  const { view, alerts, at, hasPreview, failed } = state;
  const notice = !hasPreview
    ? 'Waiting for source'
    : failed
      ? 'Warning data unavailable. Check the official feed.'
      : !alerts.length
        ? 'No matching polygons. Only tornado, severe storm and flash flood warnings are listed.'
        : '';
  return (
    <>
      <div className="line">
        <span id="zone">
          {view.site} / 240 km · {view.scenario === 'live' ? 'NWS' : 'IEM archive'}
        </span>
        <button id="frame" disabled={!alerts.length} onClick={() => actions.frame()}>
          Frame warning
        </button>
      </div>
      <div id="events" className={notice ? 'note' : ''} inert={!hasPreview}>
        {notice}
        {alerts.map((a) => (
          <button
            className={'event' + (a.id === view.focusId ? ' focus' : '')}
            key={a.id}
            style={{ '--hazard': a.color } as CSSProperties}
            title={a.label}
            onClick={() => actions.frame(a.id)}
          >
            <span>{a.title}</span>
            <span>{Math.max(1, Math.ceil((a.expires - at) / 60000))}m</span>
            <small>
              {a.label} · {a.evidence || 'NWS'}
            </small>
            <small>{Math.round(a.km)} km</small>
          </button>
        ))}
      </div>
      <div className="note" id="evidence">
        {state.evidence}
      </div>
      <div className="line quick">
        <button id="diagnose" disabled={!hasPreview} onClick={actions.diagnose}>
          Velocity + CC
        </button>
        <button id="storm" disabled={!hasPreview} onClick={() => actions.tool('path')}>
          Draw storm path
        </button>
      </div>
    </>
  );
}

const Stations = memo(function Stations({ sites }: Pick<Options, 'sites'>) {
  return sites.map((site) => (
    <option key={site.id} value={site.id}>
      {site.id} · {site.city}, {site.state}
    </option>
  ));
});
function Radar({ state, actions, sites }: Props & Pick<Options, 'sites'>) {
  const { view: v, local } = state;
  const volume = v.product === 'VOLUME';
  const live = v.scenario === 'live';
  return (
    <>
      <h3>
        <span id="source">{state.source}</span>
        <select
          id="scenario"
          className="right"
          aria-label="Data source"
          value={v.scenario}
          onChange={(e) => actions.scenario(e.target.value)}
        >
          <option value="dallas">Dallas • Replay</option>
          <option value="moore">Moore • Replay</option>
          <option value="studio" hidden={v.scenario !== 'studio'}>
            Studio • Replay
          </option>
          <option value="live">Live • Latest scans</option>
        </select>
      </h3>
      <div className="line">
        <select
          id="site"
          className="grow"
          aria-label="Station"
          value={v.site}
          disabled={!live}
          onChange={(e) => actions.site(e.target.value)}
        >
          <Stations sites={sites} />
        </select>
        <button id="region" onClick={actions.region}>
          Overview
        </button>
      </div>
      <div className="line">
        <button id="compare" {...pressed(v.compare)} onClick={() => actions.compare()}>
          Compare
        </button>
        <select
          id="second"
          aria-label="Comparison product"
          value={v.second}
          onChange={(e) => actions.compare(e.target.value)}
        >
          <option>VEL</option>
          <option>CC</option>
          <option>REF</option>
          <option>ZDR</option>
        </select>
        <Slider
          id="wipe"
          min={20}
          max={80}
          value={v.wipe * 100}
          disabled={!v.compare}
          aria-label="Comparison divider"
          commit={(n) => actions.change({ wipe: n / 100 })}
        />
        <button id="volume" {...pressed(volume)} onClick={actions.volume}>
          3D volume
        </button>
      </div>
      <div className="line" id="regional" hidden={!live}>
        <select
          className="grow"
          id="national"
          aria-label="Regional product"
          value={local || volume ? '' : v.product}
          onChange={(e) => actions.product(e.target.value || 'REF')}
        >
          <option value="">Regional products</option>
          <option value="MOSAIC">MRMS composite</option>
          <option value="HAIL">30 min MESH</option>
          <option value="ROT">30 min rotation</option>
          <option value="TYPE">Precip flag</option>
          <option value="SPC">SPC Day 1</option>
        </select>
        <label>
          <input
            type="checkbox"
            id="follow"
            defaultChecked
            onChange={(e) => actions.follow(e.target.checked)}
          />
          Auto refresh
        </label>
      </div>
    </>
  );
}

function Graphics({ state: { view: v }, actions }: Props) {
  return (
    <>
      <div className="line">
        <input
          id="place"
          maxLength={40}
          placeholder="Location"
          aria-label="Location"
          value={v.place}
          onChange={(e) => actions.change({ place: e.target.value })}
        />
        <input
          id="brand"
          maxLength={22}
          placeholder="Station"
          aria-label="Station brand"
          value={v.brand}
          onChange={(e) => actions.change({ brand: e.target.value })}
        />
      </div>
      <input
        id="headline"
        maxLength={60}
        placeholder="Custom headline"
        aria-label="Custom headline"
        value={v.headline}
        onChange={(e) => actions.change({ headline: e.target.value })}
      />
      <div className="line">
        <label>
          <input
            id="labels"
            type="checkbox"
            checked={v.labels}
            onChange={(e) => actions.change({ labels: e.target.checked })}
          />
          Lower third
        </label>
        <label>
          <input
            id="polys"
            type="checkbox"
            checked={v.polys}
            onChange={(e) => actions.change({ polys: e.target.checked })}
          />
          Warnings
        </label>
      </div>
      <div className="line">
        <label>
          <input
            id="alt"
            type="checkbox"
            checked={v.alt}
            onChange={(e) => actions.change({ alt: e.target.checked })}
          />
          Alternate palette
        </label>
        <select
          id="side"
          aria-label="Presenter space"
          value={v.side}
          onChange={(e) => actions.change({ side: e.target.value })}
        >
          <option value="">Full map</option>
          <option value="left">Presenter left</option>
          <option value="right">Presenter right</option>
        </select>
      </div>
    </>
  );
}

function Depth({ state: { view: v }, actions }: Props) {
  const flat = v.view !== '3d';
  return (
    <>
      <div className="line">
        <select
          id="view"
          aria-label="View"
          value={v.view}
          onChange={(e) => actions.change({ view: e.target.value })}
        >
          <option value="3d">Storm volume</option>
          <option value="top">Top</option>
          <option value="slice">Slice</option>
        </select>
        <label>
          <input
            type="checkbox"
            id="iso"
            checked={v.iso}
            disabled={flat}
            onChange={(e) => actions.change({ iso: e.target.checked })}
          />
          Isosurface
        </label>
      </div>
      <label>
        Cutoff
        <Slider
          min={15}
          max={65}
          id="floor"
          value={v.floor}
          commit={(floor) => actions.change({ floor })}
        />
        <span id="dbz">{v.floor} dBZ</span>
      </label>
      <label>
        Pitch
        <Slider
          min={0.12}
          max={1.45}
          step={0.01}
          id="pitch"
          value={v.pitch}
          disabled={flat}
          commit={(pitch) => actions.change({ pitch })}
        />
      </label>
      <label>
        Orbit
        <Slider
          min={-3.14}
          max={3.14}
          step={0.05}
          id="angle"
          value={v.angle}
          disabled={flat}
          commit={(angle) => actions.change({ angle })}
        />
      </label>
      <label>
        Slice S / N
        <Slider
          min={-39}
          max={39}
          id="slice"
          value={v.slice}
          disabled={v.view !== 'slice'}
          commit={(slice) => actions.change({ slice })}
        />
        <span id="km">{v.slice} km</span>
      </label>
      <button id="stage3" onClick={actions.volume}>
        Stage 3D
      </button>
    </>
  );
}

const Cameras = memo(function Cameras({
  actions,
  connecting,
}: Pick<Props, 'actions'> & { connecting: boolean }) {
  return (
    <>
      <div id="feeds">
        {[1, 2].map((n) => (
          <div key={n}>
            <div className="line">
              <input placeholder={'Video ' + n + ' • HTTPS'} aria-label={'Video ' + n + ' URL'} />
              <input placeholder="Place & credit" aria-label={'Credit ' + n} />
            </div>
            <label>
              <input type="checkbox" /> Cleared for broadcast
            </label>
          </div>
        ))}
      </div>
      <button id="connect" disabled={connecting} onClick={actions.connect}>
        Cue cameras
      </button>{' '}
      <button id="drop" onClick={actions.drop}>
        Map only
      </button>
      <div className="note">
        Use rights-cleared HTTPS video with CORS. Feeds are muted and delay is unknown. Uncheck
        clearance to remove the feed. Verify the location and timing before Take.
      </div>
    </>
  );
});

const Settings = memo(function Settings({
  actions,
  bindings,
  commands,
}: Pick<Props, 'actions'> & Pick<Options, 'commands'> & { bindings: string[] }) {
  return (
    <>
      <h3>Keyboard &amp; Stream Deck</h3>
      <p>
        Assign a System Hotkey in Stream Deck with the same key combination. Keep this desk focused.
      </p>
      <div id="bindings">
        {bindings.map((name, i) => (
          <label key={i}>
            Shift + {i + 1}
            <select value={name} onChange={(e) => actions.bind(i, e.target.value)}>
              {Object.entries(commands).map(([id, text]) => (
                <option key={id} value={id}>
                  {text}
                </option>
              ))}
            </select>
          </label>
        ))}
      </div>
      <button id="resetKeys" onClick={actions.reset}>
        Reset shortcuts
      </button>
    </>
  );
});

const Rundown = memo(function Rundown({
  shots,
  selected,
  sequence,
  canSave,
  recap,
  actions,
}: Pick<Desk, 'shots' | 'selected' | 'sequence' | 'canSave' | 'recap'> & Pick<Props, 'actions'>) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <div className="line">
        <button
          id="library"
          aria-expanded={open}
          aria-controls="rundown"
          onClick={() => setOpen(!open)}
        >
          <Icon name="rundown" />
          Rundown <span id="total">{shots.length}</span>{' '}
          <span id="chevron">{open ? '⌃' : '⌄'}</span>
        </button>
        <button id="cue" disabled={!shots.length} onClick={() => actions.cue()}>
          Cue next
        </button>
        <button
          id="run"
          {...pressed(sequence !== 'idle')}
          disabled={shots.length < 2}
          title="Run saved shots of the same replay volume on Program, five seconds each"
          onClick={actions.run}
        >
          {{ idle: 'Play shots', preparing: 'Cancel cue', playing: 'Stop shots' }[sequence]}
        </button>
        <button
          id="save"
          disabled={!canSave}
          onClick={() => {
            setOpen(true);
            actions.save();
          }}
        >
          ＋ Save shot
        </button>
      </div>
      <div id="rundown" hidden={!open}>
        <p>
          Choose a shot for Preview. Play shots switches Program every five seconds using one replay
          volume.
        </p>
        <div id="list">
          {shots.map(({ id, image, label, when, title }, i) => (
            <div className="card" key={id}>
              <button
                className={'shot' + (selected === id ? ' on' : '')}
                aria-pressed={selected === id}
                title={title}
                onClick={() => actions.cue(id)}
              >
                <img alt="" src={image} />
                <span>{label}</span>
                <small>{when}</small>
              </button>
              <div className="line">
                <button
                  className="earlier"
                  disabled={i === 0}
                  aria-label="Move earlier"
                  onClick={() => actions.move(id, -1)}
                >
                  ←
                </button>
                <button
                  className="later"
                  disabled={i === shots.length - 1}
                  aria-label="Move later"
                  onClick={() => actions.move(id, 1)}
                >
                  →
                </button>
                <button className="remove" onClick={() => actions.move(id, 0)}>
                  Remove
                </button>
              </div>
            </div>
          ))}
        </div>
        <div id="notes">
          <div>
            <label htmlFor="private">Private notes</label>
            <textarea id="private" placeholder="Private rundown • stays on this desk" rows={5} />
          </div>
          <div>
            <button id="reports" onClick={actions.reports}>
              Local storm reports
            </button>
            <div id="recap" className="note">
              {recap}
            </div>
          </div>
        </div>
      </div>
    </>
  );
});

// The editor moves portal hosts, never React's children. Neither monitor is inside the root.
export function mountDesk(actions: Actions, options: Options) {
  const root = createRoot(document.getElementById('deskControls')!);
  const host = (id: string) => document.getElementById(id)!;
  return (state: Desk, bindings: string[]) => {
    const props = { state, actions };
    // Availability and hotkey targets must be current before returning to the operator.
    flushSync(() =>
      root.render(
        <>
          {createPortal(<Tools {...props} labels={options.labels} />, host('tools'))}
          {createPortal(<Products {...props} labels={options.labels} />, host('productGroup'))}
          {createPortal(<Playback {...props} />, host('playback'))}
          {createPortal(<Commands {...props} />, host('commands'))}
          {(['tabs', 'other'] as const).map((key) =>
            createPortal(
              <Tabs {...props} ids={state.layout[key]} labels={options.labels} />,
              host(key === 'tabs' ? 'tabs' : 'extraTabs'),
              key,
            ),
          )}
          {createPortal(<Warnings {...props} />, host('warnings'))}
          {createPortal(<Radar {...props} sites={options.sites} />, host('radar'))}
          {createPortal(<Graphics {...props} />, host('graphics'))}
          {createPortal(<Depth {...props} />, host('depth'))}
          {createPortal(<Cameras actions={actions} connecting={state.connecting} />, host('media'))}
          {createPortal(
            <Settings actions={actions} bindings={bindings} commands={options.commands} />,
            host('settings'),
          )}
          {createPortal(
            <Rundown
              actions={actions}
              shots={state.shots}
              selected={state.selected}
              sequence={state.sequence}
              canSave={state.canSave}
              recap={state.recap}
            />,
            host('shots'),
          )}
        </>,
      ),
    );
  };
}
export { mountWindow } from './window-flex';
