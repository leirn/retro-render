//! Renderers: into a window, or into memory (tests, screenshots)
use crate::error::RenderError;
use crate::frame::Frame;
use crate::gpu::Gpu;
use crate::scaling::{PixelAspect, ScalingMode, compute_viewport};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use std::marker::PhantomData;

/// Display settings shared by both renderers
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Settings {
    /// How the frame is fitted into the window
    pub scaling_mode: ScalingMode,
    /// Shape of the source pixels
    pub pixel_aspect: PixelAspect,
}

fn new_instance() -> wgpu::Instance {
    wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env())
}

fn request_device(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface<'_>>,
) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue), RenderError> {
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        compatible_surface: surface,
        ..Default::default()
    }))
    .map_err(|error| RenderError::NoAdapter(error.to_string()))?;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("retro-render device"),
        // Runs on old GPUs and WebGL2-class hardware
        required_limits:
            wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
        ..Default::default()
    }))
    .map_err(|error| RenderError::Device(error.to_string()))?;
    Ok((adapter, device, queue))
}

/// Renders frames into a window.
///
/// The window can come from any library that provides `raw-window-handle` 0.6 handles:
/// SDL2 (feature `raw-window-handle`), winit... Only the display is handled here:
/// events, input and sound stay with the windowing library.
pub struct Renderer<'window> {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: Gpu,
    settings: Settings,
    #[cfg(feature = "filters")]
    filter: crate::Filter,
    /// Borrows the window, and is neither `Send` nor `Sync`: most platforms require
    /// the window to be used from the thread that created it
    _window: PhantomData<(&'window (), *const ())>,
}

impl<'window> Renderer<'window> {
    /// Create a renderer for `window`, whose drawable size is `width` x `height` pixels.
    ///
    /// The renderer borrows the window. To store both in the same struct, see
    /// [`Renderer::new_unchecked`].
    pub fn new<W>(window: &'window W, width: u32, height: u32) -> Result<Self, RenderError>
    where
        W: HasWindowHandle + HasDisplayHandle,
    {
        // SAFETY: the window is borrowed for 'window, which the renderer cannot outlive
        unsafe { Self::from_handles(window, width, height) }
    }

    /// # Safety
    /// The window must outlive the renderer
    unsafe fn from_handles<W>(window: &W, width: u32, height: u32) -> Result<Self, RenderError>
    where
        W: HasWindowHandle + HasDisplayHandle,
    {
        let instance = new_instance();
        let target = wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(
                window
                    .display_handle()
                    .map_err(|error| RenderError::Surface(error.to_string()))?
                    .as_raw(),
            ),
            raw_window_handle: window
                .window_handle()
                .map_err(|error| RenderError::Surface(error.to_string()))?
                .as_raw(),
        };
        // SAFETY: guaranteed by the caller
        let surface = unsafe { instance.create_surface_unsafe(target) }
            .map_err(|error| RenderError::Surface(error.to_string()))?;
        Self::with_surface(&instance, surface, width, height)
    }

    fn with_surface(
        instance: &wgpu::Instance,
        surface: wgpu::Surface<'static>,
        width: u32,
        height: u32,
    ) -> Result<Self, RenderError> {
        let (adapter, device, queue) = request_device(instance, Some(&surface))?;
        let mut config = surface
            .get_default_config(&adapter, width.max(1), height.max(1))
            .ok_or_else(|| RenderError::Surface("surface not supported by the adapter".into()))?;
        config.present_mode = present_mode(true);
        surface.configure(&device, &config);
        let gpu = Gpu::new(device, queue, config.format);
        Ok(Renderer {
            surface,
            config,
            gpu,
            settings: Settings::default(),
            #[cfg(feature = "filters")]
            filter: crate::Filter::default(),
            _window: PhantomData,
        })
    }

    /// To call when the window drawable size changes
    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return; // Minimized
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.gpu.device, &self.config);
    }

    /// Current display settings
    pub fn settings(&self) -> Settings {
        self.settings
    }

    /// Replaces all display settings, applied from the next `render`
    pub fn set_settings(&mut self, settings: Settings) {
        self.settings = settings;
    }

    /// How the frame is fitted into the window, applied from the next `render`
    pub fn set_scaling_mode(&mut self, mode: ScalingMode) {
        self.settings.scaling_mode = mode;
    }

    /// Shape of the source pixels, applied from the next `render`
    pub fn set_pixel_aspect(&mut self, aspect: PixelAspect) {
        self.settings.pixel_aspect = aspect;
    }

    /// VSync (on by default): `render` waits for the screen refresh.
    ///
    /// Turn it off when something else paces the program, e.g. an emulator synchronized
    /// on its audio output: waiting for both would add latency and drift.
    pub fn set_vsync(&mut self, enabled: bool) {
        self.config.present_mode = present_mode(enabled);
        self.surface.configure(&self.gpu.device, &self.config);
    }

    /// Display filter, applied from the next `render` (feature `filters`)
    #[cfg(feature = "filters")]
    pub fn set_filter(&mut self, filter: crate::Filter) {
        self.filter = filter;
    }

    /// Current display filter (feature `filters`)
    #[cfg(feature = "filters")]
    pub fn filter(&self) -> crate::Filter {
        self.filter
    }

    /// True when `render` waits for the screen refresh
    pub fn is_vsync_enabled(&self) -> bool {
        self.config.present_mode == wgpu::PresentMode::AutoVsync
    }

    /// Draw `frame` and show it (waits for VSync)
    pub fn render(&mut self, frame: &Frame) -> Result<(), RenderError> {
        let surface_texture = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture)
            | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => texture,
            // Window hidden, resized or busy: skip this frame
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.gpu.device, &self.config);
                return Ok(());
            }
            other => return Err(RenderError::Surface(format!("{:?}", other))),
        };
        let view = surface_texture.texture.create_view(&Default::default());
        self.gpu.upload(frame);
        let viewport = self.viewport(frame);
        #[cfg(feature = "filters")]
        self.gpu.draw_filtered(&view, viewport, self.filter);
        #[cfg(not(feature = "filters"))]
        self.gpu.draw(&view, viewport);
        self.gpu.queue.present(surface_texture);
        Ok(())
    }

    fn viewport(&self, frame: &Frame) -> crate::Viewport {
        compute_viewport(
            self.config.width,
            self.config.height,
            frame.width(),
            frame.height(),
            self.settings.scaling_mode,
            self.settings.pixel_aspect,
        )
    }
}

