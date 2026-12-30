// Only the local workstation owns these controls. Never forward unmatched
// transcripts to the underlying radar, even in Split.
const buttons = new Map([
  ['first', ['first', 'First scan']],
  ['previous', ['prev', 'Previous scan']],
  ['next', ['next', 'Next scan']],
  ['last', ['last', 'Latest scan']],
  ['peak', ['peak', 'Focus peak']],
  ['in', ['plus', 'Zoom in']],
  ['out', ['minus', 'Zoom out']],
  ['fit', ['reset', 'Fit scan']],
  ['map', ['back', 'Back to map']],
  ['split', ['split', 'Split', true]],
  ['expand', ['split', 'Expand volume', false]],
  ['draw', ['cut', 'Draw a slice on the map', true]],
  ['shell', ['shell', 'Outer shell', true]],
  ['hide-shell', ['shell', 'Outer shell off', false]],
  ['iso', ['iso', 'Isosurface', true]],
  ['hide-iso', ['iso', 'Isosurface off', false]],
  ['profile', ['profileToggle', 'Profile', true]],
  ['hide-profile', ['profileToggle', 'Close profile', false]],
  ['trends', ['trendOpen', 'Trends', true]],
  ['hide-trends', ['trendOpen', 'Close trends', false]],
]);

function unavailable(control) {
  return !control || control.disabled || control.closest('[inert], [hidden]');
}

export function volumeVoice($, state) {
  let turn;
  const snapshot = () => ({
    source: $('cases').value, scan: state.data?.meta.object, product: state.data?.product,
    view: state.view, orbit: !!state.orbit, drawing: state.drawing, line: state.line,
  });
  const reply = (id, state, label) =>
    window.dispatchEvent(new CustomEvent('hookecho-voice', { detail: { id, state, label } }));

  return async (command, id) => {
    if (command === 'voice:begin') {
      turn = { id, start: snapshot() };
      return;
    }
    if (!turn || turn.id !== id) return;
    if (command === 'voice:cancel') {
      turn = null;
      return;
    }
    const undo = command === 'voice:undo';
    if (undo ? !turn.undo : turn.used || !command.startsWith('voice:heard:')) return;
    const key = undo ? turn.undo : command.slice('voice:heard:'.length);
    turn.used = true;
    turn.undo = null;
    const error = (label) => reply(id, 'error', label);
    const done = (label) => reply(id, 'done', label);
    if (document.hidden || $('guide').open || !$('volumeEditing').hidden)
      return error('Close Help or finish editing the layout first.');
    const current = snapshot();
    if ((!state.data || !$('loading').hidden) && key !== 'map') return error('Wait for a scan to load.');
    if (Object.keys(current).some((k) => current[k] !== turn.start[k] &&
        !(k === 'scan' && !undo && state.looping?.())))
      return error('The volume changed. Try again.');

    if (key.startsWith('product:')) {
      const picker = $('product');
      const product = key.slice(8).toLowerCase();
      const option = Array.from(picker.options).find((o) => o.value === product);
      if (unavailable(picker) || !option || option.disabled || !state.selectProduct)
        return error('Product unavailable. Check the scan or return to live.');
      if (current.product === product) return done(option.textContent);
      // Grid generation has its own deadline. End both the recognition timeout
      // and the Undo countdown while waiting for confirmation from the viewer.
      reply(id, 'applying', 'Loading ' + option.textContent + '…');
      const selected = await state.selectProduct(product);
      if (turn?.id !== id) return;
      if (!selected) return error('Product unavailable. Kept the previous view.');
      if (undo) return done('Restored ' + option.textContent);
      turn.start = snapshot();
      turn.undo = 'product:' + current.product;
      return reply(id, 'undo', option.textContent);
    }

    if (key === 'play' || key === 'pause') {
      if (!state.playLoop || unavailable($('replay')))
        return error('Loop needs two live scans. For replay, say “next scan” or “previous scan”.');
      state.playLoop(key === 'play');
      return done(key === 'play' ? 'Loop scans' : 'Loop paused');
    }
    if (key === 'draw' && state.line) return error('Reset the current slice before drawing another.');
    let [control, label, desired] = buttons.get(key) ?? [];
    let button = control && $(control);
    if (['3d', 'top', 'slice'].includes(key)) {
      button = $('views').querySelector(`[data-view="${key}"]`);
      label = { '3d': '3D', top: 'Top', slice: 'Slice' }[key];
    }
    if (/^height[123]$/.test(key)) {
      button = $('scales').querySelector(`[data-scale="${key.at(-1)}"]`);
      label = 'Height ' + key.at(-1) + '×';
    }
    if (unavailable(button)) return error('That control is unavailable in this view or scan.');
    // Explicit show/hide requests are idempotent, even after moving a panel.
    const active = () => (button.getAttribute('aria-pressed') ?? button.getAttribute('aria-expanded')) === 'true';
    if (desired === undefined || active() !== desired) button.click();
    if (desired !== undefined && active() !== desired) return error('Check the current panel layout.');
    done(label);
  };
}
