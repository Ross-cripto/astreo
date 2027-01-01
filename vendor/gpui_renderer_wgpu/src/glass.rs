//! Frosted glass: a sheet of it shows what was painted beneath it blurred, so the frame is
//! drawn in a texture that can be read, up to each sheet and then on from it.

use crate::wgpu_renderer::FrameQueries;
use bytemuck::{Pod, Zeroable};
use gpui::{BlurPlan, Bounds, DevicePixels, Glass, ScaledPixels, Size};
use smallvec::SmallVec;
use std::num::NonZeroU64;

/// One pass over the backdrop of a sheet of glass.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct BlurParams {
    source_origin: [f32; 2],
    source_size: [f32; 2],
    texel: [f32; 2],
    sigma: f32,
    radius: i32,
}

impl BlurParams {
    const COPY: Self = Self {
        source_origin: [0., 0.],
        source_size: [1., 1.],
        texel: [0., 0.],
        sigma: 1.,
        radius: 0,
    };

    fn gaussian(texel: [f32; 2], sigma: f32) -> Self {
        Self {
            texel,
            sigma,
            radius: (sigma * 3.).ceil() as i32,
            ..Self::COPY
        }
    }
}

const BLUR_PARAMS_SIZE: u64 = size_of::<BlurParams>() as u64;
const BACKDROP_BOUNDS_SIZE: u64 = size_of::<[f32; 4]>() as u64;

pub(crate) struct BlurPipelines {
    blur: wgpu::RenderPipeline,
    copy: wgpu::RenderPipeline,
}

/// The textures and uniforms are kept while each frame uses them, so that glass that
/// stays does not allocate.
pub(crate) struct GlassResources {
    pub(crate) backdrop_layout: wgpu::BindGroupLayout,
    blur_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    blur_format: wgpu::TextureFormat,
    target_format: wgpu::TextureFormat,
    uniform_stride: u64,
    uniforms: Option<wgpu::Buffer>,
    target: Option<ReadableTexture>,
    blur_textures: Vec<BlurTexture>,
}

#[derive(Clone)]
struct ReadableTexture {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    /// Binds the texture as what a blur pass reads.
    source: wgpu::BindGroup,
}

struct BlurTexture {
    size: [usize; 2],
    slot: usize,
    used: bool,
    texture: ReadableTexture,
}

/// The glass of one frame, ready to draw.
pub(crate) struct GlassFrame {
    /// What the frame is drawn in until `finish` copies it.
    pub(crate) view: wgpu::TextureView,
    target: wgpu::BindGroup,
    /// One per sheet, or None for those outside of the window.
    pub(crate) sheets: Vec<Option<GlassSheet>>,
}

pub(crate) struct GlassSheet {
    passes: SmallVec<[BlurPass; 8]>,
    pub(crate) backdrop: wgpu::BindGroup,
    pub(crate) backdrop_offset: u32,
}

struct BlurPass {
    source: wgpu::BindGroup,
    destination: wgpu::TextureView,
    params_offset: u32,
}

impl GlassResources {
    pub(crate) fn new(
        device: &wgpu::Device,
        adapter: &wgpu::Adapter,
        target_format: wgpu::TextureFormat,
    ) -> Self {
        // Eight bits per channel would show as bands in a wide blur, but some OpenGL ES
        // drivers cannot draw in anything else.
        let wide = wgpu::TextureFormat::Rgba16Float;
        let features = adapter.get_texture_format_features(wide);
        let can_blur_wide = features.allowed_usages.contains(
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        ) && features
            .flags
            .contains(wgpu::TextureFormatFeatureFlags::FILTERABLE);

        Self {
            backdrop_layout: create_layout(device, "backdrop_layout", BACKDROP_BOUNDS_SIZE),
            blur_layout: create_layout(device, "blur_layout", BLUR_PARAMS_SIZE),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("mirror_sampler"),
                address_mode_u: wgpu::AddressMode::MirrorRepeat,
                address_mode_v: wgpu::AddressMode::MirrorRepeat,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            blur_format: if can_blur_wide { wide } else { target_format },
            target_format,
            uniform_stride: BLUR_PARAMS_SIZE.next_multiple_of(u64::from(
                device.limits().min_uniform_buffer_offset_alignment,
            )),
            uniforms: None,
            target: None,
            blur_textures: Vec::new(),
        }
    }

