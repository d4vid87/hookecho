// Reconstruct a display field on the existing 500 m lattice. Treat absence
// separately from weak signal, and keep the winning real gate for inspection.
// The input is never modified. No interpolation is used by Top or Profile.
import { score } from './data.mjs';

export function reconstruct(data, cells, floor, scratch = {}) {
  const { n, nz } = data.meta,
    plane = n * n,
    size = plane * nz;
  const buffer = (key, Type, initial = 0) => {
    const previous = scratch[key];
    if (previous instanceof Type && previous.length === size) return previous.fill(initial);
    const next = new Type(size);
    scratch[key] = next;
    return initial ? next.fill(initial) : next;
  };
  const support = buffer('support', Float32Array),
    strength = buffer('strength', Float32Array),
    best = buffer('best', Float32Array),
    ids = buffer('ids', Int32Array, -1);
  const ref = data.product === 'ref';
  const absolute = data.product === 'vel' || data.product === 'rot' || data.product === 'srv';
  const level = data.product === 'cc' ? -floor : floor;
  if (scratch.n !== n || !scratch.stencil) {
    const stencil = [];
    // Bound support across sparse elevation cuts. Distances in grid intervals.
    for (let dz = -3; dz <= 3; dz++)
      for (let dy = -2; dy <= 2; dy++)
        for (let dx = -2; dx <= 2; dx++) {
          const weight = Math.exp(-1.45 * (dx * dx + dy * dy) - 0.38 * dz * dz);
          if (weight >= 0.026) stencil.push([dx, dy, dz, dx + dy * n + dz * plane, weight]);
        }
    scratch.n = n;
    scratch.stencil = stencil;
  }
  const { stencil } = scratch;
  for (const id of cells) {
    const x = id % n,
      y = Math.floor(id / n) % n,
      z = Math.floor(id / plane);
    const val = data.values[id],
      delta = score(data.product, val) - level;
    if (!Number.isFinite(val) || delta < 0) continue;
    for (let j = 0; j < stencil.length; j++) {
      const entry = stencil[j],
        dx = entry[0],
        dy = entry[1],
        dz = entry[2],
        d = entry[3],
        w = entry[4];
      if (x + dx < 0 || x + dx >= n || y + dy < 0 || y + dy >= n || z + dz < 0 || z + dz >= nz) continue;
      const i = id + d;
      support[i] += w;
      strength[i] += w * val;
      if (w > best[i]) {
        best[i] = w;
        ids[i] = id;
      }
    }
  }
  // Weight local excess over the cutoff by the support of nearby included gates.
  const field = buffer('field', Float32Array);
  const width = ref ? 6 : data.product === 'cc' ? 0.06 : 4;
  for (let i = 0; i < size; i++) {
    if (ids[i] < 0) continue;
    const tone = absolute ? data.values[ids[i]] : strength[i] / support[i];
    strength[i] = tone;
    const delta = score(data.product, tone) - level;
    const coverage = support[i] / (support[i] + 1.6);
    field[i] = coverage * (0.8 + Math.min(1.6, delta / width));
  }
  return { field, strength, ids, n, nz };
}

// A perspective camera looking at the selected storm. Coordinates in km.
// Keep the same world-to-eye transform for guides, ground, picks and echoes.
export function perspective(cam, state, w, h) {
  const { c, s, u, v, scale, k } = cam;
  const [x, y, z] = state.focus ?? [0, 0, 9];
  const distance = Math.max(67, (Math.max(w, h) * 1.1) / k);
  const project = (east, north, height = 0) => {
    const a = (east - x) * c - (north - y) * s,
      b = (east - x) * s + (north - y) * c,
      t = (height - z) * scale;
    const f = (k * distance) / Math.max(1, distance + b * u - t * v);
    return [w / 2 + a * f, h / 2 - 6 - (b * v + t * u) * f];
  };
  return { ...cam, project, distance, x, y, z, w, h };
}

