// Polar radar layer. A single quad covers the radar's range disk in world space;
// each fragment inverts web-mercator to lon/lat, computes azimuth+range from the
// radar, samples the binned R8 sweep texture, and colors it.

const PI: f32 = 3.14159265358979;
const R_EARTH_KM: f32 = 6371.0;

// Native GPU sine can round street-scale angles to zero (for example on NVIDIA).
// The cubic retains their sign and relative precision; its error below .001 is below f32 ULP.
fn precise_sin(angle: f32) -> f32 {
    if (abs(angle) < 0.001) { return angle * (1.0 - angle * angle / 6.0); }
    return sin(angle);
}

struct Camera {
    center: vec2<f32>,
    scale: vec2<f32>,
    world_per_pixel: f32,
    road_scale: f32,
    center_low: vec2<f32>,
    globe: vec4<f32>,
    planar: vec4<f32>,
    radar_height: f32,
};

// Radar + gate geometry. `az_bins`/`gate_count` are texture dims.
struct Radar {
    radar_lat: f32,
    radar_lon: f32,
    first_gate_km: f32,
    gate_interval_km: f32,
    az_bins: f32,
    gate_count: f32,
    smoothing: f32, // 0 = nearest, 1 = bilinear, 2 = bilinear with range-fold classification
    srv: f32,       // 0 = ground-relative, 1 = subtract storm motion (velocity only)
    // Storm motion east/north, premultiplied into raw-index units (253 / value_span).
    motion_e: f32,
    motion_n: f32,
    // Precipitation-type tint: 0 = off (always LUT row 0), 1 = pick the row from the flag grid.
    tint: f32,
    flag_nx: f32,
    flag_ny: f32,
    flag_west: f32,
    flag_north: f32,
    flag_east: f32,
    flag_south: f32,
    blend_width: f32,
    code_max: f32,
    multipass: f32,
    sector_opacity: array<vec4<f32>, 180>,
    origin: vec4<f32>,
};


// Subtract split positions before multiplying by the high-zoom camera scale.
fn world_delta(world: vec2<f32>, low: vec2<f32>) -> vec2<f32> {
    let d = world - camera.center;
    let b = world - d;
    let error = (world - (d + b)) + (b - camera.center);
    return d + ((low - camera.center_low) + error);
}

// Perspective Mercator plane; CPU mirror is Camera::planar_point.
// Keep homogeneous W here so world/UV varyings interpolate on the ground plane.
fn planar_clip(world: vec2<f32>, low: vec2<f32>) -> vec4<f32> {
    if (all(camera.planar == vec4<f32>(1.0, 0.0, 1.0, 0.0))) {
        return vec4<f32>(world_delta(world, low) * camera.scale, 0.0, 1.0);
    }
    let q = world_delta(world, low) / camera.world_per_pixel * vec2<f32>(1.0, -1.0);
    let r = vec2<f32>(camera.planar.x * q.x - camera.planar.y * q.y,
        camera.planar.y * q.x + camera.planar.x * q.y);
    let clip_scale = camera.scale * camera.world_per_pixel * vec2<f32>(1.0, -1.0);
    return vec4<f32>(r * vec2<f32>(1.0, camera.planar.z) * clip_scale, 0.0,
        1.0 + r.y * camera.planar.w);
}

// Reconstruct a small camera-relative ground offset in the fragment. Interpolating
// world positions across a continent-sized quad loses street-level pixel precision.
fn planar_delta(ndc: vec2<f32>) -> vec2<f32> {
    let screen = ndc / (camera.scale * camera.world_per_pixel) * vec2<f32>(1.0, -1.0);
    let ry = screen.y / (camera.planar.z - screen.y * camera.planar.w);
    let rx = screen.x * (1.0 + ry * camera.planar.w);
    return vec2<f32>(camera.planar.x * rx + camera.planar.y * ry,
        camera.planar.y * rx - camera.planar.x * ry) * camera.world_per_pixel;
}

