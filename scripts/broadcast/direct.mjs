// Edit the desk around the live React hosts. Only commit a document on release.
// The monitors remain the same canvases, including while the output is armed.
const $ = (id) => document.getElementById(id);
const clamp = (n, min, max) => Math.max(min, Math.min(max, Math.round(n)));
function element(tag, className, text = '') {
  const el = document.createElement(tag);
  el.className = className;
  el.textContent = text;
  return el;
}
function button(text, title, click) {
  const b = element('button', '', text);
  b.title = title;
  b.setAttribute('aria-label', title);
  b.onclick = click;
  return b;
}
function contains(node, x, y) {
  const r = node.getBoundingClientRect();
  return x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
}
const selectors = {
  tools: '[data-tool]',
  products: '[data-product]',
  tabs: '[data-tab]',
  other: '[data-tab]',
};
const stacks = { tabs: 'panels', other: 'extra' };
const monitors = ['preview', 'program'];
const screen = (id) => document.querySelector('.' + id + ' .screen');
function dimensions(tile, box) {
  tile.style.setProperty('--fraction', (box?.width ?? 100) / 100);
  tile.style.setProperty('--depth', box?.height ? box.height + 'px' : 'auto');
}
function sized(layout, id, box) {
  const sizes = { ...layout.sizes };
  if (box && (box.width !== 100 || box.height)) sizes[id] = box;
  else delete sizes[id];
  const next = { ...layout, sizes };
  if (!Object.keys(sizes).length) delete next.sizes;
  return next;
}
export function directEditor({ groups, labels, areas, move, size, change, getDraft, busy }) {
  const docks = Object.keys(areas);
  const tiles = new Map();
  let gesture, menu, highlight, frame;
  const dock = (id) => $(id + 'Dock');
  const location = (id) => docks.find((key) => getDraft()[key].includes(id));
  const enabled = () => getDraft() && !busy();
  function closeMenu() {
    menu?.remove();
    menu = null;
    document.querySelector('.deskSelected')?.classList.remove('deskSelected');
  }
  document.addEventListener(
    'pointerdown',
    (e) => {
      if (menu && !menu.contains(e.target)) closeMenu();
    },
    true,
  );
  window.addEventListener('resize', dismiss);
  function inspect(anchor, id, from, x, y) {
    closeMenu();
    const layout = getDraft();
    const monitor = monitors.includes(id);
    const title = monitor ? (id === 'preview' ? 'Preview' : 'Program') : labels[id];
    menu = element('div', 'deskInspector');
    menu.setAttribute('role', 'group');
    menu.setAttribute('aria-label', 'Arrange ' + title);
    const head = element('div', 'inspectorHead');
    head.append(element('strong', '', title), button('×', 'Close panel options', closeMenu));
    menu.append(head);
    const add = (text, action, disabled = false) => {
      const b = button(text, text, () => {
        if (!enabled()) return;
        closeMenu();
        action();
      });
      b.disabled = disabled;
      menu.append(b);
      return b;
    };
    if (monitor) {
      add('Equal widths', () => change({ ...layout, share: 50 }));
      add('Swap sides', () => change({ ...layout, reverse: !layout.reverse }));
    } else {
      const index = layout[from].indexOf(id);
      const place = (to, at = layout[to].length) => change(move(layout, from, id, to, at));
      add('‹ Earlier', () => place(from, index - 1), index === 0);
      add('Later ›', () => place(from, index + 1), index === layout[from].length - 1);
      if (from in stacks) {
        const to = from === 'tabs' ? 'other' : 'tabs';
        add(
          'Move to ' + labels[stacks[to]],
          () => place(to),
          from === 'tabs' && layout.tabs.length === 1,
        ).className = 'wide';
      } else if (docks.includes(from)) {
        for (const area of docks.filter((v) => v !== from)) add(areas[area], () => place(area));
        const box = layout.sizes?.[id] ?? { width: 100, height: 0 };
        const inputs = {};
        for (const [name, label, min, max] of [
          ['width', 'Width %', 20, 100],
          ['height', 'Height px', 48, 1200],
        ]) {
          const field = element('label', '', label);
          const input = document.createElement('input');
          input.type = 'number';
          input.min = min;
          input.max = max;
          input.placeholder = 'Auto';
          input.value = box[name] || '';
          field.append(input);
          menu.append(field);
          inputs[name] = input;
        }
        add('Auto size', () => change(sized(layout, id)));
        add('Apply size', () =>
          change(
            sized(layout, id, {
              width: clamp(+inputs.width.value || 100, 20, 100),
              height: inputs.height.value ? clamp(+inputs.height.value, 48, 1200) : 0,
            }),
          ),
        ).className = 'primary';
      }
    }
    anchor.classList.add('deskSelected');
    document.body.append(menu);
    const r = anchor.getBoundingClientRect();
    menu.style.left = clamp(x ?? r.left, 6, innerWidth - menu.offsetWidth - 12) + 'px';
    menu.style.top = clamp(y ?? r.top, 6, innerHeight - menu.offsetHeight - 8) + 'px';
    head.lastChild.focus({ preventScroll: true });
  }
  function mark(node, edge) {
    if (highlight) delete highlight.dataset.drop;
    highlight = node;
    if (node) node.dataset.drop = edge;
  }
  function destination(g) {
    const { x, y, from, id } = g;
    const layout = getDraft();
    if (g.monitor) {
      const other = screen(id === 'preview' ? 'program' : 'preview');
      if (!contains(other.parentElement, x, y)) return;
      mark(other, 'inside');
      return { ...layout, reverse: !layout.reverse };
    }
    if (selectors[from]) {
      for (const to of from in stacks ? Object.keys(stacks) : [from]) {
        const tile = tiles.get(stacks[to] ?? to);
        if (!contains(tile, x, y) || (from === 'tabs' && to !== from && layout.tabs.length === 1))
          continue;
        const target = [...tile.querySelectorAll(selectors[to])].find((b) => contains(b, x, y));
        if (!target && (to === from || !stacks[to])) return;
        mark(target ?? tile, 'inside');
        const item =
          target && (target.dataset.tab ?? target.dataset.tool ?? target.dataset.product);
        return move(layout, from, id, to, item ? layout[to].indexOf(item) : layout[to].length);
      }
      return;
    }
    for (const to of docks) {
      if (!contains(dock(to), x, y) && !(to !== 'bottom' && contains(screen(to), x, y))) continue;
      const items = layout[to].filter((key) => key !== id);
      for (const [index, key] of items.entries()) {
        const tile = tiles.get(key);
        const r = tile.getBoundingClientRect();
        if (
          y < r.top ||
          (y <= r.bottom &&
            x <= r.right &&
            (r.width < dock(to).clientWidth * 0.95
              ? x < r.left + r.width / 2
              : y < r.top + r.height / 2))
        ) {
          mark(tile, 'before');
          return move(layout, from, id, to, index);
        }
      }
      mark(items.length ? tiles.get(items.at(-1)) : dock(to), items.length ? 'after' : 'inside');
      return move(layout, from, id, to, items.length);
    }
  }
  function update() {
    const g = gesture;
    const dx = g.x - g.startX,
      dy = g.y - g.startY;
    if (!g.active && Math.hypot(dx, dy) < 5) return;
    g.active = true;
    const layout = getDraft();
    let hint;
    if (g.resize && g.monitor) {
      const sign = layout.reverse ? -1 : 1;
      const width = screen('preview').clientWidth + screen('program').clientWidth;
      const share = clamp((100 * (g.width + sign * dx)) / width, 35, 75);
      g.next = { ...layout, share };
      size(g.next);
      hint = 'Preview ' + share + '%';
    } else if (g.resize) {
      const width =
        Math.abs(dx) < 5 || matchMedia('(max-width:780px)').matches
          ? (layout.sizes?.[g.id]?.width ?? 100)
          : clamp(((Math.max(310, g.width + dx) + 12) / (g.parentWidth + 12)) * 100, 20, 100);
      const height =
        Math.abs(dy) < 5 ? layout.sizes?.[g.id]?.height || 0 : clamp(g.height + dy, 48, 1200);
      dimensions(g.anchor, { width, height });
      g.next = sized(layout, g.id, { width, height });
      hint = width + '% × ' + (height ? height + ' px' : 'auto');
    } else {
      mark(null);
      g.next = destination(g);
      hint = g.monitor ? 'Swap monitors' : labels[g.id];
      g.hint.classList.toggle('valid', !!g.next);
    }
    g.hint.hidden = false;
    g.hint.textContent = hint;
    g.hint.style.left = clamp(g.x + 15, 6, innerWidth - g.hint.offsetWidth - 12) + 'px';
    g.hint.style.top = Math.max(4, g.y - 44) + 'px';
  }
  function scroll() {
    if (!gesture?.active || gesture.resize) return;
    const { y } = gesture;
    const speed = y < 52 ? -12 : y > innerHeight - 52 ? 12 : 0;
    if (speed) {
      const previous = window.scrollY;
      window.scrollBy(0, speed);
      if (window.scrollY !== previous) update();
    }
    frame = requestAnimationFrame(scroll);
  }
  function finish(commit) {
    const g = gesture;
    if (!g) return;
    gesture = null;
    cancelAnimationFrame(frame);
    g.abort.abort();
    g.hint.remove();
    g.anchor.classList.remove('deskSelected');
    mark(null);
    if (g.handle.hasPointerCapture(g.pointerId)) g.handle.releasePointerCapture(g.pointerId);
    if (g.resize) {
      if (g.monitor) size(getDraft());
      else dimensions(g.anchor, getDraft().sizes?.[g.id]);
    }
    if (!commit || !enabled()) return;
    if (!g.active) inspect(g.anchor, g.id, g.from, g.x, g.y);
    else if (g.next) change(g.next);
  }
  function bind(handle, anchor, key, resize = false) {
    const monitor = monitors.includes(key);
    handle.onpointerdown = (e) => {
      if (gesture || e.button !== 0 || !e.isPrimary || !enabled()) return;
      e.preventDefault();
      const x = e.clientX,
        y = e.clientY;
      let id = key,
        from = monitor ? null : location(id);
      if (!resize && !monitor && handle.classList.contains('deskFace')) {
        for (const [area, selector] of Object.entries(selectors)) {
          if ((stacks[area] ?? area) !== key) continue;
          const target = [...anchor.querySelectorAll(selector)].find((el) => contains(el, x, y));
          if (target) {
            from = area;
            id = target.dataset.tool ?? target.dataset.product ?? target.dataset.tab;
          }
        }
      }
      const hint = element('div', 'deskGhost');
      hint.hidden = true;
      document.body.append(hint);
      anchor.classList.add('deskSelected');
      handle.setPointerCapture(e.pointerId);
      const abort = new AbortController();
      const opts = { signal: abort.signal };
      const g = (gesture = {
        anchor,
        handle,
        pointerId: e.pointerId,
        id,
        from,
        monitor,
        resize,
        abort,
        hint,
        x,
        y,
        startX: x,
        startY: y,
        width: monitor ? screen('preview').clientWidth : anchor.offsetWidth,
        parentWidth: anchor.parentElement.clientWidth,
        height: groups[key]?.offsetHeight,
      });
      handle.addEventListener(
        'pointermove',
        (ev) => {
          if (ev.pointerId !== e.pointerId) return;
          g.x = ev.clientX;
          g.y = ev.clientY;
          const start = !g.active;
          update();
          if (start) scroll();
        },
        opts,
      );
      handle.addEventListener(
        'pointerup',
        (ev) => {
          if (ev.pointerId !== e.pointerId) return;
          g.x = ev.clientX;
          g.y = ev.clientY;
          update();
          finish(true);
        },
        opts,
      );
      handle.addEventListener(
        'lostpointercapture',
        (ev) => {
          if (ev.pointerId === e.pointerId) finish(false);
        },
        opts,
      );
      handle.addEventListener(
        'pointercancel',
        (ev) => {
          if (ev.pointerId === e.pointerId) finish(false);
        },
        opts,
      );
      window.addEventListener('blur', () => finish(false), opts);
    };
    // Assistive/keyboard activation has no preceding pointer gesture.
    handle.onclick = (e) => {
      if (e.detail === 0 && enabled()) inspect(anchor, key, monitor ? null : location(key));
    };
  }
  function dismiss() {
    if (gesture) finish(false);
    else if (menu) closeMenu();
    else return false;
    return true;
  }
  function clear() {
    closeMenu();
    finish(false);
    for (const [id, tile] of tiles) {
      tile.replaceWith(groups[id]);
    }
    tiles.clear();
    for (const area of docks) dock(area).classList.remove('tileDock');
    for (const handle of document.querySelectorAll('.monitorEdit')) handle.remove();
  }
  function mount(layout, editing) {
    for (const area of docks) {
      if (!editing && !layout[area].some((id) => layout.sizes?.[id])) continue;
      dock(area).classList.add('tileDock');
      dock(area).dataset.area = areas[area];
      for (const id of layout[area]) {
        const group = groups[id];
        const tile = element('div', 'deskTile');
        tile.dataset.group = id;
        group.replaceWith(tile);
        tiles.set(id, tile);
        dimensions(tile, layout.sizes?.[id]);
        if (group.hidden) {
          tile.hidden = !editing;
          tile.classList.add('emptyStack');
        }
        tile.append(group);
        if (!editing) continue;
        const bar = button(labels[id], 'Arrange ' + labels[id]);
        bar.className = 'deskGrip';
        bind(bar, tile, id);
        const face = element('div', 'deskFace');
        bind(face, tile, id);
        const corner = button('', 'Resize ' + labels[id]);
        corner.className = 'deskCorner';
        bind(corner, tile, id, true);
        tile.prepend(bar);
        tile.append(face, corner);
      }
    }
    if (!editing) return;
    for (const id of monitors) {
      const el = screen(id);
      const name = id === 'preview' ? 'Preview' : 'Program';
      const grip = button('', 'Arrange ' + name);
      grip.className = 'monitorEdit deskGrip';
      bind(grip, el, id);
      el.parentElement.querySelector('.bar').prepend(grip);
      const face = element('div', 'monitorEdit deskFace');
      const corner = button('', 'Resize ' + name);
      corner.className = 'monitorEdit deskCorner';
      // The Preview canvas itself stays inert, the editing layer stays interactive.
      bind(face, el, id);
      bind(corner, el, id, true);
      el.append(face, corner);
    }
  }
  return { clear, mount, dismiss };
}
