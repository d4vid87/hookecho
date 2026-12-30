import { mountWindow } from './window-flex.mjs';

// Each group has one home. Compact layouts keep the toolbars in the shell
// and dock the open inspector beside the scene. A user-arranged workspace
// docks the same groups, including the original canvas, via the shared adapter.
export function arrange($, cancelGesture, cancelDrawing) {
  const owner = window.frameElement?.liveVolume ? window.parent : window;
  const live = !!window.frameElement?.liveVolume;
  const panels = { profile: $('inspector'), looks: $('looks'), ...(live ? { trends: $('trends') } : {}) };
  const buttons = { profile: $('profileToggle'), looks: $('appearance'), trends: $('trendOpen') };
  const elements = {
    stage: $('stage'),
    views: $('views'),
    scan: $('scanInfo'),
    camera: document.querySelector('.zoom'),
    tools: $('controls'),
    legend: document.querySelector('.legend'),
    ...panels,
    ...(live ? { products: $('products') } : {}),
  };
  const labels = {
    stage: 'Storm volume',
    views: 'Views',
    scan: 'Scans',
    camera: 'Camera',
    profile: 'Profile',
    legend: 'Scale',
    tools: 'Slice & height',
    looks: 'Display',
    products: 'Products',
    trends: 'Trends',
  };
  const marks = new Map();
  const session = new Map();
  const positions = {
    camera: ['Camera', 'Right', 'Left'],
    views: ['View selector', 'Header', 'Below'],
    products: ['Products', 'Header', 'Below'],
    tools: ['Analysis bar', 'Below', 'Above'],
    legend: ['Color scale', 'Last', 'First'],
    panel: ['Display', 'Right', 'Left'],
    profile: ['Echo profile', 'Auto', 'Left', 'Right'],
    height: ['Scene height', 'Auto', '60%', '80%'],
  };
  let key,
    saved,
    draft,
    workspace,
    active,
    editing = false,
    custom = false,
    dirty = false;
  let trends;
  const scroll = new Map();
  const home = ['views', 'scan', 'camera', 'tools', 'legend', ...(live ? ['products'] : [])];
  let returned = [];
  // The renderer has one fixed tab. Other groups can live in a split or
  // return to their compact home without resetting the entire arrangement.
  function without(node, id) {
    if (node.children) {
      const children = node.children.map((n) => without(n, id)).filter(Boolean);
      return children.length ? { ...node, children } : null;
    }
    const tabs = node.tabs.filter((tab) => tab !== id);
    const selected = Math.max(0, tabs.indexOf(node.tabs[node.selected]));
    return tabs.length ? { ...node, tabs, selected } : null;
  }
  function canReturn() {
    const id = $('moveGroup').value;
    $('moveTo').querySelector('[value=home]').disabled = !home.includes(id) || returned.includes(id);
  }
  const lower = matchMedia('(max-width: 900px) and (min-height: 490px)');
  const size = { side: 320, bottom: 0.46 };
  const edit = $('editVolume');
  const stack = (w, ...tabs) => ({ w, tabs, selected: 0 });
  const row = (w, ...children) => ({ w, children });
  function initial() {
    const stage = stack(76, 'stage');
    const products = live ? ['products'] : [];
    const details = Object.keys(panels);
    if (innerWidth < 760)
      return row(
        100,
        row(100, stage, stack(24, 'views', 'scan', ...products, 'tools', 'camera', 'legend', ...details)),
      );
    return row(
      100,
      row(76, stack(14, 'scan', ...products), stage, stack(17, 'tools'), stack(10, 'legend')),
      row(24, stack(15, 'views'), stack(15, 'camera'), stack(70, ...details)),
    );
  }

  for (const id of ['views', 'products']) {
    const mark = document.createComment(id);
    $(id).before(mark);
    marks.set(id, mark);
  }
  for (const id of Object.keys(elements)) {
    if (id !== 'stage') $('moveGroup').add(new Option(labels[id], id));
  }
  $('moveGroup').onchange = canReturn;
  $('moveTo').onchange = (e) => {
    const id = $('moveGroup').value;
    if (e.target.value === 'home') {
      mount({ returned: [...returned, id] }, without(draft, id));
    } else {
      if (returned.includes(id)) {
        const tree = { ...draft, children: [...draft.children, stack(15, id)] };
        mount({ returned: returned.filter((x) => x !== id) }, tree);
      }
      workspace?.move(id, e.target.value);
    }
    e.target.selectedIndex = 0;
  };
  for (const [name, [title, ...choices]] of Object.entries(positions)) {
    const label = document.createElement('label');
    const select = document.createElement('select');
    select.id = 'place-' + name;
    for (const choice of choices) select.add(new Option(choice));
    select.onchange = () => {
      dirty = true;
      $('layoutStatus').textContent = 'Preview · Save to keep this layout';
      mount(readPositions());
    };
    label.append(title, select);
    if (name === 'products' && !live) label.hidden = true;
    $('placement').append(label);
  }
  function readPositions() {
    return Object.fromEntries(Object.keys(positions).map((k) => [k, $('place-' + k).selectedIndex]));
  }
  function apply(prefs) {
    for (const name of Object.keys(positions)) {
      const select = $('place-' + name);
      const index = prefs[name];
      select.selectedIndex = Number.isInteger(index) && index >= 0 && index < select.length ? index : 0;
      document.body.classList.toggle('place-' + name, select.selectedIndex > 0);
      if (marks.has(name)) {
        if (select.selectedIndex) $('volumeDock').append($(name));
        else marks.get(name).after($(name));
      }
    }
    document.querySelector('main').style.height = ['', '60dvh', '80dvh'][$('place-height').selectedIndex];
  }
  function reveal(ids) {
    for (const [id, panel] of Object.entries(panels)) {
      const visible = ids.includes(id);
      buttons[id].setAttribute('aria-expanded', visible);
      if (panel.hidden === !visible) continue;
      panel.hidden = !visible;
      if (id === 'trends') trends?.(visible);
    }
  }
  function mount(prefs, tree = null) {
    cancelGesture();
    const focused = document.activeElement;
    for (const [id, panel] of Object.entries(panels)) {
      if (panel.parentElement?.classList.contains('wf-slot') && !panel.hidden)
        scroll.set(id, panel.parentElement.scrollTop);
    }
    workspace?.destroy();
    custom = !!tree;
    document.body.classList.toggle('volume-flex', custom);
    apply(custom ? {} : prefs);
    const host = document.createElement('div');
    host.id = 'volumeWorkspace';
    $('workspaceMount').append(host);
    let inspector, left;
    returned =
      custom && Array.isArray(prefs.returned) ? home.filter((id) => prefs.returned.includes(id)) : [];
    canReturn();
    const docked = custom
      ? Object.fromEntries(Object.entries(elements).filter(([id]) => !returned.includes(id)))
      : { stage: elements.stage };
    if (!custom && active) {
      inspector = lower.matches ? 'bottom' : 'side';
      left =
        !lower.matches &&
        (active === 'profile' ? prefs.profile === 1 : active === 'looks' && prefs.panel === 1);
      const share = lower.matches ? size.bottom : Math.min(0.46, size.side / innerWidth);
      const pane = stack(share * 100, active);
      const stage = stack((1 - share) * 100, 'stage');
      docked[active] = panels[active];
      tree = left ? row(100, pane, stage) : row(100, stage, pane);
    }
    if (custom) active = null;
    draft = tree;
    try {
      workspace = mountWindow(
        host,
        docked,
        labels,
        tree ?? row(100, stack(100, 'stage')),
        editing && custom,
        (value) => {
          if (custom) draft = value;
          else if (inspector) {
            const [a, b] = value.children;
            const fraction = (left ? a : b).w / (a.w + b.w);
            if (lower.matches) size.bottom = fraction;
            else size.side = Math.max(280, Math.min(400, innerWidth * fraction));
          }
        },
        ['stage'],
        reveal,
        { inspector, lockStage: true },
      );
      if (inspector) host.classList.add('inspecting', inspector);
      for (const [id, top] of scroll) {
        const parent = panels[id].parentElement;
        if (parent?.classList.contains('wf-slot')) parent.scrollTop = top;
      }
    } catch (error) {
      host.remove();
      workspace = undefined;
      if (!custom) throw error;
      if (!editing) saved = {};
      $('moveGroup').disabled = $('moveTo').disabled = true;
      edit.title = 'Could not restore the saved layout. The default is in use.';
      return mount({});
    }
    if (focused?.isConnected && focused !== document.body) focused.focus({ preventScroll: true });
  }
  function persist(prefs) {
    saved = prefs;
    session.set(key, prefs);
    try {
      localStorage.setItem(key, JSON.stringify(prefs));
      $('layoutStatus').textContent = 'Layout saved on this device';
    } catch {
      $('layoutStatus').textContent = 'Storage unavailable · Applied for this session';
    }
  }
  function cancelPositions() {
    if (!dirty) return;
    dirty = false;
    $('layoutStatus').textContent = '';
    mount(saved, saved.flex);
  }
  function show(id, open) {
    if (!panels[id]) return;
    if (!open && panels[id].hidden) return;
    if (id !== 'looks' || !open) cancelPositions();
    if (custom) {
      if (open) workspace.select(id);
      else {
        // A pinned inspector cannot disappear from a saved split. Prefer
        // the other tab in the same group, or return focus to the scene.
        const find = (node) =>
          node.tabs ? (node.tabs.includes(id) ? node.tabs : null) : node.children.map(find).find(Boolean);
        const sibling = find(draft)?.find((other) => other !== id);
        if (sibling) workspace.select(sibling);
        else $('scene').focus();
      }
      return;
    }
    if ((!open && active !== id) || (open && active === id)) return;
    active = open ? id : null;
    mount(dirty ? readPositions() : saved);
    if (!open) buttons[id].focus({ preventScroll: true });
    else if (id === 'trends') $('trendClose').focus({ preventScroll: true });
  }
  function editMode(on, tree) {
    dirty = false;
    editing = on;
    const resetting = on && !tree;
    $('volumeEditHint').hidden = resetting;
    $('volumeResetHint').hidden = !resetting;
    $('moveGroup').disabled = $('moveTo').disabled = $('volumeDefault').disabled = resetting;
    active = null;
    edit.hidden = on;
    edit.setAttribute('aria-expanded', on);
    $('volumeEditing').hidden = !on;
    mount(on && !tree ? {} : saved, on ? tree : saved.flex);
    if (!on) restore();
  }
  edit.onclick = () => editMode(true, saved.flex ?? initial());
  $('volumeDone').onclick = () => {
    persist(custom ? { flex: draft, returned } : {});
    editMode(false);
  };
  $('volumeCancel').onclick = () => editMode(false);
  $('volumeDefault').onclick = () => editMode(true, null);
  $('positions').onclick = () => {
    editMode(false);
    if (custom) {
      dirty = true;
      mount({});
      $('layoutStatus').textContent = 'Saving control positions replaces your custom panel arrangement.';
    }
    show('looks', true);
    $('arrange').open = true;
  };
  $('layoutCancel').onclick = () => {
    cancelPositions();
    $('arrange').open = false;
  };
  $('layoutReset').onclick = () => {
    dirty = true;
    mount({});
    $('layoutStatus').textContent = 'Default layout · Save to keep';
  };
  $('layoutSave').onclick = () => {
    dirty = false;
    persist(readPositions());
  };

  document.addEventListener('keydown', (e) => {
    if (e.key !== 'Escape' || e.defaultPrevented || $('guide').open) return;
    if (cancelDrawing()) {
      /* Leave the workspace in place. */
    } else if (editing) editMode(false);
    else if (active) show(active, false);
    else return;
    e.stopImmediatePropagation();
  });
  function restore() {
    if (editing) return;
    const portrait = owner.innerHeight >= owner.innerWidth;
    const device = owner.matchMedia('(pointer: coarse)').matches
      ? Math.min(owner.innerWidth, owner.innerHeight) < 600
        ? 'Phone'
        : 'Tablet'
      : 'Desktop';
    const scope = device + ' · ' + (portrait ? 'portrait' : 'landscape');
    const base = 'hookecho-volume-layout-';
    const suffix = scope + (live ? '-live' : '');
    const next = base + 'v2-' + suffix;
    if (key === next) return;
    key = next;
    dirty = false;
    $('layoutScope').textContent = scope;
    $('layoutStatus').textContent = '';
    try {
      saved =
        session.get(key) ??
        JSON.parse(
          localStorage.getItem(key) ??
            localStorage.getItem(base + 'v1-' + suffix) ??
            localStorage.getItem(base + 'v1-' + scope),
        );
    } catch {
      saved = null;
    }
    if (!saved || typeof saved !== 'object') saved = {};
    mount(saved, saved.flex);
  }
  lower.onchange = () => {
    if (!custom && active) mount(dirty ? readPositions() : saved);
  };
  owner.addEventListener('resize', restore);
  window.addEventListener('pagehide', () => owner.removeEventListener('resize', restore), { once: true });
  restore();
  return {
    show,
    clearProfile() {
      // A pinned profile has its own empty state while a new volume loads.
      if (!custom) show('profile', false);
    },
    onTrends(callback) {
      trends = callback;
    },
  };
}