// Orthographic globe shared with CPU picking. globe.z == 0 retains Mercator.
const G_PI: f32 = 3.14159265358979;
fn latitude_delta(base_lat: f32, world_dy: f32) -> f32 {
    let s = precise_sin(base_lat);
    let n = 0.5 * log((1.0 + s) / (1.0 - s));
    let dn = -2.0 * G_PI * world_dy;
    // GLES sinh may subtract two rounded exponentials near zero. The local series
    // retains subpixel latitude deltas at street zoom while the exact path covers a globe.
    if (abs(dn) < 0.001) {
        let c = cos(base_lat);
        return dn * c * (1.0 - 0.5 * dn * s + dn * dn * (s * s - c * c) / 6.0);
    }
    return atan2(2.0 * cosh(n + dn * 0.5) * sinh(dn * 0.5),
        1.0 + sinh(n) * sinh(n + dn));
}

fn project_delta(delta: vec2<f32>) -> vec3<f32> {
    if (camera.globe.z == 0.0) { return vec3<f32>(delta * camera.scale, 1.0); }
    let base_lat = atan2(camera.globe.x, camera.globe.y);
    let dlat = latitude_delta(base_lat, delta.y);
    let dl = delta.x * 2.0 * G_PI;
    let cl = camera.globe.y * cos(dlat) - camera.globe.x * precise_sin(dlat);
    let longitude_drop = 2.0 * precise_sin(dl * 0.5) * precise_sin(dl * 0.5);
    return vec3<f32>(camera.globe.z * cl * precise_sin(dl),
        camera.globe.w * (precise_sin(dlat) + camera.globe.x * cl * longitude_drop),
        cos(dlat) - camera.globe.y * cl * longitude_drop);
}
fn project_world(w: vec2<f32>, low: vec2<f32>) -> vec3<f32> {
    return project_delta(world_delta(w, low));
}
fn globe_delta(ndc: vec2<f32>) -> vec3<f32> {
    let xy = ndc / camera.globe.zw;
    let r2 = dot(xy, xy);
    if (r2 > 1.0) { return vec3<f32>(0.0, 0.0, -1.0); }
    let z = sqrt(max(0.0, 1.0 - r2));
    let ds = -camera.globe.x * r2 / (1.0 + z) + xy.y * camera.globe.y;
    let s = camera.globe.x + ds;
    if (abs(s) > 0.99627208) { return vec3<f32>(0.0, 0.0, -1.0); }
    let q = ds / (1.0 - s * camera.globe.x);
    var dn = q + q * q * q / 3.0;
    if (abs(q) >= 0.001) { dn = 0.5 * log((1.0 + q) / (1.0 - q)); }
    let dl = atan2(xy.x, z * camera.globe.y - xy.y * camera.globe.x);
    return vec3<f32>(dl / (2.0 * G_PI), -dn / (2.0 * G_PI), 1.0);
}

@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var<uniform> radar: Radar;
@group(1) @binding(1) var sweep_tex: texture_2d<u32>;
@group(1) @binding(2) var lut_tex: texture_2d<f32>;
@group(1) @binding(3) var precip_flag_tex: texture_2d<u32>;
// Float32 bits in an integer attachment also work on WebGL2 without float color buffers.
@group(1) @binding(4) var smooth_tex: texture_2d<u32>;

fn code_max() -> f32 { return select(255.0, radar.code_max, radar.code_max >= 255.0); }

struct VsIn { @location(0) world: vec2<f32> };
struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec2<f32>,
    @location(1) ndc: vec2<f32>,
    @location(2) @interpolate(flat) surface: u32,
    @location(3) visible: f32,
};

@vertex
fn vs_main(in: VsIn, @builtin(vertex_index) index: u32) -> VsOut {
    var out: VsOut;
    var p = ((in.world - camera.center) - camera.center_low) * camera.scale;
    if (camera.globe.z != 0.0) {
        let corners = array<vec2<f32>, 6>(vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, 1.0),
            vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, -1.0));
        p = corners[index % 6u];
    }
    out.surface = 0u;
    out.visible = 1.0;
    out.ndc = p;
    out.clip = vec4<f32>(p, 0.0, 1.0);
    if (camera.globe.z == 0.0) { out.clip = planar_clip(in.world, vec2<f32>(0.0)); }
    // Perspective interpolation returns NDC * clip-W; fragment position.w cancels it.
    out.ndc = out.clip.xy;
    out.world = world_delta(in.world, vec2<f32>(0.0));
    return out;
}