    pub(crate) fn create_pipelines(
        &self,
        device: &wgpu::Device,
        module: &wgpu::ShaderModule,
    ) -> BlurPipelines {
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("blur_pipeline_layout"),
            bind_group_layouts: &[Some(&self.blur_layout)],
            immediate_size: 0,
        });
        let create_pipeline = |name: &str, fs_entry: &str, format: wgpu::TextureFormat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(name),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some("vs_blur"),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some(fs_entry),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        BlurPipelines {
            blur: create_pipeline("blur", "fs_blur", self.blur_format),
            copy: create_pipeline("copy", "fs_copy", self.target_format),
        }
    }

    /// Allocates what the sheets of a frame of `size` need and plans their blurs. Returns
    /// None when there are none, and then the frame can be drawn straight to its target.
    pub(crate) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        glasses: &[Glass],
        size: Size<DevicePixels>,
    ) -> Option<GlassFrame> {
        if glasses.is_empty() {
            self.uniforms = None;
            self.target = None;
            self.blur_textures.clear();
            return None;
        }

        let viewport = Bounds {
            origin: Default::default(),
            size: size.map(|length| ScaledPixels(length.0 as f32)),
        };
        let plans = glasses
            .iter()
            .map(|glass| {
                let bounds = glass.bounds.intersect(&viewport);
                (!bounds.is_empty())
                    .then(|| (bounds, BlurPlan::new(bounds.size, glass.blur_radius)))
            })
            .collect::<Vec<_>>();

        // A pass per size, two for the blur, and the bounds of the backdrop.
        let slots = plans
            .iter()
            .flatten()
            .map(|(_, plan)| plan.sizes.len() + 3)
            .sum::<usize>()
            .max(1);
        let uniforms = self.reserve_uniforms(device, slots as u64);
        let mut params = UniformWriter {
            bytes: Vec::with_capacity(slots * self.uniform_stride as usize),
            stride: self.uniform_stride as usize,
        };

        let target = self.target(device, &uniforms, size);
        let sheets = plans
            .iter()
            .map(|plan| {
                let (bounds, plan) = plan.as_ref()?;
                Some(self.prepare_sheet(
                    device,
                    &uniforms,
                    &mut params,
                    &target,
                    viewport.size,
                    *bounds,
                    plan,
                ))
            })
            .collect();
        self.blur_textures
            .retain_mut(|entry| std::mem::take(&mut entry.used));
        // Every write to a buffer happens before the passes of a submission, so each pass
        // has its own place in it.
        queue.write_buffer(&uniforms, 0, &params.bytes);

        Some(GlassFrame {
            view: target.view,
            target: target.source,
            sheets,
        })
    }

    fn prepare_sheet(
        &mut self,
        device: &wgpu::Device,
        uniforms: &wgpu::Buffer,
        params: &mut UniformWriter,
        target: &ReadableTexture,
        viewport: Size<ScaledPixels>,
        bounds: Bounds<ScaledPixels>,
        plan: &BlurPlan,
    ) -> GlassSheet {
        let mut passes = SmallVec::new();
        let mut blur_pass =
            |source: &ReadableTexture, destination: &ReadableTexture, pass_params: BlurParams| {
                passes.push(BlurPass {
                    source: source.source.clone(),
                    destination: destination.view.clone(),
                    params_offset: params.push(&pass_params),
                });
            };

        let mut source = self.blur_texture(device, uniforms, plan.sizes[0], 0);
        blur_pass(
            target,
            &source,
            BlurParams {
                source_origin: [
                    bounds.origin.x.0 / viewport.width.0,
                    bounds.origin.y.0 / viewport.height.0,
                ],
                source_size: [
                    bounds.size.width.0 / viewport.width.0,
                    bounds.size.height.0 / viewport.height.0,
                ],
                ..BlurParams::COPY
            },
        );
        for sizes in plan.sizes.windows(2) {
            // Nothing is left to halve, and a pass cannot read the texture it draws in.
            if sizes[0] == sizes[1] {
                continue;
            }
            let smaller = self.blur_texture(device, uniforms, sizes[1], 0);
            blur_pass(&source, &smaller, BlurParams::COPY);
            source = smaller;
        }
        if plan.sigma[0] > 0. {
            let size = plan.sizes[plan.sizes.len() - 1];
            let scratch = self.blur_texture(device, uniforms, size, 1);
            let across = BlurParams::gaussian([1. / size[0] as f32, 0.], plan.sigma[0]);
            blur_pass(&source, &scratch, across);
            let down = BlurParams::gaussian([0., 1. / size[1] as f32], plan.sigma[1]);
            blur_pass(&scratch, &source, down);
        }

        GlassSheet {
            passes,
            backdrop: self.bind(
                device,
                &self.backdrop_layout,
                uniforms,
                BACKDROP_BOUNDS_SIZE,
                &source.view,
            ),
            backdrop_offset: params.push(&[
                bounds.origin.x.0,
                bounds.origin.y.0,
                bounds.size.width.0,
                bounds.size.height.0,
            ]),
        }
    }

    fn reserve_uniforms(&mut self, device: &wgpu::Device, slots: u64) -> wgpu::Buffer {
        let size = slots * self.uniform_stride;
        if let Some(uniforms) = &self.uniforms
            && uniforms.size() >= size
        {
            return uniforms.clone();
        }
        // The bind groups of the textures refer to the buffer.
        self.target = None;
        self.blur_textures.clear();
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glass_uniforms"),
            size: size.next_power_of_two(),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.uniforms.insert(uniforms).clone()
    }

    fn target(
        &mut self,
        device: &wgpu::Device,
        uniforms: &wgpu::Buffer,
        size: Size<DevicePixels>,
    ) -> ReadableTexture {
        let [width, height] = [size.width.0 as u32, size.height.0 as u32];
        if let Some(target) = &self.target
            && target.texture.width() == width
            && target.texture.height() == height
        {
            return target.clone();
        }
        let target = self.create_texture(
            device,
            uniforms,
            "glass_target",
            [width, height],
            self.target_format,
        );
        self.target.insert(target).clone()
    }

    /// Returns the texture of this size and slot. Asking for it again returns the same one:
    /// the passes that use it run in order.
    fn blur_texture(
        &mut self,
        device: &wgpu::Device,
        uniforms: &wgpu::Buffer,
        size: [usize; 2],
        slot: usize,
    ) -> ReadableTexture {
        if let Some(entry) = self
            .blur_textures
            .iter_mut()
            .find(|entry| entry.size == size && entry.slot == slot)
        {
            entry.used = true;
            return entry.texture.clone();
        }
        let texture = self.create_texture(
            device,
            uniforms,
            "blur_texture",
            size.map(|length| length as u32),
            self.blur_format,
        );
        self.blur_textures.push(BlurTexture {
            size,
            slot,
            used: true,
            texture: texture.clone(),
        });
        texture
    }

    fn create_texture(
        &self,
        device: &wgpu::Device,
        uniforms: &wgpu::Buffer,
        label: &str,
        [width, height]: [u32; 2],
        format: wgpu::TextureFormat,
    ) -> ReadableTexture {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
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
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let source = self.bind(device, &self.blur_layout, uniforms, BLUR_PARAMS_SIZE, &view);
        ReadableTexture {
            texture,
            view,
            source,
        }
    }

    fn bind(
        &self,
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        uniforms: &wgpu::Buffer,
        uniform_size: u64,
        view: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass_bind_group"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: uniforms,
                        offset: 0,
                        size: NonZeroU64::new(uniform_size),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }
}

