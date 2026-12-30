// Piecewise-linear opacity in physical units, independent of the color ramp.
// The minimum-return control still masks measurements before reconstruction.
export function editor($, state, draw, rgb, products, reading) {
  const canvas = $('curve'),
    ctx = canvas.getContext('2d'),
    count = 129;
  const curves = new Map();
  let product, points, lo, hi, prev;
  const key = () => 'hookecho-volume-alpha-' + product;
  function paint() {
    const { width: w, height: h } = canvas;
    const y = h - 15;
    ctx.fillStyle = '#000';
    ctx.fillRect(0, 0, w, h);
    ctx.fillStyle = '#333';
    for (let i = 1; i < 8; i++) ctx.fillRect((w * i) / 8, 0, 1, y);
    for (let i = 1; i < 4; i++) ctx.fillRect(0, (y * i) / 4, w, 1);
    for (let i = 0; i < w; i++) {
      ctx.fillStyle = rgb(lo + ((hi - lo) * i) / (w - 1), product, state.alternate);
      ctx.fillRect(i, y, 1, 15);
    }
    ctx.beginPath();
    for (let i = 0; i < count; i++) ctx.lineTo((i * (w - 1)) / (count - 1), 3 + (1 - points[i]) * (y - 6));
    ctx.lineWidth = 3;
    ctx.strokeStyle = 'white';
    ctx.stroke();
  }
  function commit() {
    curves.set(product, points);
    const p = points,
      min = lo,
      span = hi - lo;
    state.curve = (value) => {
      const x = Math.min(count - 1, Math.max(0, ((value - min) * (count - 1)) / span));
      const i = Math.min(count - 2, Math.floor(x));
      return p[i] + (p[i + 1] - p[i]) * (x - i);
    };
    paint();
  }
  function change(e) {
    const rect = canvas.getBoundingClientRect();
    const x = Math.max(
      0,
      Math.min(count - 1, Math.round(((e.clientX - rect.left) * (count - 1)) / rect.width)),
    );
    const y = Math.max(
      0,
      Math.min(1, 1 - (((e.clientY - rect.top) * canvas.height) / rect.height - 3) / (canvas.height - 21)),
    );
    $('probe').textContent =
      reading(lo + ((hi - lo) * x) / (count - 1), product) + ' · ' + Math.round(y * 100) + '%';
    if (!canvas.hasPointerCapture(e.pointerId)) return;
    if (prev && prev.x !== x) {
      for (let i = Math.min(x, prev.x); i <= Math.max(x, prev.x); i++)
        points[i] = prev.y + ((y - prev.y) * (i - prev.x)) / (x - prev.x);
    }
    points[x] = y;
    prev = { x, y };
    commit();
    draw(true);
  }
  canvas.onpointerdown = (e) => {
    prev = null;
    canvas.setPointerCapture(e.pointerId);
    change(e);
  };
  canvas.onpointermove = change;
  canvas.onlostpointercapture = () => {
    prev = null;
    draw();
  };
  $('clearCurve').onclick = () => {
    curves.delete(product);
    select(product);
    draw();
    $('probe').textContent = 'Reset';
  };
  $('saveCurve').onclick = () => {
    try {
      localStorage.setItem(key(), JSON.stringify(points));
      $('probe').textContent = 'Saved';
    } catch {
      $('probe').textContent = 'Storage unavailable';
    }
  };
  $('loadCurve').onclick = () => {
    try {
      const arr = JSON.parse(localStorage.getItem(key()));
      if (
        !Array.isArray(arr) ||
        arr.length !== count ||
        !arr.every((v) => Number.isFinite(v) && v >= 0 && v <= 1)
      )
        throw Error();
      points = arr;
      commit();
      draw();
      $('probe').textContent = 'Loaded';
    } catch {
      $('probe').textContent = 'No saved curve';
    }
  };
  return select;
  function select(next) {
    product = next;
    const { ticks } = products[product];
    lo = ticks[0];
    hi = ticks.at(-1);
    // Leave weak reflectivity translucent, reaching solid red in the core.
    points =
      curves.get(product) ??
      Array.from({ length: count }, (_, i) =>
        product === 'ref' ? 0.038 + 0.962 * Math.pow(Math.min(1, ((i / (count - 1)) * 55) / 36), 6) : 1,
      );
    $('low').textContent = reading(lo, product);
    $('high').textContent = reading(hi, product);
    $('probe').textContent = '';
    commit();
  }
}