// Width of the blend band as a fraction of a cell. 1.0 is plain bilinear; 0.0 is nearest.
// Configurable per pane; a zero word from older callers retains the original default.
fn blend_width() -> f32 {
    return select(0.55, clamp(radar.blend_width, 0.05, 1.0), radar.blend_width > 0.0);
}

fn sharpen(t: f32) -> f32 {
    return smoothstep(0.5 - blend_width() * 0.5, 0.5 + blend_width() * 0.5, t);
}


// Negative tint reuses the auxiliary texture for a co-timed REF cut.
// The azimuth bins are identical. Gate origins and widths can differ.
fn passes_ref(gx: i32, gy: i32) -> bool {
    if (radar.tint >= 0.0) { return true; }
    let km = radar.first_gate_km + (f32(gx) + 0.5) * radar.gate_interval_km;
    let x = floor((km - radar.flag_west) / radar.flag_north);
    if (x < 0.0 || x >= radar.flag_nx) { return false; }
    return textureLoad(precip_flag_tex, vec2<i32>(i32(x), gy), 0).r >= u32(radar.flag_east);
}

// Precompute the original normalized stages once per changed sweep. Classification and
// operation order stay identical for both R8 and R16 source data.
fn smooth_gate(gx: i32, gy: i32, nbins: i32) -> f32 {
    let center = textureLoad(sweep_tex, vec2<i32>(gx, gy), 0).r;
    if (!passes_ref(gx, gy)) { return 0.0; }
    if (center < 2u) { return f32(center); }
    var radial_sum = 0.0;
    var radial_weight = 0.0;
    for (var j = -1; j <= 1; j++) {
        let y = (gy + j + nbins) % nbins;
        if (!passes_ref(gx, y) || textureLoad(sweep_tex, vec2<i32>(gx, y), 0).r < 2u) { continue; }
        var gate_sum = 0.0;
        var gate_weight = 0.0;
        for (var i = -1; i <= 1; i++) {
            let x = gx + i;
            if (x < 0 || x >= i32(textureDimensions(sweep_tex).x)) { continue; }
            let value = textureLoad(sweep_tex, vec2<i32>(x, y), 0).r;
            if (value < 2u || !passes_ref(x, y)) { continue; }
            let weight = select(1.0, 2.0, i == 0);
            gate_sum += f32(value) * weight;
            gate_weight += weight;
        }
        let weight = select(1.0, 2.0, j == 0);
        if (gate_weight == 0.0) { continue; }
        radial_sum += gate_sum / gate_weight * weight;
        radial_weight += weight;
    }
    return radial_sum / radial_weight;
}

@vertex
fn vs_smooth(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let corner = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    return vec4<f32>(corner[index], 0.0, 1.0);
}

@fragment
fn fs_smooth(@builtin(position) position: vec4<f32>) -> @location(0) u32 {
    return bitcast<u32>(smooth_gate(i32(position.x), i32(position.y),
        i32(textureDimensions(sweep_tex).y)));
}

fn display_gate(gx: i32, gy: i32, nbins: i32) -> f32 {
    if (radar.multipass < 0.5) {
        return f32(textureLoad(sweep_tex, vec2<i32>(gx, gy), 0).r);
    }
    return bitcast<f32>(textureLoad(smooth_tex, vec2<i32>(gx, gy), 0).r);
}

