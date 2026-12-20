//! 3D reflectivity raymarch: a fullscreen-triangle MIP raymarch of a volume texture, rendered
//! into an egui rect via an `egui_wgpu` paint callback (mirrors the map callback pattern).

use glam::{Mat4, Vec3};

/// Raymarch uniform block (matches `shaders/raymarch.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Uniforms {
    ray_basis: [[f32; 4]; 4],
    cam_pos: [f32; 4],
    box_min: [f32; 4],
    box_max: [f32; 4],
    dims: [f32; 4], // nx, ny, nz, step_count
    ctl: [f32; 4],  // minimum reflectivity index to draw; rest spare
    clip_min: [f32; 4],
    clip_max: [f32; 4],
    beam_tilts: [[f32; 4]; 3],
}

/// A new volume grid to upload: `data` is `n×n×nz` R8 indices, `lut` a 256-entry RGBA table.
pub struct Volume3dUpload {
    pub data: Vec<u8>,
    pub n: u32,
    pub nz: u32,
    pub lut: Vec<u8>,
}

/// Box extents of the rendered volume (z exaggerated for legibility).
const BOX_MIN: Vec3 = Vec3::new(-1.0, -1.0, 0.0);
const BOX_MAX: Vec3 = Vec3::new(1.0, 1.0, 0.5);

/// What the viewer is looking at, beyond the camera: the reflectivity floor and the slab the
/// raymarch is confined to. Defaults draw the whole volume, which is the old behaviour.
#[derive(Clone, Copy, Debug)]
pub struct View3d {
    /// Minimum volume index (2..=255) a voxel must reach to be drawn. 2 = everything.
    pub threshold_idx: f32,
    /// Slab bounds as fractions of the box, `[x0, x1, y0, y1, z0, z1]`.
    pub clip: [f32; 6],
    /// Stop at the first threshold crossing instead of projecting the ray's maximum.
    pub surface: bool,
}

impl Default for View3d {
    fn default() -> Self {
        Self {
            threshold_idx: 2.0,
            clip: [0.0, 1.0, 0.0, 1.0, 0.0, 1.0],
            surface: false,
        }
    }
}

/// Orbit-camera uniforms: azimuth/elevation in degrees, `dist` from the box center, view `aspect`.
#[allow(clippy::too_many_arguments)]
pub fn orbit_uniform(
    az_deg: f32,
    el_deg: f32,
    dist: f32,
    aspect: f32,
    n: u32,
    nz: u32,
    steps: u32,
    v3: View3d,
    show_beams: bool,
    beam_tilts: &[f32],
) -> Uniforms {
    let center = (BOX_MIN + BOX_MAX) * 0.5;
    let (az, el) = (az_deg.to_radians(), el_deg.to_radians());
    let dir = Vec3::new(el.cos() * az.sin(), el.cos() * az.cos(), el.sin());
    let eye = center + dir * dist;
    // Build a camera-space ray basis directly. Inverting a perspective
    // matrix and subtracting the camera position loses precision at grazes.
    let forward = -dir.normalize();
    let right = forward.cross(Vec3::Z).normalize();
    let up = right.cross(forward);
    let slope = 22.5_f32.to_radians().tan();
    let basis = Mat4::from_cols(
        (right * slope * aspect.max(0.1)).extend(0.),
        (up * slope).extend(0.),
        forward.extend(0.),
        glam::Vec4::W,
    );
    let mut packed_tilts = [[0.0; 4]; 3];
    for (slot, tilt) in packed_tilts
        .iter_mut()
        .flatten()
        .zip(beam_tilts.iter().copied())
    {
        *slot = tilt;
    }
    Uniforms {
        ray_basis: basis.to_cols_array_2d(),
        cam_pos: [eye.x, eye.y, eye.z, 1.0],
        box_min: [BOX_MIN.x, BOX_MIN.y, BOX_MIN.z, 0.0],
        box_max: [BOX_MAX.x, BOX_MAX.y, BOX_MAX.z, 0.0],
        dims: [n as f32, n as f32, nz as f32, steps as f32],
        ctl: [
            v3.threshold_idx,
            if v3.surface { 1.0 } else { 0.0 },
            if show_beams { 1.0 } else { 0.0 },
            beam_tilts.len().min(12) as f32,
        ],
        clip_min: [v3.clip[0], v3.clip[2], v3.clip[4], 0.0],
        clip_max: [v3.clip[1], v3.clip[3], v3.clip[5], 0.0],
        beam_tilts: packed_tilts,
    }
}

/// Convert a dBZ threshold into the volume's 2..=255 index space. `range` is the volume's
/// `(value_min, value_max)`; the mapping mirrors `volume3d::build`.
pub fn threshold_index(dbz: f32, range: (f32, f32)) -> f32 {
    let (lo, hi) = range;
    let span = (hi - lo).max(f32::EPSILON);
    (2.0 + ((dbz - lo) / span) * 253.0).clamp(2.0, 255.0)
}

struct Gpu {
    _tex: wgpu::Texture,
    _lut: wgpu::Texture,
    bind_group: wgpu::BindGroup,
}

