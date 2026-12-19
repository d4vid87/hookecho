//! Offscreen GPU setup, texture readback and image encoding.

use super::{clear_color, dimensions, size};
use crate::render::{MapCallback, RenderResources};

/// Create a headless GPU device/queue.
pub(super) fn init_gpu(
    rt: &tokio::runtime::Runtime,
) -> anyhow::Result<(wgpu::Device, wgpu::Queue, wgpu::Adapter)> {
    let instance = wgpu::Instance::default();
    let adapter = rt.block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        // `HOOKECHO_GPU_FALLBACK=1` forces the software adapter (lavapipe in CI) so the
        // golden-image test compares the same rasterizer everywhere.
        force_fallback_adapter: std::env::var("HOOKECHO_GPU_FALLBACK").is_ok(),
        compatible_surface: None,
    }))?;
    let (device, queue) =
        rt.block_on(adapter.request_device(&wgpu::DeviceDescriptor { required_features: adapter.features() & crate::gpu_metrics::FEATURES, ..Default::default() }))?;
    Ok((device, queue, adapter))
}

/// Read a `size×size` RGBA render target back to a tightly-packed byte vec.
pub(crate) fn read_target(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    target: &wgpu::Texture,
    size: u32,
) -> Vec<u8> {
    let bytes_per_pixel = 4u32;
    let unpadded = size * bytes_per_pixel;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded = unpadded.div_ceil(align) * align;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: (padded * size) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder =
        device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(size),
            },
        },
        wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(encoder.finish()));
    let slice = buffer.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let _ = rx.recv();
    let mapped = slice.get_mapped_range();
    let mut rgba = Vec::with_capacity((unpadded * size) as usize);
    for row in 0..size {
        let start = (row * padded) as usize;
        rgba.extend_from_slice(&mapped[start..start + unpadded as usize]);
    }
    drop(mapped);
    buffer.unmap();
    rgba
}

pub(crate) fn new_target(device: &wgpu::Device, format: wgpu::TextureFormat, size: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("headless_target"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// Draw one prepared pane to a fresh target and read it back.
pub(super) fn draw_and_read(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    res: &RenderResources,
    pane: u32,
) -> Vec<u8> {
    let target = new_target(device, wgpu::TextureFormat::Rgba8UnormSrgb, size());
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    res.draw_pane(
        device,
        queue,
        &view,
        pane,
        clear_color(),
    );
    read_target(device, queue, &target, size())
}

pub(super) fn save_rgba(rgba: &[u8], out_path: &str) -> anyhow::Result<()> {
    image::save_buffer(out_path, rgba, size(), size(), image::ColorType::Rgba8)?;
    println!("wrote {out_path}");
    Ok(())
}

/// Shared: create an offscreen GPU, render `cb`, read the target back, and save a PNG.
pub(super) fn render_to_png(
    rt: &tokio::runtime::Runtime,
    cb: MapCallback,
    out_path: &str,
) -> anyhow::Result<()> {
    render_to_png_stamped(rt, cb, out_path, None)
}

/// As [`render_to_png`], with `stamp` painted onto the pixels after readback and before the file
/// is written. The chrome is drawn on the CPU precisely so it cannot vary with the adapter — see
/// `chrome.rs`.
pub(super) fn render_to_png_stamped(
    rt: &tokio::runtime::Runtime,
    cb: MapCallback,
    out_path: &str,
    stamp: Option<&crate::chrome::Stamp>,
) -> anyhow::Result<()> {
    let (device, queue, adapter) = init_gpu(rt)?;
    println!("adapter: {}", adapter.get_info().name);

    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut res = RenderResources::new(&device, format);

    let (width, height) = dimensions();
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("headless_target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    res.render_once(
        &device,
        &queue,
        &view,
        &cb,
        clear_color(),
    );

    let bytes_per_pixel = 4u32;
    let unpadded = width * bytes_per_pixel;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded = unpadded.div_ceil(align) * align;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: (padded * height) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder =
        device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(encoder.finish()));

    let slice = buffer.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    rx.recv()??;

    let mapped = slice.get_mapped_range();
    let mut rgba = Vec::with_capacity((unpadded * height) as usize);
    for row in 0..height {
        let start = (row * padded) as usize;
        rgba.extend_from_slice(&mapped[start..start + unpadded as usize]);
    }
    drop(mapped);
    buffer.unmap();

    if let Some(stamp) = stamp {
        crate::chrome::draw(&mut rgba, width, height, stamp);
    }
    save_render_image(out_path, &rgba, width, height)?;
    println!("wrote {out_path}");
    Ok(())
}

pub(super) fn save_render_image(path: &str, rgba: &[u8], width: u32, height: u32) -> anyhow::Result<()> {
    if std::path::Path::new(path).extension().and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg")) {
        let rgb: Vec<u8> = rgba.as_chunks::<4>().0.iter().flat_map(|pixel| pixel[..3].iter().copied()).collect();
        image::save_buffer(path, &rgb, width, height, image::ColorType::Rgb8)?;
    } else {
        image::save_buffer(path, rgba, width, height, image::ColorType::Rgba8)?;
    }
    Ok(())
}