impl GlassFrame {
    /// Blurs what is drawn beneath `sheet`.
    pub(crate) fn blur(
        sheet: &GlassSheet,
        pipelines: &BlurPipelines,
        encoder: &mut wgpu::CommandEncoder,
        mut queries: Option<&mut (dyn FrameQueries + 'static)>,
    ) {
        for pass in &sheet.passes {
            draw_over(
                encoder,
                &pipelines.blur,
                &pass.source,
                pass.params_offset,
                &pass.destination,
                queries.as_deref_mut(),
            );
        }
    }

    /// Copies the finished frame to where it was meant to be drawn.
    pub(crate) fn finish(
        &self,
        pipelines: &BlurPipelines,
        encoder: &mut wgpu::CommandEncoder,
        frame_view: &wgpu::TextureView,
        queries: Option<&mut (dyn FrameQueries + 'static)>,
    ) {
        draw_over(
            encoder,
            &pipelines.copy,
            &self.target,
            0,
            frame_view,
            queries,
        );
    }
}

fn draw_over(
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::RenderPipeline,
    source: &wgpu::BindGroup,
    params_offset: u32,
    destination: &wgpu::TextureView,
    mut queries: Option<&mut (dyn FrameQueries + 'static)>,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("blur_pass"),
        timestamp_writes: queries
            .as_deref_mut()
            .and_then(|queries| queries.timestamp_writes()),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: destination,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
            depth_slice: None,
        })],
        ..Default::default()
    });
    if let Some(queries) = queries.as_deref_mut() {
        queries.pass_began(&mut pass);
    }
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, source, &[params_offset]);
    pass.draw(0..4, 0..1);
    if let Some(queries) = queries {
        queries.pass_ending(&mut pass);
    }
}

struct UniformWriter {
    bytes: Vec<u8>,
    stride: usize,
}

impl UniformWriter {
    /// Writes `value` in a place of its own and returns its offset.
    fn push<T: Pod>(&mut self, value: &T) -> u32 {
        let offset = self.bytes.len();
        self.bytes.extend_from_slice(bytemuck::bytes_of(value));
        self.bytes.resize(offset + self.stride, 0);
        offset as u32
    }
}

fn create_layout(device: &wgpu::Device, label: &str, uniform_size: u64) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: NonZeroU64::new(uniform_size),
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}
