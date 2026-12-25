//! Display filters (feature `filters`): smoother or more authentic looks than
//! plain nearest-neighbour scaling.
//!
//! Scale2x works on the palette indices in one pass. The other filters first
//! decode the frame into an RGB texture of the source size (palette applied),
//! then draw that texture into the viewport with their own shader; ScaleFX runs
//! four more passes at the source size before that. Nothing is created on the
//! GPU until a filter other than [`Filter::Nearest`] is used, and each
//! filter's shaders are compiled the first time it is drawn.

use crate::gpu::{Gpu, create_pipeline, rect_bytes, run_pass, texture_entry};
use crate::scaling::Viewport;
use std::collections::HashMap;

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
    /// ScaleFX (Sp00kyFox): follows slopes up to 6 pixels long and keeps only
    /// the original colours. The best of the pixel-art upscalers here, and
    /// the costliest (5 passes)
    ScaleFx,
    /// xBR level 2 (Hyllian): smooth, anti-aliased curves and diagonals; adds
    /// blended colours on the edges
    Xbr,
    /// Dark gaps between the source lines, as on a TV
    Scanlines,
    /// CRT television: curved glass, scanlines, aperture grille, darker
    /// corners. Looks best from 3x up
    Crt,
}

impl Filter {
    /// Every filter, in a sensible order for a "next filter" key.
    pub const ALL: [Filter; 7] = [
        Filter::Nearest,
        Filter::SharpBilinear,
        Filter::Scale2x,
        Filter::ScaleFx,
        Filter::Xbr,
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
            Filter::ScaleFx => "ScaleFX",
            Filter::Xbr => "xBR",
            Filter::Scanlines => "Scanlines",
            Filter::Crt => "CRT",
        }
    }

    /// Shader and fragment entry point of the last pass.
    fn last_pass(self) -> (Module, &'static str) {
        match self {
            Filter::Nearest => (Module::Indexed, "fs_main"),
            Filter::Scale2x => (Module::Indexed, "fs_scale2x"),
            Filter::SharpBilinear => (Module::Smooth, "fs_sharp_bilinear"),
            Filter::Scanlines => (Module::Smooth, "fs_scanlines"),
            Filter::Crt => (Module::Smooth, "fs_crt"),
            Filter::Xbr => (Module::Xbr, "fs_xbr"),
            Filter::ScaleFx => (Module::ScaleFx, "fs_pass4"),
        }
    }
}

/// The shader files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Module {
    /// shaders/indexed.wgsl: palette lookup, Scale2x
    Indexed,
    /// shaders/filters.wgsl: filters sampling the decoded image bilinearly
    Smooth,
    /// shaders/xbr.wgsl
    Xbr,
    /// shaders/scalefx.wgsl
    ScaleFx,
}

impl Module {
    fn source(self) -> &'static str {
        match self {
            Module::Indexed => include_str!("../shaders/indexed.wgsl"),
            Module::Smooth => include_str!("../shaders/filters.wgsl"),
            Module::Xbr => include_str!("../shaders/xbr.wgsl"),
            Module::ScaleFx => include_str!("../shaders/scalefx.wgsl"),
        }
    }
}

/// Intermediate data of ScaleFX passes 0 to 3, beyond the 0-1 range of 8 bits.
const SCALEFX_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// The decoded image and what was built for it, for one frame size.
struct Decoded {
    width: u32,
    height: u32,
    texture: wgpu::Texture,
    /// Palette lookup into `texture`
    decode: wgpu::BindGroup,
    /// Bilinear filters: decoded image (linear light with an sRGB target),
    /// sampler, parameters
    smooth: wgpu::BindGroup,
    /// xBR: the decoded image, gamma encoded as the original shader expects
    xbr: wgpu::BindGroup,
    /// ScaleFX passes 0 to 4; textures created on first use
    scalefx: Option<([wgpu::Texture; 4], [wgpu::BindGroup; 5])>,
}

/// GPU objects of the filters, created on first use.
pub(crate) struct Filters {
    decoded_format: wgpu::TextureFormat,
    smooth_layout: wgpu::BindGroupLayout,
    /// Two textures and the parameters: xBR and ScaleFX
    edge_layout: wgpu::BindGroupLayout,
    modules: HashMap<Module, wgpu::ShaderModule>,
    /// By fragment entry point and target format
    pipelines: HashMap<(&'static str, wgpu::TextureFormat), wgpu::RenderPipeline>,
    sampler: wgpu::Sampler,
    /// Rectangle (0, 0, source size) for the passes at the source size
    source_params: wgpu::Buffer,
    /// Viewport rectangle and source size for the last pass
    view_params: wgpu::Buffer,
    decoded: Option<Decoded>,
}

fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    resources: &[wgpu::BindingResource],
) -> wgpu::BindGroup {
    let entries: Vec<wgpu::BindGroupEntry> = resources
        .iter()
        .enumerate()
        .map(|(binding, resource)| wgpu::BindGroupEntry {
            binding: binding as u32,
            resource: resource.clone(),
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("retro-render filter bind group"),
        layout,
        entries: &entries,
    })
}

