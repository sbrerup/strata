//! The graphics card, with or without a window.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use strata_core::format::Picture;
use strata_core::{Error, Result};

/// What a card reports on its own.
#[derive(Default)]
struct Trouble {
    lost: AtomicBool,
    full: AtomicBool,
}
#[derive(Clone)]
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub info: wgpu::AdapterInfo,
    trouble: Arc<Trouble>,
}
fn problem(e: impl std::fmt::Display) -> Error {
    Error(format!("Cannot use the graphics card. {e}"))
}
impl Gpu {
    /// Direct3D 12 on Windows, because it is the only way there that lets us choose how
    /// many frames wait in line. Others only without a suitable card.
    pub fn instance() -> wgpu::Instance {
        let mut wanted = wgpu::InstanceDescriptor::new_without_display_handle();
        wanted.backends = if cfg!(windows) { wgpu::Backends::DX12 } else { wgpu::Backends::VULKAN };
        // The pacing thread does the waiting, so the window can always take input.
        wanted.backend_options.dx12.latency_waitable_object =
            wgpu::Dx12UseFrameLatencyWaitableObject::DontWait;
        wgpu::Instance::new(wanted)
    }
    pub fn new(instance: &wgpu::Instance, surface: Option<&wgpu::Surface>) -> Result<Self> {
        let ask = |software| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: software,
                compatible_surface: surface,
                ..Default::default()
            }))
        };
        let adapter = ask(false).or_else(|_| ask(true)).map_err(problem)?;
        let mut limits = wgpu::Limits::default();
        let has = adapter.limits();
        limits.max_texture_array_layers = has.max_texture_array_layers.min(2048);
        limits.max_texture_dimension_2d = has.max_texture_dimension_2d;
        limits.max_buffer_size = has.max_buffer_size;
        limits.max_storage_buffer_binding_size = has.max_storage_buffer_binding_size;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("strata"),
            required_features: adapter.features() & wgpu::Features::TIMESTAMP_QUERY,
            required_limits: limits,
            // The usual blocks of 128 MB and more would mostly stay empty.
            memory_hints: wgpu::MemoryHints::Manual {
                suballocated_device_memory_block_size: 4 << 20..32 << 20,
            },
            ..Default::default()
        }))
        .map_err(problem)?;
        let gpu = Self { device, queue, info: adapter.get_info(), trouble: Arc::default() };
        let trouble = gpu.trouble.clone();
        gpu.device.set_device_lost_callback(move |_, _| trouble.lost.store(true, Relaxed));
        let trouble = gpu.trouble.clone();
        gpu.device.on_uncaptured_error(Arc::new(move |e| match e {
            wgpu::Error::OutOfMemory { .. } => trouble.full.store(true, Relaxed),
            // Nothing works on a card that is gone.
            _ if trouble.lost.load(Relaxed) => {}
            e => eprintln!("{e}"),
        }));
        Ok(gpu)
    }
    /// The driver was replaced or gave up, or the card was removed. All that was on it has
    /// to be made again on a new one.
    pub fn lost(&self) -> bool {
        self.trouble.lost.load(Relaxed)
    }
    /// The processor draws, slowly, because there is no card.
    pub fn software(&self) -> bool {
        self.info.device_type == wgpu::DeviceType::Cpu
    }
    pub(crate) fn no_room(&self) {
        self.trouble.full.store(true, Relaxed);
    }
    /// Once each time that something found no room on the card.
    pub fn ran_out(&self) -> bool {
        self.trouble.full.swap(false, Relaxed)
    }
    /// For tests, which stop at every mistake. All of them share one, because a driver takes
    /// hundreds of megabytes for each. None when this computer cannot draw at all.
    pub fn headless() -> Option<Self> {
        static ONE: std::sync::OnceLock<Option<Gpu>> = std::sync::OnceLock::new();
        ONE.get_or_init(|| {
            let gpu = Self::new(&Self::instance(), None).ok()?;
            gpu.device.on_uncaptured_error(Arc::new(|e| panic!("{e}")));
            Some(gpu)
        })
        .clone()
    }
}

/// Finish the commands and read a picture back, which may fill only the first part of the texture.
pub(crate) fn read(
    gpu: &Gpu,
    mut encoder: wgpu::CommandEncoder,
    texture: &wgpu::Texture,
    (width, height): (u32, u32),
) -> Picture {
    let row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("read"),
        size: u64::from(row) * u64::from(height),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    gpu.queue.submit([encoder.finish()]);
    buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    let mut picture = Picture { width, height, rgba: Vec::with_capacity((width * height * 4) as usize) };
    if gpu.device.poll(wgpu::PollType::wait_indefinitely()).is_ok()
        && let Ok(bytes) = buffer.slice(..).get_mapped_range()
    {
        for line in bytes.chunks(row as usize) {
            let pixels = line[..(width * 4) as usize].as_chunks::<4>().0;
            picture.rgba.extend(pixels.iter().flat_map(|[b, g, r, a]| [*r, *g, *b, *a]));
        }
    }
    picture
}

impl Gpu {
    /// Draw one picture outside of any window and wait for it.
    pub fn draw_picture(
        &self,
        mut commands: wgpu::CommandEncoder,
        size: (u32, u32),
        draw: impl FnOnce(&mut wgpu::RenderPass<'static>),
    ) -> Picture {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("picture"),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: crate::FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let pass = commands.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("picture"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        let mut pass = pass.forget_lifetime();
        draw(&mut pass);
        drop(pass);
        read(self, commands, &texture, size)
    }
}
