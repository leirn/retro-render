//! Display filters (feature `filters`): smoother or more authentic looks than
//! plain nearest-neighbour scaling.
//!
//! Scale2x works on the palette indices in one pass. The other filters first
//! decode the frame into an RGB texture of the source size (palette applied),
//! then draw that texture into the viewport with their own shader. Nothing is
//! created on the GPU until a filter other than [`Filter::Nearest`] is used.

use crate::gpu::{Gpu, create_pipeline, rect_bytes, run_pass, texture_entry};
use crate::scaling::Viewport;

/// How source pixels are turned into screen pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Filter {
    /// Square, sharp pixels; at non-integer scales some are one screen pixel
    /// wider than others
    #[default]
    Nearest,
    /// Sharp pixels of even widths: blends only across the screen pixel on
    /// their edges. The best default for non-integer scales
    SharpBilinear,
    /// Scale2x (EPX): rounds diagonal edges of pixel art, keeps its colours
    Scale2x,
    /// Dark gaps between the source lines, as on a TV
    Scanlines,
    /// CRT television: curved glass, scanlines, aperture grille, darker
    /// corners. Looks best from 3x up
    Crt,
}

impl Filter {
    /// Every filter, in a sensible order for a "next filter" key.
    pub const ALL: [Filter; 5] = [
        Filter::Nearest,
        Filter::SharpBilinear,
        Filter::Scale2x,
        Filter::Scanlines,
        Filter::Crt,
    ];

    /// The following filter in [`Filter::ALL`], back to the first after the last.
    pub fn next(self) -> Filter {
        let index = Filter::ALL.iter().position(|&f| f == self).unwrap_or(0);
        Filter::ALL[(index + 1) % Filter::ALL.len()]
    }

    /// Short English name, for menus and logs.
    pub fn name(self) -> &'static str {
        match self {
            Filter::Nearest => "Nearest",
            Filter::SharpBilinear => "Sharp bilinear",
            Filter::Scale2x => "Scale2x",
            Filter::Scanlines => "Scanlines",
            Filter::Crt => "CRT",
        }
    }

    fn entry_point(self) -> &'static str {
        match self {
            Filter::Nearest => "fs_main",
            Filter::SharpBilinear => "fs_sharp_bilinear",
            Filter::Scale2x => "fs_scale2x",
            Filter::Scanlines => "fs_scanlines",
            Filter::Crt => "fs_crt",
        }
    }

    fn decodes(self) -> bool {
        !matches!(self, Filter::Nearest | Filter::Scale2x)
    }
}

/// The decoded image and what was built for it, for one frame size.
struct Decoded {
    width: u32,
    height: u32,
    /// Palette lookup into `texture`
    decode_bind_group: wgpu::BindGroup,
    texture: wgpu::Texture,
    /// `texture`, sampler and filter parameters
    filter_bind_group: wgpu::BindGroup,
}

/// GPU objects of the filters, created on first use.
pub(crate) struct Filters {
    scale2x: wgpu::RenderPipeline,
    decode: wgpu::RenderPipeline,
    decode_params: wgpu::Buffer,
    decoded_format: wgpu::TextureFormat,
    layout: wgpu::BindGroupLayout,
    shader: wgpu::ShaderModule,
    pipeline_layout: wgpu::PipelineLayout,
    pipelines: Vec<(Filter, wgpu::RenderPipeline)>,
    sampler: wgpu::Sampler,
    filter_params: wgpu::Buffer,
    decoded: Option<Decoded>,
}