fn texture(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    view_formats: &[wgpu::TextureFormat],
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("retro-render filter texture"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats,
        texture_binding_view_dimension: None,
    })
}

fn view(texture: &wgpu::Texture) -> wgpu::TextureView {
    texture.create_view(&Default::default())
}

impl Filters {
    pub fn new(gpu: &Gpu) -> Filters {
        let device = &gpu.device;
        // Bilinear filtering and blending are right in linear light: with an
        // sRGB target, the decoded image is sRGB too, read back as linear
        let decoded_format = if gpu.target_format.has_srgb_suffix() {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        let smooth_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("retro-render smooth filter bindings"),
            entries: &[
                texture_entry(0, wgpu::TextureSampleType::Float { filterable: true }),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                uniform_entry(2),
            ],
        });
        let edge_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("retro-render edge filter bindings"),
            entries: &[
                texture_entry(0, wgpu::TextureSampleType::Float { filterable: false }),
                texture_entry(1, wgpu::TextureSampleType::Float { filterable: false }),
                uniform_entry(2),
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("retro-render bilinear"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let uniform = |label| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: 32,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        Filters {
            decoded_format,
            smooth_layout,
            edge_layout,
            modules: HashMap::new(),
            pipelines: HashMap::new(),
            sampler,
            source_params: uniform("retro-render source params"),
            view_params: uniform("retro-render view params"),
            decoded: None,
        }
    }

    /// Builds (once) the pipeline running `entry` of `module` into `format`.
    fn prepare_pipeline(
        &mut self,
        gpu: &Gpu,
        module: Module,
        entry: &'static str,
        format: wgpu::TextureFormat,
    ) {
        if self.pipelines.contains_key(&(entry, format)) {
            return;
        }
        let device = &gpu.device;
        let shader = self.modules.entry(module).or_insert_with(|| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("retro-render filter shader"),
                source: wgpu::ShaderSource::Wgsl(module.source().into()),
            })
        });
        let bind_group_layout = match module {
            Module::Indexed => &gpu.bind_group_layout,
            Module::Smooth => &self.smooth_layout,
            Module::Xbr | Module::ScaleFx => &self.edge_layout,
        };
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("retro-render filter layout"),
            bind_group_layouts: &[Some(bind_group_layout)],
            ..Default::default()
        });
        let pipeline = create_pipeline(device, &layout, shader, entry, format);
        self.pipelines.insert((entry, format), pipeline);
    }

    fn pipeline(&self, entry: &'static str, format: wgpu::TextureFormat) -> &wgpu::RenderPipeline {
        &self.pipelines[&(entry, format)]
    }

    /// Makes the decoded texture and its bind groups match the frame size.
    fn prepare_decoded(&mut self, gpu: &Gpu) {
        let Some((indices, width, height)) = gpu.indices.as_ref() else {
            return;
        };
        let (width, height) = (*width, *height);
        if matches!(&self.decoded, Some(d) if (d.width, d.height) == (width, height)) {
            return;
        }
        let device = &gpu.device;
        // An sRGB decoded image can also be read as plain 8-bit values
        let raw_format = wgpu::TextureFormat::Rgba8Unorm;
        let texture = texture(device, width, height, self.decoded_format, &[raw_format]);
        let linear = view(&texture);
        let raw = texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(raw_format),
            ..Default::default()
        });
        let decode = bind_group(
            device,
            &gpu.bind_group_layout,
            &[
                wgpu::BindingResource::TextureView(&view(indices)),
                wgpu::BindingResource::TextureView(&view(&gpu.palette)),
                self.source_params.as_entire_binding(),
            ],
        );
        let smooth = bind_group(
            device,
            &self.smooth_layout,
            &[
                wgpu::BindingResource::TextureView(&linear),
                wgpu::BindingResource::Sampler(&self.sampler),
                self.view_params.as_entire_binding(),
            ],
        );
        let xbr = bind_group(
            device,
            &self.edge_layout,
            &[
                wgpu::BindingResource::TextureView(&raw),
                wgpu::BindingResource::TextureView(&raw),
                self.view_params.as_entire_binding(),
            ],
        );
        self.decoded = Some(Decoded {
            width,
            height,
            texture,
            decode,
            smooth,
            xbr,
            scalefx: None,
        });
    }

    /// Creates the ScaleFX intermediate textures for the current size.
    fn prepare_scalefx(&mut self, gpu: &Gpu) {
        let Some(decoded) = &mut self.decoded else {
            return;
        };
        if decoded.scalefx.is_some() {
            return;
        }
        let device = &gpu.device;
        let (width, height) = (decoded.width, decoded.height);
        let passes = [0; 4].map(|_| texture(device, width, height, SCALEFX_FORMAT, &[]));
        let views = passes.each_ref().map(view);
        let raw = decoded.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(wgpu::TextureFormat::Rgba8Unorm),
            ..Default::default()
        });
        let linear = view(&decoded.texture);
        let group = |a: &wgpu::TextureView, b: &wgpu::TextureView, params: &wgpu::Buffer| {
            bind_group(
                device,
                &self.edge_layout,
                &[
                    wgpu::BindingResource::TextureView(a),
                    wgpu::BindingResource::TextureView(b),
                    params.as_entire_binding(),
                ],
            )
        };
        let groups = [
            group(&raw, &raw, &self.source_params),
            group(&views[0], &views[0], &self.source_params),
            // Pass 2 reads the strengths of pass 1 and the metric of pass 0
            group(&views[1], &views[0], &self.source_params),
            group(&views[2], &views[2], &self.source_params),
            // Pass 4 picks colours of the original picture
            group(&views[3], &linear, &self.view_params),
        ];
        decoded.scalefx = Some((passes, groups));
    }

    pub fn draw(
        &mut self,
        gpu: &Gpu,
        view_target: &wgpu::TextureView,
        viewport: Viewport,
        filter: Filter,
    ) {
        let Some(bind_group) = &gpu.bind_group else {
            return;
        };
        let target = gpu.target_format;
        let (module, entry) = filter.last_pass();
        self.prepare_pipeline(gpu, module, entry, target);
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("retro-render filtered draw"),
            });
        if module == Module::Indexed {
            // Scale2x reads indices and palette with the frame's own bindings
            gpu.queue
                .write_buffer(&gpu.params, 0, &rect_bytes(viewport));
            run_pass(
                &mut encoder,
                view_target,
                self.pipeline(entry, target),
                bind_group,
            );
            gpu.queue.submit([encoder.finish()]);
            return;
        }

        self.prepare_pipeline(gpu, Module::Indexed, "fs_main", self.decoded_format);
        self.prepare_decoded(gpu);
        if filter == Filter::ScaleFx {
            for pass in ["fs_pass0", "fs_pass1", "fs_pass2", "fs_pass3"] {
                self.prepare_pipeline(gpu, Module::ScaleFx, pass, SCALEFX_FORMAT);
            }
            self.prepare_scalefx(gpu);
        }
        let Some(decoded) = &self.decoded else {
            return;
        };

        // Parameters: rectangle, then source size and whether colours end
        // up in an sRGB target
        let (width, height) = (decoded.width as f32, decoded.height as f32);
        let srgb = if target.has_srgb_suffix() { 1.0 } else { 0.0 };
        let params = |rect: Viewport| {
            let mut bytes = rect_bytes(rect);
            for value in [width, height, srgb, 0.0] {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            bytes
        };
        let source_rect = Viewport {
            x: 0.0,
            y: 0.0,
            width,
            height,
        };
        gpu.queue
            .write_buffer(&self.source_params, 0, &params(source_rect));
        gpu.queue
            .write_buffer(&self.view_params, 0, &params(viewport));

        // Palette lookup at the source size
        run_pass(
            &mut encoder,
            &view(&decoded.texture),
            self.pipeline("fs_main", self.decoded_format),
            &decoded.decode,
        );
        let last_group = match module {
            Module::Smooth => &decoded.smooth,
            Module::Xbr => &decoded.xbr,
            _ => {
                let (passes, groups) = decoded.scalefx.as_ref().expect("prepared above");
                for (index, pass) in ["fs_pass0", "fs_pass1", "fs_pass2", "fs_pass3"]
                    .iter()
                    .enumerate()
                {
                    run_pass(
                        &mut encoder,
                        &view(&passes[index]),
                        self.pipeline(pass, SCALEFX_FORMAT),
                        &groups[index],
                    );
                }
                &groups[4]
            }
        };
        run_pass(
            &mut encoder,
            view_target,
            self.pipeline(entry, target),
            last_group,
        );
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