/// Long-lived raymarch resources (pipeline + latest volume), stored in egui's callback map.
///
/// The pipeline is built the first time a 3D volume is uploaded, not at startup: compiling the
/// raymarch shader costs real time on a phone's driver, and most sessions never open the 3D view.
/// The target format the 3D pipeline must be compiled against, parked in the callback resources
/// so the first 3D frame can build [`Volume3dResources`] itself.
#[derive(Clone, Copy)]
pub struct Volume3dFormat(pub wgpu::TextureFormat);

pub struct Volume3dResources {
    format: wgpu::TextureFormat,
    pipeline: Option<wgpu::RenderPipeline>,
    bgl: wgpu::BindGroupLayout,
    uniform_buf: wgpu::Buffer,
    gpu: Option<Gpu>,
}

impl Volume3dResources {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("raymarch_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("raymarch_uniform"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            format,
            pipeline: None,
            bgl,
            uniform_buf,
            gpu: None,
        }
    }

    /// Compile the raymarch pipeline on first use.
    fn ensure_pipeline(&mut self, device: &wgpu::Device) {
        if self.pipeline.is_some() {
            return;
        }
        let format = self.format;
        let bgl = &self.bgl;
        let shader = device.create_shader_module(wgpu::include_wgsl!("shaders/raymarch.wgsl"));
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("raymarch_layout"),
            bind_group_layouts: &[Some(bgl)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("raymarch_pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    // Premultiplied alpha (shader outputs rgb*a, a).
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        self.pipeline = Some(pipeline);
    }

    fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, up: &Volume3dUpload) {
        // Every route to a 3D draw goes through here (the egui callback and `render_once`), so
        // this is the one place the pipeline has to exist by.
        self.ensure_pipeline(device);
        let size = wgpu::Extent3d {
            width: up.n,
            height: up.n,
            depth_or_array_layers: up.nz,
        };
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("volume3d_tex"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::R8Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &up.data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(up.n),
                rows_per_image: Some(up.n),
            },
            size,
        );
        let lut_size = wgpu::Extent3d {
            width: 256,
            height: 1,
            depth_or_array_layers: 1,
        };
        let lut = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("volume3d_lut"),
            size: lut_size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: crate::render::palette_format(self.format),
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &lut,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &up.lut,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(256 * 4),
                rows_per_image: Some(1),
            },
            lut_size,
        );
        let tex_view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let lut_view = lut.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("raymarch_bg"),
            layout: &self.bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&tex_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&lut_view),
                },
            ],
        });
        self.gpu = Some(Gpu {
            _tex: tex,
            _lut: lut,
            bind_group,
        });
    }

    fn record(&self, pass: &mut wgpu::RenderPass<'_>) {
        if let (Some(gpu), Some(pipeline)) = (&self.gpu, &self.pipeline) {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &gpu.bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    /// Upload a volume + camera and raymarch it once into `view` (headless verify harness).
    pub fn render_once(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        view: &wgpu::TextureView,
        upload: &Volume3dUpload,
        uniform: Uniforms,
        clear: wgpu::Color,
    ) {
        self.upload(device, queue, upload);
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&uniform));
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("raymarch_headless"),
        });
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("raymarch_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.record(&mut pass);
        }
        queue.submit(Some(enc.finish()));
    }
}

/// Per-frame raymarch draw: an optional new volume upload + the current camera uniforms.
pub struct Volume3dCallback {
    pub upload: Option<Volume3dUpload>,
    pub uniform: Uniforms,
}

impl egui_wgpu::CallbackTrait for Volume3dCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &egui_wgpu::ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        // Built on first use rather than at startup: the raymarch pipeline is a few hundred ms
        // of shader compilation in front of the first frame, for a window most sessions never
        // open. `Volume3dFormat` is inserted at startup so we know what to compile against.
        if resources.get::<Volume3dResources>().is_none() {
            if let Some(Volume3dFormat(fmt)) = resources.get::<Volume3dFormat>().copied() {
                resources.insert(Volume3dResources::new(device, fmt));
            }
        }
        if let Some(res) = resources.get_mut::<Volume3dResources>() {
            if let Some(up) = &self.upload {
                res.upload(device, queue, up);
            }
            queue.write_buffer(&res.uniform_buf, 0, bytemuck::bytes_of(&self.uniform));
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        if let Some(res) = resources.get::<Volume3dResources>() {
            res.record(pass);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_mode_is_carried_only_in_the_uniform() {
        let view = View3d {
            surface: true,
            ..Default::default()
        };
        let uniform = orbit_uniform(30.0, 25.0, 3.0, 1.0, 32, 16, 96, view, false, &[]);
        assert_eq!(uniform.ctl[1], 1.0);
    }

    #[test]
    fn beam_tilts_are_bounded_and_packed_for_the_shader() {
        let tilts = (0..20).map(|i| i as f32 + 0.5).collect::<Vec<_>>();
        let uniform = orbit_uniform(
            30.0,
            25.0,
            3.0,
            1.0,
            32,
            16,
            96,
            View3d::default(),
            true,
            &tilts,
        );
        assert_eq!(uniform.ctl[2..], [1.0, 12.0]);
        assert_eq!(uniform.beam_tilts[0], [0.5, 1.5, 2.5, 3.5]);
        assert_eq!(uniform.beam_tilts[2], [8.5, 9.5, 10.5, 11.5]);
    }
}

#[cfg(all(test, feature = "experimental-volume", not(target_arch = "wasm32")))]
#[path = "render3d_validation.rs"]
mod validation;
