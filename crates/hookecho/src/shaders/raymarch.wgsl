// Maximum-intensity-projection raymarch of a 3D reflectivity volume.
//
// A fullscreen triangle casts one ray per pixel from an orbit camera, intersects the volume's
// axis-aligned box, marches it taking the max reflectivity index, and colors that via the
// reflectivity LUT. Empty rays are transparent so the egui window background shows through.

struct Uniforms {
    ray_basis: mat4x4<f32>,
    cam_pos: vec4<f32>,
    box_min: vec4<f32>,
    box_max: vec4<f32>,
    dims: vec4<f32>, // nx, ny, nz, step_count
    // x: minimum index; y: first-crossing surface mode; z: beam overlay; w: tilt count.
    ctl: vec4<f32>,
    // Slab bounds as fractions of the full box, so slicing narrows what is marched without
    // changing how a world position maps to a voxel.
    clip_min: vec4<f32>,
    clip_max: vec4<f32>,
    beam_tilts: array<vec4<f32>, 3>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var vol: texture_3d<u32>;
@group(0) @binding(2) var lut: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    var p = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    var o: VsOut;
    o.pos = vec4<f32>(p[vid], 0.0, 1.0);
    o.ndc = p[vid];
    return o;
}

// Experimental measured-only projection. Each node owns half an interval on
// either side. Visit every cell with a nonzero ray segment, even when the ray
// only clips a corner. Advancing tied axes together avoids off-ray samples.
fn project_cells(entry: vec3<f32>, exit_pos: vec3<f32>, cells: vec3<f32>,
                 threshold: u32, surface: bool) -> u32 {
    let origin = clamp(entry, vec3<f32>(0.0), vec3<f32>(1.0)) * cells;
    let delta = clamp(exit_pos, vec3<f32>(0.0), vec3<f32>(1.0)) * cells - origin;
    let stride = sign(delta);
    let moving = delta != vec3<f32>(0.0);
    let divisor = select(vec3<f32>(1.0), delta, moving);
    var node = floor(origin + 0.5);
    var start = 0.0;
    var best = 0u;
    // There are at most nx-1 + ny-1 + nz-1 interior boundary crossings.
    let limit = i32(cells.x + cells.y + cells.z) + 1;
    for (var i = 0; i < limit; i++) {
        let boundary = node + 0.5 * stride;
        let times = select(vec3<f32>(2.0), (boundary - origin) / divisor, moving);
        let end = min(times.x, min(times.y, times.z));
        if (end > start) {
            let idx = textureLoad(vol, vec3<i32>(node), 0).r;
            if (idx >= threshold && idx > best) {
                if (surface || idx == 255u) { return idx; }
                best = idx;
            }
        }
        if (end >= 1.0) { break; }
        node += select(vec3<f32>(0.0), stride, times == vec3<f32>(end));
        start = end;
    }
    return best;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let ro = u.cam_pos.xyz;
    let rd = (u.ray_basis * vec4<f32>(in.ndc, 1.0, 0.0)).xyz;

    // Slab intersection with the (possibly sliced) volume box.
    let full_span = u.box_max.xyz - u.box_min.xyz;
    let cmin = u.box_min.xyz + u.clip_min.xyz * full_span;
    let cmax = u.box_min.xyz + u.clip_max.xyz * full_span;
    let inv = 1.0 / rd;
    let t0s = (cmin - ro) * inv;
    let t1s = (cmax - ro) * inv;
    let tsmall = min(t0s, t1s);
    let tbig = max(t0s, t1s);
    let tmin = max(max(tsmall.x, tsmall.y), max(tsmall.z, 0.0));
    let tmax = min(min(tbig.x, tbig.y), tbig.z);
    if (tmax <= tmin) {
        discard;
    }

    let steps = i32(u.dims.w);
    // Voxel lookup always uses the full box: slicing must not restretch the texture.
    let span = full_span;
    let dims = vec3<f32>(u.dims.x, u.dims.y, u.dims.z);
    // Below the threshold a voxel is treated as empty, so raising it carves the weak echo away
    // and leaves the cores standing on their own.
    let floor_idx = u32(max(u.ctl.x, 2.0));
    let surface = u.ctl.y > 0.5;
    let show_beams = u.ctl.z > 0.5;
    let beam_count = i32(u.ctl.w);
    var max_idx: u32 = 0u;
    var beam_hit = false;
    // Zero steps selects boundary traversal for the research harness only.
    if (steps == 0 && !show_beams) {
        let entry = (ro + rd * tmin - u.box_min.xyz) / span;
        let exit_pos = (ro + rd * tmax - u.box_min.xyz) / span;
        max_idx = project_cells(entry, exit_pos, dims - 1.0, floor_idx, surface);
    }
    for (var s = 0; s < steps; s = s + 1) {
        let t = tmin + (tmax - tmin) * (f32(s) + 0.5) / f32(steps);
        let pos = ro + rd * t;
        let uvw = (pos - u.box_min.xyz) / span;
        // CPU grid nodes include both endpoints. Choose the nearest node on
        // that lattice, including the two half-width edge cells.
        let voxel = vec3<i32>(floor(clamp(uvw, vec3<f32>(0.0), vec3<f32>(1.0)) * (dims - 1.0) + 0.5));
        let idx = textureLoad(vol, voxel, 0).r;
        if (show_beams) {
            // The volume is 300 km wide and 18 km tall. The small-angle 4/3-earth beam equation
            // is sub-voxel accurate here and avoids twelve square roots per ray step.
            let ground_km = length((uvw.xy - vec2<f32>(0.5)) * 300.0);
            let height_km = uvw.z * 18.0;
            for (var i = 0; i < 12; i = i + 1) {
                if (i >= beam_count) { break; }
                let tilt = u.beam_tilts[i / 4][i % 4] * 0.01745329252;
                let beam_km = ground_km * tan(tilt) + ground_km * ground_km / 16988.0;
                if (abs(height_km - beam_km) < 0.12) {
                    beam_hit = true;
                }
            }
        }
        if (idx >= floor_idx && idx > max_idx) {
            max_idx = idx;
            if (surface) {
                break;
            }
        }
    }

    if (max_idx < floor_idx && !beam_hit) {
        discard;
    }
    if (max_idx < floor_idx) {
        return vec4<f32>(0.12, 0.55, 0.62, 0.38);
    }
    let color = textureLoad(lut, vec2<i32>(i32(max_idx), 0), 0);
    // Opacity ramps from the threshold, not from zero: with a 45 dBZ floor the surviving cores
    // read solid instead of uniformly hazy.
    let head = max(255.0 - f32(floor_idx), 1.0);
    let alpha = color.a * select(clamp((f32(max_idx) - f32(floor_idx)) / head * 1.6 + 0.15, 0.0, 1.0), 0.92, surface);
    let rgb = select(color.rgb, mix(color.rgb, vec3<f32>(0.32, 0.95, 1.0), 0.45), beam_hit);
    return vec4<f32>(rgb * alpha, alpha);
}
