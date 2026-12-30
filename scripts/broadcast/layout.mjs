import { directEditor } from './direct.mjs';

// The layout document contains positions only. Runtime state stays on the live desk.
export function midnight(mode) {
  return {
    version: 1,
    share: mode === 'director' ? 50 : 67,
    reverse: false,
    preview: ['tools', 'products', 'playback'],
    program: ['panels', 'extra'],
    bottom: ['shots'],
    tabs: ['warnings', 'radar', 'graphics', 'media', 'depth', 'settings'],
    other: [],
    tools: ['pan', 'pen', 'arrow', 'circle', 'path', 'probe', 'track'],
    products: ['REF', 'VEL', 'CC', 'ZDR', 'SW', 'KDP'],
  };
}
const sections = {
  groups: { preview: 'Below Preview', program: 'Below Program', bottom: 'Full width' },
  tabs: { tabs: 'Panel A', other: 'Panel B' },
  tools: { tools: 'Drawing tools' },
  products: { products: 'Products' },
};
export const labels = {
  tools: 'Drawing tools',
  products: 'Products',
  playback: 'Playback',
  panels: 'Panel A',
  extra: 'Panel B',
  shots: 'Rundown',
  warnings: 'Warnings',
  radar: 'Radar',
  graphics: 'Graphics',
  media: 'Cameras',
  depth: '3D',
  settings: 'Settings',
  pan: 'Pan',
  pen: 'Draw',
  arrow: 'Arrow',
  circle: 'Circle',
  path: 'Path',
  probe: 'Probe',
  track: 'Motion',
  REF: 'Reflectivity',
  VEL: 'Velocity',
  CC: 'Correlation',
  ZDR: 'ZDR',
  SW: 'SW',
  KDP: 'KDP',
};
const monitorIds = ['preview', 'program'];
const widgets = ['tools', 'products', 'playback', 'shots'];
function validTree(root) {
  const ids = new Set([...monitorIds, ...widgets, ...midnight().tabs]);
  function visit(node, depth) {
    if (!node || depth > 16 || !Number.isFinite(node.w) || node.w <= 0 || node.w > 1e6) return false;
    if (Array.isArray(node.children))
      return Object.keys(node).length === 2 && node.children.length && node.children.every(n => visit(n, depth + 1));
    return depth && Object.keys(node).length === 3 && Array.isArray(node.tabs) &&
      Number.isInteger(node.selected) && node.selected >= 0 && node.selected < node.tabs.length &&
      node.tabs.every(id => ids.delete(id) && (!monitorIds.includes(id) || node.tabs.length === 1));
  }
  return visit(root, 0) && !ids.size;
}
function workspaceTree(layout, opened) {
  const group = (w, ...tabs) => ({ w, tabs, selected: Math.max(0, tabs.findIndex(id => opened.includes(id))) });
  const column = (name, w) => {
    const children = [group(name === 'preview' ? 66 : 51, name)];
    for (const id of layout[name]) {
      if (id === 'panels') children.push(group(49, ...layout.tabs));
      else if (id === 'extra') {
        if (layout.other.length) children.push(group(40, ...layout.other));
      } else children.push(group(id === 'products' ? 14 : 10, id));
    }
    return { w, children };
  };
  const cols = [column('preview', layout.share), column('program', 100 - layout.share)];
  if (layout.reverse) cols.reverse();
  const bottom = column('bottom', 100).children.slice(1);
  return { w: 100, children: [{ w: 100, children: [{ w: 90, children: cols }, ...bottom] }] };
}
export function validLayout(value) {
  const base = midnight();
  if (
    value?.version !== 1 ||
    typeof value.reverse !== 'boolean' ||
    !Number.isInteger(value.share) ||
    value.share < 35 ||
    value.share > 75 ||
    !value.tabs?.length ||
    Object.keys(value).some((key) => key !== 'sizes' && key !== 'flex' && !Object.hasOwn(base, key))
  )
    return false;
  if (Object.hasOwn(value, 'flex') && !validTree(value.flex)) return false;
  if (Object.hasOwn(value, 'sizes')) {
    const sizes = value.sizes;
    if (!sizes || typeof sizes !== 'object' || Array.isArray(sizes)) return false;
    const groups = [...base.preview, ...base.program, ...base.bottom];
    for (const [id, box] of Object.entries(sizes)) {
      if (
        !groups.includes(id) ||
        !box ||
        Object.keys(box).length !== 2 ||
        !Number.isInteger(box.width) ||
        box.width < 20 ||
        box.width > 100 ||
        !Number.isInteger(box.height) ||
        (box.height !== 0 && (box.height < 48 || box.height > 1200))
      )
        return false;
    }
  }
  return Object.values(sections).every((section) => {
    const keys = Object.keys(section);
    if (!keys.every((k) => Array.isArray(value[k]))) return false;
    const items = keys.flatMap((k) => value[k]),
      expected = keys.flatMap((k) => base[k]);
    return items.length === expected.length && expected.every((item) => items.includes(item));
  });
}
export function move(layout, from, item, to, index) {
  const next = structuredClone(layout);
  next[from].splice(next[from].indexOf(item), 1);
  next[to].splice(index, 0, item);
  return validLayout(next) ? next : layout;
}
const $ = (id) => document.getElementById(id);
const all = (selector) => Array.from(document.querySelectorAll(selector));
const equal = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const title = (mode) => (mode === 'director' ? 'Director' : 'Presenter');
async function request(mode, store) {
  const headers = { 'X-HookEcho-Layout': '1' };
  if (store) headers['Content-Type'] = 'application/json';
  const response = await fetch('/layouts?mode=' + mode, {
    headers,
    method: store ? 'POST' : 'GET',
    body: JSON.stringify(store),
    signal: AbortSignal.timeout(5000),
  });
  if (response.status === 409) return null;
  if (!response.ok) throw Error('Layout storage unavailable');
  return response.json();
}
function button(label, action) {
  const b = document.createElement('button');
  b.textContent = label;
  b.onclick = action;
  return b;
}
export function createDeskEditor({ mountWindow, openTabs, arrangeControls, cancelDrag, msg, playingShots }) {
  const screens = document.querySelector('.screens'),
    divider = $('deskDivider'),
    options = $('deskOptions'),
    nameDialog = $('nameDesk'),
    picker = $('savedDesk');
  const groups = {
    tools: $('tools'),
    products: $('productGroup'),
    playback: document.querySelector('.playback'),
    panels: $('panelGroup'),
    extra: $('extraGroup'),
    shots: document.querySelector('.shots'),
  };
  let mode,
    store,
    active,
    draft,
    selected,
    section,
    previousTabs,
    drag,
    resize,
    loading = 0,
    saving = false,
    copy = false;
  const undo = [],
    redo = [];
  const note = (text) => {
    $('deskNote').textContent = text;
  };
  const direct = directEditor({
    groups,
    labels,
    areas: sections.groups,
    move,
    size,
    change,
    getDraft: () => draft,
    busy: () => saving || !!resize,
  });
  function size(layout) {
    screens.classList.toggle('reversed', layout.reverse);
    screens.classList.toggle('sized', layout.share !== midnight(mode).share);
    screens.style.setProperty('--pv', layout.share + 'fr');
    screens.style.setProperty('--pg', 100 - layout.share + 'fr');
    divider.setAttribute('aria-valuenow', layout.share);
    if ($('deskShare')) {
      $('deskShare').value = layout.share;
      $('shareValue').textContent = layout.share + '%';
    }
  }
  let workspace;
  function unmount() {
    workspace?.destroy();
    workspace = undefined;
    screens.hidden = false;
  }
  function dock(layout, opened) {
    const elements = { preview: screens.querySelector('.preview'), program: screens.querySelector('.program') };
    for (const id of widgets) elements[id] = groups[id];
    for (const id of midnight().tabs) {
      elements[id] = $(id);
      $(id).inert = !!draft;
    }
    const host = document.createElement('div');
    host.id = 'broadcastWorkspace';
    screens.before(host);
    screens.hidden = true;
    const tree = layout.flex ?? workspaceTree(layout, opened);
    workspace = mountWindow(host, elements, { ...labels, preview: 'Preview', program: 'Program' },
      tree, !!draft, flex => {
        if (!draft || saving || !validTree(flex)) return;
        undo.push({ layout: draft, selected });
        if (undo.length > 50) undo.shift();
        redo.length = 0;
        draft = { ...draft, flex };
        $('undoDesk').disabled = false;
        $('redoDesk').disabled = true;
      }, monitorIds);
  }
  function render(layout, opened = openTabs(), restore = false) {
    unmount();
    direct.clear();
    size(layout);
    for (const area of Object.keys(sections.groups)) {
      for (const key of layout[area]) $(area + 'Dock').append(groups[key]);
    }
    for (const [key, bar] of [
      ['tabs', 'tabs'],
      ['other', 'extraTabs'],
    ]) {
      const aside = $(bar).parentElement;
      for (const id of layout[key]) { $(id).inert = false; aside.append($(id)); }
      aside.hidden = !layout[key].length;
    }
    arrangeControls(layout, opened, restore);
    if (draft ? section === 'workspace' || (layout.flex && ['tools', 'products', 'files'].includes(section)) : layout.flex) return dock(layout, opened);
    direct.mount(layout, !$('deskEditor').hidden);
  }
  function presets() {
    picker.replaceChildren(
      new Option('Midnight', '-1'),
      ...store.presets.map((p, i) => new Option(p.name, i)),
    );
    if (selected === null) picker.add(new Option('Unsaved copy', '-2'));
    picker.value = selected === null ? '-2' : String(selected);
  }
  function editing(on) {
    $('deskEditor').hidden = divider.hidden = !on;
    $('editDesk').setAttribute('aria-expanded', on);
    $('editDesk').classList.toggle('on', on);
    document.body.classList.toggle('editingDesk', on);
    $('arm').inert = on && !document.body.classList.contains('armed');
    for (const b of all('[data-layout]')) b.disabled = on;
    for (const el of all('#pv,#refresh,#take,#back')) el.inert = on;
    for (const group of Object.values(groups)) group.inert = on;
    if (!on) {
      cancelDivider();
      direct.dismiss();
      draft = drag = resize = null;
      options.replaceChildren();
      undo.length = redo.length = 0;
      $('editDesk').focus();
    }
  }
  function cancel() {
    if (saving) return;
    editing(false);
    render(active, previousTabs, true);
  }
  $('editDesk').onclick = () => {
    if (draft) return cancel();
    cancelDrag();
    previousTabs = openTabs();
    draft = active;
    selected = store.active ?? -1;
    undo.length = redo.length = 0;
    $('deskHeading').textContent = title(mode) + ' layout';
    editing(true);
    section = undefined;
    show('workspace');
    picker.focus();
  };
  $('cancelDesk').onclick = cancel;
  $('resetDesk').onclick = () => change(midnight(mode), -1);
  picker.onchange = () => {
    const i = Number(picker.value);
    if (i >= -1) change(store.presets[i]?.layout ?? midnight(mode), i);
  };
  function setDraft(entry) {
    const focused = document.activeElement;
    const label = options.contains(focused) && focused.getAttribute('aria-label');
    draft = entry.layout;
    selected = entry.selected;
    render(draft);
    show(section);
    if (label) {
      const replacement = all('#deskOptions [aria-label]').find(
        (b) => b.getAttribute('aria-label') === label,
      );
      if (replacement?.disabled)
        replacement.parentElement.querySelector('button:enabled,select:enabled')?.focus();
      else replacement?.focus();
    }
  }
  function change(layout, index = selected) {
    // Position shortcuts rebuild the tree from the new monitor/group locations.
    if (layout.flex && equal(layout.flex, draft.flex) && index === selected &&
        ['share', 'reverse', 'preview', 'program', 'bottom', 'tabs', 'other'].some(k => !equal(layout[k], draft[k]))) {
      layout = { ...layout, flex: workspaceTree(layout, openTabs()) };
    }
    if (equal(layout, draft) && index === selected) {
      if (section === 'files') show(section);
      return size(draft);
    }
    undo.push({ layout: draft, selected });
    if (undo.length > 50) undo.shift();
    redo.length = 0;
    setDraft({ layout, selected: index });
  }
  function step(from, to) {
    if (!from.length) return;
    to.push({ layout: draft, selected });
    setDraft(from.pop());
  }
  $('undoDesk').onclick = () => step(undo, redo);
  $('redoDesk').onclick = () => step(redo, undo);
  window.addEventListener(
    'keydown',
    (e) => {
      if (!draft || saving || document.querySelector('dialog[open]')) return;
      if (e.key === 'Escape') {
        e.stopImmediatePropagation();
        e.preventDefault();
        if (!cancelDivider() && !direct.dismiss()) cancel();
      } else if (
        (e.ctrlKey || e.metaKey) &&
        e.key.toLowerCase() === 'z' &&
        !e.target.closest('.deskInspector input')
      ) {
        e.preventDefault();
        $(e.shiftKey ? 'redoDesk' : 'undoDesk').click();
      }
    },
    true,
  );
  const commitShare = (share) => change({ ...draft, share: Math.max(35, Math.min(75, share)) });
  divider.onpointerdown = (e) => {
    if (e.button !== 0 || !e.isPrimary || resize || !draft || saving) return;
    divider.setPointerCapture(e.pointerId);
    resize = { id: e.pointerId, share: draft.share };
  };
  divider.onpointermove = (e) => {
    if (resize?.id !== e.pointerId) return;
    const rect = screens.getBoundingClientRect();
    const gap = parseFloat(getComputedStyle(screens).columnGap);
    const width = draft.reverse ? rect.right - e.clientX : e.clientX - rect.left;
    resize.share = Math.max(
      35,
      Math.min(75, Math.round((100 * (width - gap / 2)) / (rect.width - gap))),
    );
    size({ ...draft, share: resize.share });
  };
  divider.onpointerup = (e) => {
    if (resize?.id !== e.pointerId) return;
    const { share } = resize;
    resize = null;
    commitShare(share);
  };
  function cancelDivider() {
    if (!resize) return false;
    const { id } = resize;
    resize = null;
    if (divider.hasPointerCapture(id)) divider.releasePointerCapture(id);
    size(draft);
    return true;
  }
  divider.onlostpointercapture = (e) => {
    if (resize?.id === e.pointerId) cancelDivider();
  };
  window.addEventListener('blur', cancelDivider);
  window.addEventListener('resize', cancelDivider);
  divider.ondblclick = () => commitShare(50);
  divider.onkeydown = (e) => {
    if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(e.key)) return;
    e.preventDefault();
    commitShare(
      e.key === 'Home'
        ? 35
        : e.key === 'End'
          ? 75
          : draft.share + (e.key === 'ArrowLeft' ? -1 : 1) * (draft.reverse ? -1 : 1),
    );
  };
  function monitors() {
    options.innerHTML =
      '<label for="deskShare">Preview width</label><input type="range" min="35" max="75" id="deskShare"><output id="shareValue" for="deskShare"></output>';
    options.append(
      button('Equal widths', () => commitShare(50)),
      button('Swap sides', () => change({ ...draft, reverse: !draft.reverse })),
    );
    const input = $('deskShare');
    size(draft);
    input.oninput = () => size({ ...draft, share: input.valueAsNumber });
    input.onchange = () => {
      commitShare(input.valueAsNumber);
      $('deskShare').focus();
    };
    note(
      matchMedia('(max-width:780px)').matches
        ? 'Monitors stack on small screens. Width and side apply on wider screens.'
        : 'Click for options · Drag titles to move panels, corners to resize, buttons to reorder or a monitor to swap sides.',
    );
  }
  function arrange() {
    const areas = Object.entries(sections[section]);
    for (const [key, label] of areas) {
      const row = document.createElement('div');
      row.className = 'deskRow';
      const heading = document.createElement('strong');
      heading.textContent = label;
      row.append(heading);
      const drop = (el, index) => {
        el.ondragover = (e) => {
          if (drag) e.preventDefault();
        };
        el.ondrop = (e) => {
          if (!drag) return;
          e.preventDefault();
          e.stopPropagation();
          change(move(draft, drag.key, drag.id, key, index));
          drag = null;
        };
      };
      drop(row, draft[key].length);
      draft[key].forEach((id, i) => {
        const item = document.createElement('div');
        item.className = 'deskItem';
        item.draggable = true;
        item.ondragstart = (e) => {
          drag = { key, id };
          e.dataTransfer.setData('text/plain', labels[id]);
        };
        item.ondragend = () => {
          drag = null;
        };
        drop(item, i);
        const name = document.createElement('span');
        name.textContent = labels[id];
        item.append(name);
        for (const [step, arrow] of [
          [-1, '‹'],
          [1, '›'],
        ]) {
          const b = button(arrow, () => change(move(draft, key, id, key, i + step)));
          b.disabled = !draft[key][i + step];
          b.title = 'Move ' + labels[id] + (step < 0 ? ' earlier' : ' later');
          b.setAttribute('aria-label', b.title);
          item.append(b);
        }
        if (areas.length > 1) {
          const select = document.createElement('select');
          select.setAttribute('aria-label', 'Move ' + labels[id] + ' to');
          for (const [k, l] of areas) select.add(new Option(l, k));
          select.value = key;
          select.disabled = key === 'tabs' && draft.tabs.length === 1;
          select.onchange = () =>
            change(move(draft, key, id, select.value, draft[select.value].length));
          item.append(select);
        }
        row.append(item);
      });
      options.append(row);
    }
    note(
      section === 'tabs'
        ? 'Move a tab to Panel B to show two panels at once. Keep at least one tab in Panel A.'
        : section === 'groups'
          ? 'Drag groups or choose a location. Panel B appears when it has tabs.'
          : 'Drag to reorder or use the arrows.',
    );
  }
  function files() {
    const upload = document.createElement('input');
    upload.type = 'file';
    upload.accept = '.json,application/json';
    upload.hidden = true;
    upload.onchange = async () => {
      const file = upload.files[0];
      if (!file) return;
      try {
        if (file.size > 32768) throw Error();
        const data = JSON.parse(await file.text());
        if (!validLayout(data)) throw Error();
        if (!draft || !upload.isConnected) return;
        change(data, null);
        note('Imported for review. Save layout to use this copy.');
      } catch {
        note('Invalid layout file. Your draft is unchanged.');
      }
      upload.value = '';
    };
    options.append(
      upload,
      button('Import layout', () => upload.click()),
      button('Export layout', () => {
        const a = document.createElement('a');
        a.href = URL.createObjectURL(
          new Blob([JSON.stringify(draft, null, 2)], { type: 'application/json' }),
        );
        a.download = 'hookecho-' + mode + '-layout.json';
        a.click();
        setTimeout(() => URL.revokeObjectURL(a.href), 1000);
      }),
      button('Save as…', () => askName(true)),
    );
    if (selected !== null && selected >= 0) options.append(button('Delete layout', confirmDelete));
    note(
      'Files contain only layout positions and sizes. Shots, cameras, credentials and output settings stay private.',
    );
  }
  // A blocking browser confirmation can stop the Program heartbeat long
  // enough to lose the output lease. Keep the confirmation on the desk.
  function confirmDelete() {
    const target = selected;
    const current = store.active === target;
    const cancelButton = button('Keep layout', () => show('files'));
    const remove = button('Confirm deletion', () => {
      const next = structuredClone(store);
      next.presets.splice(target, 1);
      if (current) next.active = null;
      else if (next.active !== null && next.active > target) next.active--;
      save(next);
    });
    options.replaceChildren(cancelButton, remove);
    note(
      'Delete “' +
        store.presets[target].name +
        '” and ' +
        (current ? 'return to Midnight?' : 'keep your current saved layout?') +
        ' Unsaved edits will be discarded.',
    );
    cancelButton.focus();
  }
  function show(id) {
    const changed = section !== id;
    section = id;
    if (changed) render(draft);
    presets();
    $('undoDesk').disabled = !undo.length;
    $('redoDesk').disabled = !redo.length;
    for (const b of all('[data-section]')) {
      b.classList.toggle('on', b.dataset.section === id);
      b.setAttribute('aria-pressed', b.dataset.section === id);
    }
    options.replaceChildren();
    if (id === 'workspace') note('Drag tabs to an edge to split, or to another tab to group. Pull dividers to resize.');
    else if (id === 'monitors') monitors();
    else if (id === 'files') files();
    else arrange();
  }
  for (const b of all('[data-section]')) b.onclick = () => show(b.dataset.section);
  function askName(asCopy) {
    copy = asCopy || selected === null || selected < 0;
    $('nameError').textContent = '';
    $('saveScope').textContent =
      'Applies to ' + title(mode) + ' on this device. Midnight remains available.';
    $('deskName').value = copy ? '' : store.presets[selected].name;
    nameDialog.showModal();
    $('deskName').select();
  }
  $('nameCancel').onclick = () => nameDialog.close();
  $('saveDesk').onclick = () => {
    if (selected === -1 && equal(draft, midnight(mode))) return save({ ...store, active: null });
    if (selected !== null && selected >= 0 && equal(draft, store.presets[selected].layout))
      return save({ ...store, active: selected });
    askName(false);
  };
  $('nameForm').onsubmit = (e) => {
    e.preventDefault();
    const name = $('deskName').value.trim(),
      next = structuredClone(store);
    const index = copy ? next.presets.length : selected;
    if (!name || new TextEncoder().encode(name).length > 64 || /\p{Cc}/u.test(name))
      return ($('nameError').textContent = 'Use a short, printable name.');
    if (
      name.toLowerCase() === 'midnight' ||
      next.presets.some((p, i) => i !== index && p.name.toLowerCase() === name.toLowerCase())
    )
      return ($('nameError').textContent = 'Choose a different name.');
    if (index >= 12)
      return ($('nameError').textContent = 'Limit of 12 layouts. Delete a layout first.');
    next.presets[index] = { name, layout: draft };
    next.active = index;
    save(next);
  };
  async function save(next) {
    if (saving) return;
    saving = true;
    if (nameDialog.open) nameDialog.close();
    $('deskEditor').inert = divider.inert = true;
    try {
      const result = await request(mode, next);
      if (!result) {
        store = (await request(mode)).store;
        active = store.presets[store.active]?.layout ?? midnight(mode);
        selected = null;
        undo.length = redo.length = 0;
        show('files');
        note(
          'Another desk saved changes. Save your draft as a new copy or cancel to load their layout.',
        );
        return;
      }
      store = result.store;
      active = store.presets[store.active]?.layout ?? midnight(mode);
      editing(false);
      render(active);
    } catch {
      note('Could not save. Retry or export your draft in Manage & share.');
    } finally {
      saving = false;
      $('deskEditor').inert = divider.inert = false;
    }
  }
  function updateAvailability() {
    const running = playingShots();
    $('editDesk').disabled = !store || running;
    $('editDesk').title = running ? 'Stop shots to edit the desk' : '';
  }
  return {
    select(id) { workspace?.select(id); },
    updateAvailability,
    get editing() {
      return !!draft;
    },
    async switchMode(id) {
      mode = id;
      const ticket = ++loading;
      store = null;
      updateAvailability();
      active = midnight(mode);
      render(active);
      try {
        const result = await request(mode);
        if (ticket !== loading) return;
        store = result.store;
        if (store.active !== null) {
          active = store.presets[store.active].layout;
          render(active);
        }
        if (result.recovered)
          msg('Layout recovered. Review it in Edit layout and save to confirm.');
      } catch {
        if (ticket !== loading) return;
        store = { active: null, presets: [], revision: 0 };
        msg('Local layouts unavailable. Using Midnight.');
      }
      updateAvailability();
    },
  };
}