impl Renderer<'static> {
    /// Create a renderer without borrowing the window, e.g. to store the renderer next
    /// to the window in the same struct.
    ///
    /// # Safety
    /// The window must stay alive, and not be destroyed, until the renderer is dropped.
    pub unsafe fn new_unchecked<W>(window: &W, width: u32, height: u32) -> Result<Self, RenderError>
    where
        W: HasWindowHandle + HasDisplayHandle,
    {
        // SAFETY: guaranteed by the caller
        unsafe { Self::from_handles(window, width, height) }
    }
}

/// Present modes available everywhere: wgpu falls back to VSync when tearing is unsupported
fn present_mode(vsync: bool) -> wgpu::PresentMode {
    if vsync {
        wgpu::PresentMode::AutoVsync
    } else {
        wgpu::PresentMode::AutoNoVsync
    }
}

/// Renders frames into memory: no window needed.
///
/// Used for tests and screenshots. Works with a software GPU (e.g. Mesa lavapipe).
pub struct OffscreenRenderer {
    gpu: Gpu,
    width: u32,
    height: u32,
    target: wgpu::Texture,
    readback: wgpu::Buffer,
    settings: Settings,
    #[cfg(feature = "filters")]
    filter: crate::Filter,
}

const OFFSCREEN_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

impl OffscreenRenderer {
    /// Renderer producing `width` x `height` RGBA images
    pub fn new(width: u32, height: u32) -> Result<OffscreenRenderer, RenderError> {
        let (_, device, queue) = request_device(&new_instance(), None)?;
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("retro-render offscreen target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: OFFSCREEN_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("retro-render readback"),
            size: padded_bytes_per_row(width) as u64 * height as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Ok(OffscreenRenderer {
            gpu: Gpu::new(device, queue, OFFSCREEN_FORMAT),
            width,
            height,
            target,
            readback,
            settings: Settings::default(),
            #[cfg(feature = "filters")]
            filter: crate::Filter::default(),
        })
    }

    /// Replaces all display settings, applied from the next `render`
    pub fn set_settings(&mut self, settings: Settings) {
        self.settings = settings;
    }

    /// Display filter, applied from the next `render` (feature `filters`)
    #[cfg(feature = "filters")]
    pub fn set_filter(&mut self, filter: crate::Filter) {
        self.filter = filter;
    }

    /// Render `frame` and return the image as RGBA bytes, row by row
    pub fn render(&mut self, frame: &Frame) -> Result<Vec<u8>, RenderError> {
        let viewport = compute_viewport(
            self.width,
            self.height,
            frame.width(),
            frame.height(),
            self.settings.scaling_mode,
            self.settings.pixel_aspect,
        );
        self.gpu.upload(frame);
        let view = self.target.create_view(&Default::default());
        #[cfg(feature = "filters")]
        self.gpu.draw_filtered(&view, viewport, self.filter);
        #[cfg(not(feature = "filters"))]
        self.gpu.draw(&view, viewport);

        let row_bytes = padded_bytes_per_row(self.width);
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row_bytes),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        self.gpu.queue.submit([encoder.finish()]);

        let (sender, receiver) = std::sync::mpsc::channel();
        self.readback
            .map_async(wgpu::MapMode::Read, .., move |result| {
                let _ = sender.send(result);
            });
        self.gpu
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|error| RenderError::Readback(error.to_string()))?;
        receiver
            .recv()
            .map_err(|error| RenderError::Readback(error.to_string()))?
            .map_err(|error| RenderError::Readback(error.to_string()))?;

        let mut image = Vec::with_capacity(self.width as usize * self.height as usize * 4);
        {
            let data = self
                .readback
                .get_mapped_range(..)
                .map_err(|error| RenderError::Readback(error.to_string()))?;
            for row in data.chunks(row_bytes as usize) {
                image.extend_from_slice(&row[..self.width as usize * 4]);
            }
        }
        self.readback.unmap();
        Ok(image)
    }
}

/// Rows copied from a texture must be aligned on 256 bytes
fn padded_bytes_per_row(width: u32) -> u32 {
    let unpadded = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    unpadded.div_ceil(align) * align
}
