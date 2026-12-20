//! Headless slice and oblique projection audits using the viewer's GPU pipeline and actual archive data.
use super::*;
use crate::headless::{new_target, read_target};
use wxdata::{
    level2,
    volume3d::native::{MeasuredGrid, NativeVolume},
};

const N: usize = 65;
const NZ: usize = 25;

// A reversible diagnostic color with three base-eight digits. Even at the
// minimum alpha (0.15) adjacent levels differ by more than five output bytes.
fn diagnostic(index: u8) -> [u8; 4] {
    [
        (index & 7) * 36,
        ((index >> 3) & 7) * 36,
        (index >> 6) * 36,
        255,
    ]
}

fn diagnostic_color(index: u8, surface: bool) -> [u8; 4] {
    let alpha = if index == 0 {
        0.
    } else if surface {
        0.92
    } else {
        ((index as f32 - 2.) / 253. * 1.6 + 0.15).min(1.)
    };
    diagnostic(index).map(|v| (v as f32 * alpha).round() as u8)
}
fn channel_error(index: u8, surface: bool, pixel: &[u8; 4]) -> u8 {
    diagnostic_color(index, surface)
        .into_iter()
        .zip(pixel)
        .map(|(v, &p)| p.abs_diff(v))
        .max()
        .unwrap()
}

#[test]
fn diagnostic_identifies_each_index_after_blending() {
    for surface in [false, true] {
        for i in 2..=255u8 {
            let p = diagnostic_color(i, surface);
            for j in (0..i).filter(|&j| j != 1) {
                assert!(channel_error(j, surface, &p) > 2);
            }
        }
    }
}

fn recorded_grids() -> [MeasuredGrid; 2] {
    let scan =
        level2::decode_volume(std::fs::read(std::env::var_os("HOOKECHO_VOLUME").unwrap()).unwrap())
            .unwrap();
    let cuts = level2::cut_chronology(&scan);
    let start = cuts.iter().map(|c| c.started_at_ms).min().unwrap();
    let native = NativeVolume::new(&scan, start, cuts.last().unwrap().ended_at_ms).unwrap();
    [
        native.measured_grid(N, NZ, 150., 18.).unwrap(),
        native.peak_grid(N, NZ, 150., 18.).unwrap(),
    ]
}

fn diagnostic_upload(grid: &MeasuredGrid) -> Volume3dUpload {
    let data = grid.texture();
    assert!(data.iter().any(|&v| v != 0));
    Volume3dUpload {
        data,
        n: grid.n as u32,
        nz: grid.nz as u32,
        lut: (0..=255u8).flat_map(diagnostic).collect(),
    }
}

#[test]
#[ignore = "gpu, requires HOOKECHO_VOLUME"]
fn measured_slices_agree_with_cpu() {
    const SIZE: usize = (N - 1) * 4;
    for grid in recorded_grids() {
        eprintln!("grid {:?}", grid.aggregation());
        let upload = diagnostic_upload(&grid);
        let (device, queue) = gpu();
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut resources = Volume3dResources::new(&device, format);
        let target = new_target(&device, format, SIZE as u32);
        let view = target.create_view(&Default::default());
        let mut mismatches = 0;
        let mut echoes = 0;
        let mut largest = 0;
        for k in 0..NZ {
            // A narrow physical slab with one midpoint sample. Aim the camera
            // rays at this altitude, keeping east right and north up.
            let mut u = orbit_uniform(
                0.,
                45.,
                3.,
                1.,
                N as u32,
                NZ as u32,
                1,
                View3d::default(),
                false,
                &[],
            );
            let z = k as f32 / (NZ - 1) as f32;
            const HALF_SLAB: f32 = 0.00005;
            u.clip_min[2] = (z - HALF_SLAB).max(0.);
            u.clip_max[2] = (z + HALF_SLAB).min(1.);
            u.box_max[2] = grid.top_km as f32 / grid.half_km as f32;
            u.cam_pos = [0., 0., 3., 1.];
            u.ray_basis = Mat4::from_scale(Vec3::new(1., 1., z * u.box_max[2] - u.cam_pos[2]))
                .to_cols_array_2d();
            resources.render_once(&device, &queue, &view, &upload, u, wgpu::Color::TRANSPARENT);
            let pixels = read_target(&device, &queue, &target, SIZE as u32);
            for (i, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
                // Four pixel centers per physical grid interval. The two on
                // each side of its midpoint belong to different sample nodes.
                let x = (i % SIZE + 2) / 4;
                let y = N - 1 - (i / SIZE + 2) / 4;
                let index = upload.data[(k * N + y) * N + x];
                let delta = channel_error(index, false, pixel);
                largest = largest.max(delta);
                mismatches += usize::from(delta > 1);
                echoes += usize::from(index != 0);
            }
        }
        eprintln!(
            "{} pixels, {echoes} echoes, {mismatches} discrepancies, max channel delta {largest}",
            SIZE * SIZE * NZ
        );
        assert_eq!(mismatches, 0);
    }
}

