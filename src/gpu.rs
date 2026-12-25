//! GPU side, shared by the window and offscreen renderers
use crate::frame::Frame;
use crate::scaling::Viewport;

/// Pipeline and textures to draw an indexed frame into a target of a given format
pub(crate) struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    #[cfg_attr(not(feature = "filters"), allow(dead_code))]
    pub target_format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    pub bind_group_layout: wgpu::BindGroupLayout,
    pub params: wgpu::Buffer,
    pub palette: wgpu::Texture,
    /// Index texture, recreated when the frame size changes
    pub indices: Option<(wgpu::Texture, u32, u32)>,
    pub bind_group: Option<wgpu::BindGroup>,
    #[cfg(feature = "filters")]
    filters: Option<crate::filter::Filters>,
}

impl Gpu {
    pub fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        target_format: wgpu::TextureFormat,
    ) -> Gpu {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("retro-render indexed"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/indexed.wgsl").into()),
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("retro-render bindings"),
            entries: &[
                texture_entry(0, wgpu::TextureSampleType::Uint),
                texture_entry(1, wgpu::TextureSampleType::Float { filterable: false }),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("retro-render layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            ..Default::default()
        });

        let pipeline = create_pipeline(&device, &layout, &shader, "fs_main", target_format);

        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("retro-render params"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // Palette colors are sRGB: with an sRGB target, store them as sRGB too so that
        // the GPU converts them to linear and back without changing them
        let palette_format = if target_format.has_srgb_suffix() {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        let palette = create_texture(&device, "retro-render palette", 256, 1, palette_format);

        Gpu {
            device,
            queue,
            target_format,
            pipeline,
            bind_group_layout,
            params,
            palette,
            indices: None,
            bind_group: None,
            #[cfg(feature = "filters")]
            filters: None,
        }
    }

    /// Send the frame (indices and palette) to the GPU
    pub fn upload(&mut self, frame: &Frame) {
        let (width, height) = (frame.width(), frame.height());
        if !matches!(self.indices, Some((_, w, h)) if (w, h) == (width, height)) {
            let texture = create_texture(
                &self.device,
                "retro-render indices",
                width,
                height,
                wgpu::TextureFormat::R8Uint,
            );
            self.bind_group = Some(self.create_bind_group(&texture));
            self.indices = Some((texture, width, height));
        }
        let (indices, _, _) = self.indices.as_ref().expect("created above");
        write_texture(&self.queue, indices, frame.pixels(), width, height, 1);

        let palette: Vec<u8> = frame.palette().to_rgba_256().concat();
        write_texture(&self.queue, &self.palette, &palette, 256, 1, 4);
    }

    /// Draw the last uploaded frame into `view`, at `viewport`
    pub fn draw(&self, view: &wgpu::TextureView, viewport: Viewport) {
        let Some(bind_group) = &self.bind_group else {
            return;
        };
        self.queue
            .write_buffer(&self.params, 0, &rect_bytes(viewport));
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("retro-render draw"),
            });
        run_pass(&mut encoder, view, &self.pipeline, bind_group);
        self.queue.submit([encoder.finish()]);
    }

    /// Draw the last uploaded frame through `filter`
    #[cfg(feature = "filters")]
    pub fn draw_filtered(
        &mut self,
        view: &wgpu::TextureView,
        viewport: Viewport,
        filter: crate::Filter,
    ) {
        if filter == crate::Filter::Nearest {
            return self.draw(view, viewport);
        }
        let mut filters = self
            .filters
            .take()
            .unwrap_or_else(|| crate::filter::Filters::new(self));
        filters.draw(self, view, viewport, filter);
        self.filters = Some(filters);
    }

    fn create_bind_group(&self, indices: &wgpu::Texture) -> wgpu::BindGroup {
        let indices_view = indices.create_view(&Default::default());
        let palette_view = self.palette.create_view(&Default::default());
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("retro-render bind group"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&indices_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&palette_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.params.as_entire_binding(),
                },
            ],
        })
    }
}

/// Viewport rectangle as a uniform: x, y, width, height
pub(crate) fn rect_bytes(viewport: Viewport) -> Vec<u8> {
    [viewport.x, viewport.y, viewport.width, viewport.height]
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

/// Full-target pass: one triangle, cleared to black first
pub(crate) fn run_pass(
    encoder: &mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    pipeline: &wgpu::RenderPipeline,
    bind_group: &wgpu::BindGroup,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("retro-render pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind_group, &[]);
    pass.draw(0..3, 0..1);
}

/// Pipeline drawing the full-target triangle with fragment `entry_point`
pub(crate) fn create_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    entry_point: &str,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(entry_point),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(entry_point),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

pub(crate) fn texture_entry(
    binding: u32,
    sample_type: wgpu::TextureSampleType,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

pub(crate) fn create_texture(
    device: &wgpu::Device,
    label: &str,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

fn write_texture(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    data: &[u8],
    width: u32,
    height: u32,
    bytes_per_pixel: u32,
) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * bytes_per_pixel),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}