fn radar_color(in: VsOut) -> vec4<f32> {
    if (in.visible < 0.999) { discard; }
    var delta = in.world;
    if (camera.globe.z != 0.0 && in.surface == 0u) {
        let picked = globe_delta(in.ndc);
        if (picked.z < 0.0) { discard; }
        delta = picked.xy;
    } else if (in.surface == 0u) {
        delta = planar_delta(in.ndc * in.clip.w);
    }
    var relative = delta - world_delta(radar.origin.xy, radar.origin.zw);
    relative.x -= round(relative.x);
    let lat0 = radians(radar.radar_lat);
    let dlat = latitude_delta(lat0, relative.y);
    let dlon = relative.x * 2.0 * PI;
    let lat = lat0 + dlat;
    let ll = vec2<f32>(radar.radar_lon + degrees(dlon), degrees(lat));

    // Great-circle range (haversine) in km.
    let a = precise_sin(dlat * 0.5) * precise_sin(dlat * 0.5)
          + cos(lat0) * cos(lat) * precise_sin(dlon * 0.5) * precise_sin(dlon * 0.5);
    let range_km = 2.0 * R_EARTH_KM * asin(sqrt(clamp(a, 0.0, 1.0)));

    // Initial bearing (azimuth) from radar, degrees clockwise from north.
    let y = precise_sin(dlon) * cos(lat);
    let x = precise_sin(dlat) + precise_sin(lat0) * cos(lat) * 2.0 * precise_sin(dlon * 0.5) * precise_sin(dlon * 0.5);
    var az = atan2(y, x) * 180.0 / PI;
    az = az - floor(az / 360.0) * 360.0;

    // Map to texture coords.
    let gate_f = (range_km - radar.first_gate_km) / radar.gate_interval_km;
    if (gate_f < 0.0 || gate_f >= radar.gate_count) { discard; }
    let az_bin = az / 360.0 * radar.az_bins;

    let nbins = i32(radar.az_bins);
    // Carried as a float so the smoothed path can also interpolate the LUT lookup: a nearest
    // lookup quantizes back to the table's bands, which is what made smoothed data still show
    // hard color edges. The nearest path rounds at the end and stays bit-identical.
    var rawf: f32;
    let center_raw = textureLoad(sweep_tex, vec2<i32>(i32(gate_f), i32(az_bin) % nbins), 0).r;
    if (!passes_ref(i32(gate_f), i32(az_bin) % nbins)) { discard; }
    // Keep the holes in the actual sweep, even when smoothing valid neighbors.
    if (in.surface != 0u && center_raw < 2u) { discard; }
    if (radar.smoothing > 1.5 && center_raw == 1u) {
        // Range folding is a category, never a numeric input to interpolation.
        rawf = 1.0;
    } else if (radar.smoothing > 0.5) {
        // Bilinear over the four surrounding gates, blending only valid data cells
        // (raw >= 2). Interpolating raw indices is meaningful because each colormap is
        // monotonic in value across 2..=255.
        let gf = gate_f - 0.5;
        let af = az_bin - 0.5;
        let g0 = i32(floor(gf));
        let a0 = i32(floor(af));
        // Sharpened bilinear. Plain bilinear ramps linearly all the way across a gate, which
        // smears every edge in the field by a full gate — a hail core's boundary and the far side
        // of a hook both go soft, and the smoothing setting stops being usable for interrogation.
        // Squeezing the ramp into a band around the cell boundary keeps the interior of each gate
        // at its own value (crisp edges) while removing the staircase between them.
        let tg = sharpen(gf - floor(gf));
        let ta = sharpen(af - floor(af));
        var acc = 0.0;
        var wsum = 0.0;
        for (var i = 0; i < 2; i++) {
            for (var j = 0; j < 2; j++) {
                let gx = g0 + i;
                if (gx < 0 || gx >= i32(radar.gate_count)) { continue; }
                let gy = (a0 + j + nbins) % nbins;
                if (!passes_ref(gx, gy)) { continue; }
                let r = display_gate(gx, gy, nbins);
                if (r < 2.0) { continue; } // skip below-threshold / range-folded
                let wg = select(1.0 - tg, tg, i == 1);
                let wa = select(1.0 - ta, ta, j == 1);
                let w = wg * wa;
                acc += r * w;
                wsum += w;
            }
        }
        if (wsum <= 0.0) { discard; }
        rawf = acc / wsum;
    } else {
        let gx = i32(gate_f);
        let gy = i32(az_bin) % nbins;
        rawf = f32(textureLoad(sweep_tex, vec2<i32>(gx, gy), 0).r);
    }

    // Storm-relative velocity: shift the value-band index by the storm-motion component
    // along this radial. SRV = v_r - (mu*sin az + mv*cos az); motion_* are already in
    // raw-index units, so we shift the index directly. 0/1 (no-data / range-fold) pass through.
    if (radar.srv > 0.5 && rawf >= 2.0) {
        let az_rad = az * PI / 180.0;
        let delta = -(radar.motion_e * precise_sin(az_rad) + radar.motion_n * cos(az_rad));
        rawf = clamp(rawf + delta, 2.0, code_max());
    }

    // Which LUT row: 0 rain, 1 snow, 2 mix. Reflectivity cannot tell them apart — the same
    // 30 dBZ is a downpour or a heavy snow band — so the class comes from the MRMS surface
    // precipitation-type grid, sampled at this fragment's own position. Off the grid, or with
    // the tint off, everything falls back to row 0, which is the user's own table.
    var row: i32 = 0;
    if (radar.tint > 0.5) {
        // `ll` is degrees; `lon`/`lat` above were shadowed into radians for the range maths.
        let u = (ll.x - radar.flag_west) / (radar.flag_east - radar.flag_west);
        let v = (radar.flag_north - ll.y) / (radar.flag_north - radar.flag_south);
        if (u >= 0.0 && u < 1.0 && v >= 0.0 && v < 1.0) {
            let fx = i32(u * radar.flag_nx);
            let fy = i32(v * radar.flag_ny);
            let cls = textureLoad(precip_flag_tex, vec2<i32>(fx, fy), 0).r;
            row = min(i32(cls), 2);
        }
    }

    // REF never uses storm motion. R16 resolves the exact cutoff here
    // before the lower-resolution palette is interpolated.
    if (radar.srv == 0.0 && rawf >= 2.0 && rawf < radar.motion_e) { discard; }
    // The LUT encodes everything: 0 -> transparent, 1 -> range-fold, 2..255 -> value band,
    // threshold baked into the alpha. Colormap selection is the choice of LUT, so the shader
    // is moment-agnostic.
    let last = f32(textureDimensions(lut_tex).x - 1u);
    let palette_index = select(rawf, 2.0 + (rawf - 2.0) / (code_max() - 2.0) * (last - 2.0), rawf >= 2.0 && (code_max() > 255.0 || last != 255.0));
    var color: vec4<f32>;
    if (radar.smoothing > 0.5 || code_max() > 255.0) {
        // Blend adjacent LUT entries. Only ever adjacent, so this stays correct for the diverging
        // velocity maps too — the zero crossing spans two neighbouring bands.
        let i0 = i32(floor(palette_index));
        let a = textureLoad(lut_tex, vec2<i32>(i0, row), 0);
        let b = textureLoad(lut_tex, vec2<i32>(min(i0 + 1, i32(last)), row), 0);
        color = mix(a, b, fract(palette_index));
    } else {
        color = textureLoad(lut_tex, vec2<i32>(i32(round(palette_index)), row), 0);
    }
    let sector = u32(az * 2.0) % 720u;
    color.a *= radar.sector_opacity[sector / 4u][sector % 4u];
    if (color.a == 0.0) { discard; }
    return color;
}