// March from the observer to the back wall. Samples use trilinear support,
// with normal shading on the local density gradient. Front-to-back opacity
// makes a dense core hide more distant cells, regardless of their intensity.
export function march(grid, cam, image, ratio, lookup, opts, cache) {
  const { field: F, strength, ids, n, nz } = grid,
    plane = n * n;
  const { c, s, u, v, scale, k, distance: D, w, h, x, y, z } = cam;
  const offsets = [0, 1, n, n + 1, plane, plane + 1, plane + n, plane + n + 1];
  const { width, height, data: pixels } = image;
  const size = opts.point ? 1 : width * height;
  if (cache.ids?.length !== size) cache.ids = new Int32Array(size);
  const pick = cache.ids.fill(-1);
  const eyeX = 80 + 2 * (x - s * u * D),
    eyeY = 80 + 2 * (y - c * u * D),
    eyeZ = 2 * (z + (v * D) / scale);
  const iso = opts.iso,
    step = opts.fast ? 1.1 : 0.5;
  const az = ((opts.azimuth ?? -42) * Math.PI) / 180,
    alt = ((opts.elevation ?? 48) * Math.PI) / 180;
  const right = Math.sin(az) * Math.cos(alt),
    up = Math.sin(alt),
    front = Math.cos(az) * Math.cos(alt);
  const lx = c * right + s * (up * v - front * u),
    ly = -s * right + c * (up * v - front * u),
    lz = (up * u + front * v) / scale;
  const light = opts.light ?? 1;
  const curve = opts.curve,
    threshold = 0.3;
  if (!opts.point && (grid.lookup !== lookup || grid.curve !== curve || grid.iso !== iso)) {
    grid.lookup = lookup;
    grid.curve = curve;
    grid.iso = iso;
    const toneR = new Float32Array(F.length),
      toneG = new Float32Array(F.length),
      toneB = new Float32Array(F.length);
    const density = new Float32Array(F.length);
    for (let j = 0; j < F.length; j++) {
      if (!F[j]) continue;
      const color = lookup(strength[j]);
      toneR[j] = color[0];
      toneG[j] = color[1];
      toneB[j] = color[2];
      density[j] = iso ? 1 : curve(strength[j]);
    }
    // Skip empty blocks conservatively, including the far interpolation corner.
    const blocks = new Uint8Array(41 * 41 * 10);
    for (let i = 0; i < F.length; i++)
      if (F[i] > 0) {
        const a = i % n,
          b = Math.floor(i / n) % n,
          d = Math.floor(i / plane);
        for (let l = Math.max(0, d - 1) >> 2; l <= d >> 2; l++)
          for (let m = Math.max(0, b - 1) >> 2; m <= b >> 2; m++)
            for (let q = Math.max(0, a - 1) >> 2; q <= a >> 2; q++) blocks[q + 41 * m + 1681 * l] = 1;
      }
    Object.assign(grid, { toneR, toneG, toneB, blocks, density });
  }
  const { toneR, toneG, toneB, blocks, density } = grid;
  const py0 = opts.point?.[1] ?? 0,
    px0 = opts.point?.[0] ?? 0;
  for (let py = py0; py < (opts.point ? py0 + 1 : height); py++) {
    const b = (h / 2 - 6 - (py + 0.5) / ratio) / (k * D);
    const dz = (b * u - v) / scale || 1e-10;
    const za = -eyeZ / dz,
      zb = (nz - 1 - eyeZ) / dz;
    for (let px = px0; px < (opts.point ? px0 + 1 : width); px++) {
      const a = ((px + 0.5) / ratio - w / 2) / (k * D);
      const dx = c * a + s * (b * v + u) || 1e-10,
        dy = -s * a + c * (b * v + u) || 1e-10;
      const xa = -eyeX / dx,
        xb = (n - 1 - eyeX) / dx,
        ya = -eyeY / dy,
        yb = (n - 1 - eyeY) / dy;
      let t = Math.max(0, Math.min(xa, xb), Math.min(ya, yb), Math.min(za, zb)) + 0.00001;
      const end = Math.min(Math.max(xa, xb), Math.max(ya, yb), Math.max(za, zb));
      if (t >= end) continue;
      let red = 0,
        green = 0,
        blue = 0,
        alpha = 0,
        top = -1,
        max = 0;
      let prev = 0;
      while (t < end && alpha < 0.988) {
        const X = eyeX + dx * t,
          Y = eyeY + dy * t,
          Z = eyeZ + dz * t;
        const ix = X | 0,
          iy = Y | 0,
          iz = Z | 0;
        if (!opts.point && !blocks[(ix >> 2) + 41 * (iy >> 2) + 1681 * (iz >> 2)]) {
          t +=
            Math.min(
              ((ix & ~3) + (dx > 0 ? 4 : 0) - X) / dx,
              ((iy & ~3) + (dy > 0 ? 4 : 0) - Y) / dy,
              ((iz & ~3) + (dz > 0 ? 4 : 0) - Z) / dz,
            ) + 0.00001;
          prev = 0;
          continue;
        }
        const i = ix + iy * n + iz * plane,
          j = i + plane;
        const fx = X - ix,
          fy = Y - iy,
          fz = Z - iz;
        const A = F[i] * (1 - fx) + F[i + 1] * fx,
          B = F[i + n] * (1 - fx) + F[i + n + 1] * fx;
        const C = F[j] * (1 - fx) + F[j + 1] * fx,
          E = F[j + n] * (1 - fx) + F[j + n + 1] * fx;
        const low = A * (1 - fy) + B * fy,
          high = C * (1 - fy) + E * fy;
        const f = low * (1 - fz) + high * fz;
        if (f < (iso ? threshold : 0.2)) {
          prev = f;
          t += step;
          continue;
        }
        // Locate the first threshold crossing between samples for the surface.
        const shift = iso && f > prev ? Math.min(step, (step * (f - threshold)) / (f - prev)) : 0;
        const x1 = X - shift * dx,
          y1 = Y - shift * dy,
          z1 = Z - shift * dz;
        const at = Math.round(x1) + Math.round(y1) * n + Math.round(z1) * plane;
        let id = at;
        if (ids[id] < 0) {
          for (const off of [0, 1, n, n + 1, plane, plane + 1, plane + n, plane + n + 1])
            if (F[i + off] > F[id]) id = i + off;
        }
        let opacity;
        if (opts.point) {
          // Reproduce the GPU's support-weighted interpolation for the opacity lookup.
          let tone = 0;
          for (let corner = 0; corner < 8; corner++) {
            const idx = i + offsets[corner];
            tone +=
              F[idx] *
              strength[idx] *
              (corner & 1 ? fx : 1 - fx) *
              (corner & 2 ? fy : 1 - fy) *
              (corner & 4 ? fz : 1 - fz);
          }
          opacity = iso ? 1 : curve(tone / f);
        } else opacity = density[id];
        if (ids[id] < 0 || !opacity) {
          t += step;
          prev = f;
          continue;
        }
        const amount = iso ? 1 : 1 - Math.exp(-step * opacity * Math.max(0, f - 0.2) * 3.8);
        const contribution = (1 - alpha) * amount;
        if (contribution > max) {
          top = ids[id];
          max = contribution;
        }
        if (opts.point) {
          alpha += contribution;
          t += step;
          prev = f;
          continue;
        }
        // Interpolate central differences to avoid faceted cell walls.
        let nx = 0,
          ny = 0,
          nzGrad = 0;
        // Only the boundary stencil needs to guard against row or plane wrap.
        const interior = ix > 0 && ix < n - 2 && iy > 0 && iy < n - 2 && iz > 0 && iz < nz - 2;
        for (let corner = 0; corner < 8; corner++) {
          const h0 = i + offsets[corner];
          const mix = (corner & 1 ? fx : 1 - fx) * (corner & 2 ? fy : 1 - fy) * (corner & 4 ? fz : 1 - fz);
          if (interior) {
            nx += mix * (F[h0 - 1] - F[h0 + 1]);
            ny += mix * (F[h0 - n] - F[h0 + n]);
            nzGrad += mix * (F[h0 - plane] - F[h0 + plane]);
            continue;
          }
          nx += mix * ((h0 % n ? F[h0 - 1] : 0) - (h0 % n < n - 1 ? F[h0 + 1] : 0));
          ny += mix * ((h0 % plane >= n ? F[h0 - n] : 0) - (h0 % plane < plane - n ? F[h0 + n] : 0));
          nzGrad += mix * ((F[h0 - plane] || 0) - (F[h0 + plane] || 0));
        }
        const norm = Math.sqrt(0.0001 + nx * nx + ny * ny + (nzGrad * nzGrad) / (scale * scale));
        const lambert = Math.max(0, (nx * lx + ny * ly + nzGrad * lz) / norm);
        const shade = Math.max(0.13, 1 + light * (lambert * 0.42 - 0.6));
        red += toneR[id] * shade * contribution;
        green += toneG[id] * shade * contribution;
        blue += toneB[id] * shade * contribution;
        alpha += contribution;
        t += step;
        prev = f;
      }
      if (alpha < 0.006) continue;
      const p = opts.point ? 0 : py * width + px,
        q = p * 4;
      pick[p] = top;
      const below = ((1 - alpha) * pixels[q + 3]) / 255,
        total = alpha + below;
      pixels[q] = (red + pixels[q] * below) / total;
      pixels[q + 1] = (green + pixels[q + 1] * below) / total;
      pixels[q + 2] = (blue + pixels[q + 2] * below) / total;
      pixels[q + 3] = 255 * total;
    }
  }
}