fn gpu() -> (wgpu::Device, wgpu::Queue) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let instance = wgpu::Instance::default();
    let adapter = rt
        .block_on(instance.request_adapter(&Default::default()))
        .unwrap();
    rt.block_on(adapter.request_device(&Default::default()))
        .unwrap()
}

// Calculate the path independently in f64 by intersecting the camera ray with
// every node boundary. This detects cells skipped by a fixed-step march, even
// when each of the individual texture reads is correct.
fn exact_projection(u: &Uniforms, upload: &Volume3dUpload, x: f64, y: f64) -> u8 {
    use glam::{DVec3, DVec4};
    let dir =
        (Mat4::from_cols_array_2d(&u.ray_basis).as_dmat4() * DVec4::new(x, y, 1., 0.)).truncate();
    let eye = DVec4::from(u.cam_pos.map(f64::from)).truncate();
    let low = DVec4::from(u.box_min.map(f64::from)).truncate();
    let high = DVec4::from(u.box_max.map(f64::from)).truncate();
    let cells = DVec3::new(
        (upload.n - 1).into(),
        (upload.n - 1).into(),
        (upload.nz - 1).into(),
    );
    let origin = (eye - low) * cells / (high - low);
    let slope = dir * cells / (high - low);
    let near = (DVec4::from(u.clip_min.map(f64::from)).truncate() * cells - origin) / slope;
    let far = (DVec4::from(u.clip_max.map(f64::from)).truncate() * cells - origin) / slope;
    let start = near.min(far).max_element().max(0.);
    let end = near.max(far).min_element();
    if start >= end {
        return 0;
    }
    let mut hits = vec![start, end];
    for axis in 0..3 {
        for n in 0..cells[axis] as u32 {
            let t = (n as f64 + 0.5 - origin[axis]) / slope[axis];
            if t > start && t < end {
                hits.push(t);
            }
        }
    }
    hits.sort_unstable_by(f64::total_cmp);
    let mut best = 0;
    for pair in hits.windows(2) {
        if pair[0] == pair[1] {
            continue;
        }
        let p = (origin + slope * (0.5 * (pair[0] + pair[1])))
            .round()
            .as_uvec3();
        let index = upload.data[((p.z * upload.n + p.y) * upload.n + p.x) as usize];
        if index >= u.ctl[0] as u8 {
            if u.ctl[1] > 0.5 {
                return index;
            }
            best = best.max(index);
        }
    }
    best
}

#[test]
#[ignore = "gpu, requires HOOKECHO_VOLUME"]
fn measured_oblique_projections() {
    const SIZE: u32 = 128;
    for grid in recorded_grids() {
        eprintln!("grid {:?}", grid.aggregation());
        let upload = diagnostic_upload(&grid);
        let (device, queue) = gpu();
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut resources = Volume3dResources::new(&device, format);
        let target = new_target(&device, format, SIZE);
        let view = target.create_view(&Default::default());
        for (az, el, surface) in [(30., 25., false), (211., 8., false), (131., 52., true)] {
            let controls = if surface {
                View3d {
                    surface: true,
                    threshold_idx: 68.,
                    clip: [0.15, 0.85, 0., 1., 0., 0.7],
                }
            } else {
                View3d::default()
            };
            let mut u = orbit_uniform(
                az,
                el,
                3.,
                1.,
                upload.n,
                upload.nz,
                256,
                controls,
                false,
                &[],
            );
            let height = grid.top_km as f32 / grid.half_km as f32;
            // Translate the camera and its point of aim together to the new box center.
            let offset = (height - u.box_max[2]) / 2.;
            u.box_max[2] = height;
            u.cam_pos[2] += offset;
            let expected: Vec<_> = (0..SIZE * SIZE)
                .map(|i| {
                    let ndc = |v: u32| 2. * (v as f64 + 0.5) / SIZE as f64 - 1.;
                    exact_projection(&u, &upload, ndc(i % SIZE), -ndc(i / SIZE))
                })
                .collect();
            for steps in [96, 160, 256, 0] {
                u.dims[3] = steps as f32;
                resources.render_once(&device, &queue, &view, &upload, u, wgpu::Color::TRANSPARENT);
                let pixels = read_target(&device, &queue, &target, SIZE);
                assert_eq!(pixels.len(), expected.len() * 4);
                let mut differences = 0;
                let mut missed = 0;
                let mut extra = 0;
                for (&index, pixel) in expected.iter().zip(pixels.as_chunks::<4>().0) {
                    differences += usize::from(channel_error(index, surface, pixel) > 1);
                    missed += usize::from(index > 0 && pixel[3] == 0);
                    extra += usize::from(index == 0 && pixel[3] > 0);
                }
                let echoes = expected.iter().filter(|&&i| i != 0).count();
                eprintln!(
                "projection az {az} el {el} steps {steps} echoes {echoes} differences {differences} missed {missed} extra {extra}"
            );
                if steps == 0 {
                    assert_eq!(
                        differences, 0,
                        "boundary traversal changed the selected index"
                    );
                }
            }
        }
    }
}