impl Filters {
    pub fn new(gpu: &Gpu) -> Filters {
        let device = &gpu.device;
        let indexed = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("retro-render indexed"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/indexed.wgsl").into()),
        });
        let indexed_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("retro-render indexed layout"),
            bind_group_layouts: &[Some(&gpu.bind_group_layout)],
            ..Default::default()
        });
        // Bilinear filtering and blending are right in linear light: with an
        // sRGB target, the decoded image is sRGB too, read back as linear
        let decoded_format = if gpu.target_format.has_srgb_suffix() {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        let scale2x = create_pipeline(
            device,
            &indexed_layout,
            &indexed,
            "fs_scale2x",
            gpu.target_format,
        );
        let decode = create_pipeline(device, &indexed_layout, &indexed, "fs_main", decoded_format);

        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("retro-render filter bindings"),
            entries: &[
                texture_entry(0, wgpu::TextureSampleType::Float { filterable: true }),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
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
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("retro-render filter layout"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("retro-render filters"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/filters.wgsl").into()),
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("retro-render bilinear"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let uniform = |label, size| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        Filters {
            scale2x,
            decode,
            decode_params: uniform("retro-render decode params", 16),
            decoded_format,
            layout,
            shader,
            pipeline_layout,
            pipelines: Vec::new(),
            sampler,
            filter_params: uniform("retro-render filter params", 32),
            decoded: None,
        }
    }

    /// Pipeline of a decoding filter, built the first time it is used.
    fn pipeline(&mut self, gpu: &Gpu, filter: Filter) -> &wgpu::RenderPipeline {
        if let Some(index) = self.pipelines.iter().position(|(f, _)| *f == filter) {
            return &self.pipelines[index].1;
        }
        let pipeline = create_pipeline(
            &gpu.device,
            &self.pipeline_layout,
            &self.shader,
            filter.entry_point(),
            gpu.target_format,
        );
        self.pipelines.push((filter, pipeline));
        &self.pipelines.last().expect("just pushed").1
    }

    /// Makes the decoded texture and its bind groups match the frame size.
    fn prepare_decoded(&mut self, gpu: &Gpu) {
        let Some((indices, width, height)) = gpu.indices.as_ref() else {
            return;
        };
        let (width, height) = (*width, *height);
        if !matches!(&self.decoded, Some(d) if (d.width, d.height) == (width, height)) {
            let device = &gpu.device;
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("retro-render decoded"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.decoded_format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let indices_view = indices.create_view(&Default::default());
            let palette_view = gpu.palette.create_view(&Default::default());
            let decode_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("retro-render decode bind group"),
                layout: &gpu.bind_group_layout,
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
                        resource: self.decode_params.as_entire_binding(),
                    },
                ],
            });
            let decoded_view = texture.create_view(&Default::default());
            let filter_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("retro-render filter bind group"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&decoded_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: self.filter_params.as_entire_binding(),
                    },
                ],
            });
            self.decoded = Some(Decoded {
                width,
                height,
                decode_bind_group,
                texture,
                filter_bind_group,
            });
        }
    }

    pub fn draw(
        &mut self,
        gpu: &Gpu,
        view: &wgpu::TextureView,
        viewport: Viewport,
        filter: Filter,
    ) {
        let Some(bind_group) = &gpu.bind_group else {
            return;
        };
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("retro-render filtered draw"),
            });
        if !filter.decodes() {
            // Scale2x reads indices and palette with the frame's own bindings
            gpu.queue
                .write_buffer(&gpu.params, 0, &rect_bytes(viewport));
            run_pass(&mut encoder, view, &self.scale2x, bind_group);
            gpu.queue.submit([encoder.finish()]);
            return;
        }
        self.pipeline(gpu, filter);
        self.prepare_decoded(gpu);
        let Some(decoded) = &self.decoded else {
            return;
        };
        let (width, height) = (decoded.width as f32, decoded.height as f32);
        // Decode at the source size...
        let source_rect = Viewport {
            x: 0.0,
            y: 0.0,
            width,
            height,
        };
        gpu.queue
            .write_buffer(&self.decode_params, 0, &rect_bytes(source_rect));
        let decoded_view = decoded.texture.create_view(&Default::default());
        run_pass(
            &mut encoder,
            &decoded_view,
            &self.decode,
            &decoded.decode_bind_group,
        );
        // ...then filter into the viewport
        let mut params = rect_bytes(viewport);
        for value in [width, height, 0.0, 0.0] {
            params.extend_from_slice(&value.to_le_bytes());
        }
        gpu.queue.write_buffer(&self.filter_params, 0, &params);
        let pipeline = &self
            .pipelines
            .iter()
            .find(|(f, _)| *f == filter)
            .expect("built above")
            .1;
        run_pass(&mut encoder, view, pipeline, &decoded.filter_bind_group);
        gpu.queue.submit([encoder.finish()]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_cycles_through_all() {
        let mut filter = Filter::default();
        for expected in Filter::ALL.iter().skip(1).chain([&Filter::Nearest]) {
            filter = filter.next();
            assert_eq!(filter, *expected);
        }
    }
}
