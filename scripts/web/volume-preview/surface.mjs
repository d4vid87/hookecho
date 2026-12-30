// Compact, projected kernels for the lit volume. Coordinates and radii are in
// km. The palette is applied *after* reconstruction. The visible sample ID is
// always a real contributor, never an interpolated value or synthetic gate.
export function volume(data, cells, cam, image, ratio, cache, lookup, floor, alpha = 1) {
  const { width, height, data: pixels } = image;
  const size = width * height;
  if (cache.mass?.length !== size || cache.ids?.length !== size) {
    for (const key of ['mass', 'weight', 'tone', 'best']) cache[key] = new Float32Array(size);
    cache.ids = new Int32Array(size);
  }
  const { mass, weight, tone, best, ids } = cache;
  mass.fill(0);
  weight.fill(0);
  tone.fill(0);
  best.fill(0);
  ids.fill(-1);
  const { c, s, u, v, scale, k, project } = cam;
  const {
    values,
    product,
    meta: { n },
  } = data;
  const ref = product === 'ref',
    velocity = ['vel','srv','rot'].includes(product);
  const px = k * ratio;
  // Project an ellipsoid with slightly more vertical support across tilts.
  // The finite support tapers to zero at the boundary. Limit blur on cuts.
  const horizontal = cam.section ? 0.64 : 0.91;
  const vertical = cam.section ? 0.7 : 1.55;
  const rx = Math.max(1.3, px * horizontal);
  const ry = Math.max(1.3, px * Math.hypot(horizontal * v, vertical * scale * u));
  const [ox, oy] = project(0, 0, 9);
  const topEdge = cam.row === null ? 0 : Math.max(0, Math.ceil(project(0, 0, 18)[1] * ratio - 0.5));
  const bottomEdge =
    cam.row === null ? height - 1 : Math.min(height - 1, Math.floor(project(0, 0, 0)[1] * ratio - 0.5));
  const plane = n * n;
  for (let j = 0; j < cells.length; j++) {
    const id = cells[j],
      value = values[id];
    const x = ((id % n) - 80) * 0.5,
      y = ((Math.floor(id / n) % n) - 80) * 0.5,
      z = (Math.floor(id / plane) - 18) * 0.5 * scale;
    const lateral = x * c - y * s,
      north = x * s + y * c;
    const cx = ox * ratio + px * lateral - 0.5,
      cy = oy * ratio - px * (north * v + z * u) - 0.5;
    const left = Math.max(0, Math.ceil(cx - rx)),
      right = Math.min(width - 1, Math.floor(cx + rx));
    const top = Math.max(topEdge, Math.ceil(cy - ry)),
      bottom = Math.min(bottomEdge, Math.floor(cy + ry));
    if (left > right || top > bottom) continue;
    // Soft depth ordering lets strong echoes show through weak margins.
    // This is a display transfer function, not an estimate of radar power.
    const depth = cam.row !== null ? 0 : z * v - north * u;
    const strength = ref ? Math.max(0, Math.min(30, value - floor)) : 0;
    const priority = Math.exp(0.22 * depth + (cam.section ? 0 : 0.15 * strength));
    const density = cam.section ? 3 : ref ? 0.3 + 0.06 * strength : 0.36;
    for (let row = top; row <= bottom; row++) {
      const dy = (row - cy) / ry;
      const rest = 1 - dy * dy;
      let i = row * width + left;
      for (let col = left; col <= right; col++, i++) {
        const dx = (col - cx) / rx;
        const a = rest - dx * dx;
        if (a <= 0) continue;
        const kernel = a * a * a * a;
        const contribution = kernel * priority;
        mass[i] += kernel * density;
        weight[i] += contribution;
        tone[i] += contribution * value;
        if (contribution > best[i]) {
          best[i] = contribution;
          ids[i] = id;
        }
      }
    }
  }
  // Gradients of the soft front give continuous normals in screen space.
  // Reuse the winning-weight buffer once the sample IDs are final.
  const light = cam.section ? 0 : (cam.light ?? 1);
  const step = Math.max(1, Math.round(px * 0.38));
  if (light) for (let i = 0; i < size; i++) if (ids[i] >= 0) best[i] = Math.log(weight[i]);
  for (let i = 0; i < size; i++) {
    if (ids[i] < 0) continue;
    const opacity = alpha * (1 - Math.exp(-mass[i]));
    if (opacity < 1 / 255) {
      ids[i] = -1;
      continue;
    }
    // Never average inbound and outbound velocities through zero.
    const value = velocity ? values[ids[i]] : tone[i] / weight[i];
    const color = lookup(value);
    let shade = 1;
    if (
      light &&
      i >= width * step &&
      i < size - width * step &&
      i % width >= step &&
      i % width < width - step
    ) {
      const dx = weight[i + step] === 0 || weight[i - step] === 0 ? 0 : best[i + step] - best[i - step];
      const dy =
        weight[i + step * width] === 0 || weight[i - step * width] === 0
          ? 0
          : best[i + step * width] - best[i - step * width];
      const along = (dx * 0.55 + dy * 0.83) / Math.sqrt(0.64 + dx * dx + dy * dy);
      shade = 1 + light * (0.34 * along - 0.16);
    }
    const q = i * 4;
    // Composite the volume over a previously rendered translucent shell.
    const underneath = ((1 - opacity) * pixels[q + 3]) / 255;
    const total = opacity + underneath;
    for (let channel = 0; channel < 3; channel++)
      pixels[q + channel] = (color[channel] * shade * opacity + pixels[q + channel] * underneath) / total;
    pixels[q + 3] = 255 * total;
  }
  return ids;
}