// The bounded mesh supplies intensity relief. Its samples may be several gates
// apart. Bring missing/filtered vertices to ground level and keep their triangles
// so radar_color can find isolated returns between them at full sweep resolution.
@vertex
fn vs_surface(@builtin(vertex_index) vertex: u32) -> VsOut {
    let cols = min(u32(radar.gate_count) - 1u, 256u);
    let rows = min(u32(radar.az_bins), 360u);
    let cell = vertex / 6u;
    let corner = array<vec2<u32>, 6>(vec2<u32>(0u,0u), vec2<u32>(1u,0u),
        vec2<u32>(0u,1u), vec2<u32>(0u,1u), vec2<u32>(1u,0u), vec2<u32>(1u,1u))[vertex % 6u];
    let grid = vec2<u32>(cell % cols, cell / cols) + corner;
    let gate = u32(round(f32(grid.x) * (radar.gate_count - 1.0) / f32(cols)));
    let radial = u32(round(f32(grid.y) * radar.az_bins / f32(rows))) % u32(radar.az_bins);
    let raw = display_gate(i32(gate), i32(radial), i32(radar.az_bins));
    let normalized = clamp((raw - 2.0) / (code_max() - 2.0), 0.0, 1.0);
    let last = f32(textureDimensions(lut_tex).x - 1u);
    let index = i32(round(2.0 + normalized * (last - 2.0)));
    let alpha = textureLoad(lut_tex, vec2<i32>(index, 0), 0).a;
    let height = select(0.0, normalized * normalized * camera.radar_height, raw >= 2.0 && (radar.srv > 0.5 || raw >= radar.motion_e) && alpha > 0.0);
    let azimuth = (f32(radial) + 0.5) / radar.az_bins * 2.0 * PI;
    // Cover the first and last half-gates. The fragment trims the range exactly.
    let radius = select(f32(gate) + 0.5, radar.gate_count, grid.x == cols);
    let distance = (radar.first_gate_km + select(radius, 0.0, grid.x == 0u) * radar.gate_interval_km) / R_EARTH_KM;
    let lat0 = radians(radar.radar_lat);
    let sl0 = precise_sin(lat0);
    let cl0 = cos(lat0);
    let drop = -2.0 * precise_sin(distance * 0.5) * precise_sin(distance * 0.5);
    let ds = sl0 * drop + cl0 * precise_sin(distance) * cos(azimuth);
    let sl = clamp(sl0 + ds, -0.999999, 0.999999);
    let lat = asin(sl);
    let q = ds / (1.0 - sl * sl0);
    var dn = q + q * q * q / 3.0;
    if (abs(q) >= 0.001) { dn = 0.5 * log((1.0 + q) / (1.0 - q)); }
    let dl = atan2(precise_sin(azimuth) * precise_sin(distance) * cl0, cl0 * cl0 + drop - sl0 * ds);
    var delta = world_delta(radar.origin.xy, radar.origin.zw) + vec2<f32>(dl, -dn) / (2.0 * PI);
    delta.x -= round(delta.x);
    var out: VsOut;
    out.world = delta;
    out.ndc = vec2<f32>(0.0);
    out.surface = 1u;
    out.visible = 1.0;
    if (camera.globe.z != 0.0) {
        let projected = project_delta(delta);
        // Radial displacement away from the sphere; backside remains hidden.
        let factor = 1.0 + height * 2.0 * PI * cos(lat);
        out.clip = vec4<f32>(projected.xy * factor, clamp(0.5 - projected.z * factor * 0.49, 0.0, 1.0), 1.0);
        if (projected.z <= 0.0) { out.visible = 0.0; }
    } else {
        let q = delta / camera.world_per_pixel * vec2<f32>(1.0, -1.0);
        let rotated = vec2<f32>(camera.planar.x * q.x - camera.planar.y * q.y,
            camera.planar.y * q.x + camera.planar.x * q.y);
        let cp = camera.planar.z;
        let sp = sqrt(max(0.0, 1.0 - cp * cp));
        let viewport_height = 2.0 / abs(camera.scale.y * camera.world_per_pixel);
        let focal = viewport_height / (2.0 * tan(PI / 8.0));
        let z = height / camera.world_per_pixel;
        let w = 1.0 + (rotated.y * sp - z * cp) / focal;
        let xy = vec2<f32>(rotated.x, rotated.y * cp + z * sp);
        let scale = camera.scale * camera.world_per_pixel * vec2<f32>(1.0, -1.0);
        out.clip = vec4<f32>(xy * scale, w * 1.00001 - 0.0100001, w);
    }
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return radar_color(in);
}
@fragment
fn fs_surface(in: VsOut) -> @location(0) vec4<f32> {
    let color = radar_color(in);
    return vec4<f32>(color.rgb * color.a, color.a);
}
