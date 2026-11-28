//! wgpu map renderer, drawn through an egui paint callback: a fill pass (province
//! raster + distance fields) followed by an instanced vector pass for borders/rivers.

use super::data::{MapData, Segment};
use super::modes::PALETTE_ROWS;
use eframe::egui_wgpu::{self, wgpu};
use std::num::NonZeroU64;

pub const FILL_SHADER: &str = concat!(include_str!("common.wgsl"), include_str!("map.wgsl"));
pub const LINE_SHADER: &str = concat!(include_str!("common.wgsl"), include_str!("lines.wgsl"));

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Uniforms {
    pub view: [f32; 4],
    pub p0: [f32; 4],
    pub p1: [f32; 4],
    pub geo: [f32; 4],
}

/// GPU resources, stored once in egui-wgpu's callback resources.
pub struct MapGpu {
    fill: wgpu::RenderPipeline,
    lines: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    uniforms: wgpu::Buffer,
    palette: wgpu::Texture,
    palette_len: u32,
    segments: wgpu::Buffer,
    segment_count: u32,
    fields: wgpu::Texture,
    dims: (u32, u32),
    srgb: bool,
}

fn texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    (width, height): (u32, u32),
    format: wgpu::TextureFormat,
    bytes_per_texel: u32,
    data: &[u8],
) -> wgpu::Texture {
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    write_texture(queue, &tex, (width, height), bytes_per_texel, data);
    tex
}

fn write_texture(
    queue: &wgpu::Queue,
    tex: &wgpu::Texture,
    (width, height): (u32, u32),
    bpt: u32,
    data: &[u8],
) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(bpt * width),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}

impl MapGpu {
    /// Creates all GPU resources and registers them with the egui renderer.
    pub fn install(rs: &egui_wgpu::RenderState, map: &MapData, palette: &[u8]) {
        let device = &rs.device;
        let queue = &rs.queue;
        let palette_len = map.palette_len();
        let dims = (map.width, map.height);

        let ids = texture(
            device,
            queue,
            "province_ids",
            dims,
            wgpu::TextureFormat::R16Uint,
            2,
            bytemuck::cast_slice(&map.ids),
        );
        let fields = texture(
            device,
            queue,
            "fields",
            dims,
            wgpu::TextureFormat::Rgba8Unorm,
            4,
            &map.fields,
        );
        let pal = texture(
            device,
            queue,
            "palette",
            (palette_len, PALETTE_ROWS),
            wgpu::TextureFormat::Rgba8Unorm,
            4,
            palette,
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("fields_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("map_uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let seg_bytes: &[u8] = bytemuck::cast_slice(&map.segments);
        let segments = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("segments"),
            size: (seg_bytes.len() as u64).max(20),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&segments, 0, seg_bytes);

        let tex_entry = |binding, sample_type| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("map_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(std::mem::size_of::<Uniforms>() as u64),
                    },
                    count: None,
                },
                tex_entry(1, wgpu::TextureSampleType::Uint),
                tex_entry(2, wgpu::TextureSampleType::Float { filterable: false }),
                tex_entry(3, wgpu::TextureSampleType::Float { filterable: true }),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let view = |t: &wgpu::Texture| t.create_view(&Default::default());
        let (ids_v, pal_v, fields_v) = (view(&ids), view(&pal), view(&fields));
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("map_bg"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&ids_v),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&pal_v),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&fields_v),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("map_pl"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });

        let fill_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("map_fill"),
            source: wgpu::ShaderSource::Wgsl(FILL_SHADER.into()),
        });
        let line_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("map_lines"),
            source: wgpu::ShaderSource::Wgsl(LINE_SHADER.into()),
        });
        let target = |blend| {
            [Some(wgpu::ColorTargetState {
                format: rs.target_format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })]
        };
        let fill_targets = target(None);
        let line_targets = target(Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING));
        let fill = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("map_fill"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &fill_module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &fill_module,
                entry_point: Some("fs_main"),
                targets: &fill_targets,
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let lines = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("map_lines"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &line_module,
                entry_point: Some("vs_line"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Segment>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Uint32],
                })],
                compilation_options: Default::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &line_module,
                entry_point: Some("fs_line"),
                targets: &line_targets,
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });

        let gpu = MapGpu {
            fill,
            lines,
            bind_group,
            uniforms,
            palette: pal,
            palette_len,
            segments,
            segment_count: map.segments.len() as u32,
            fields,
            dims,
            srgb: rs.target_format.is_srgb(),
        };
        rs.renderer.write().callback_resources.insert(gpu);
    }
}

/// Per-frame paint callback.
pub struct MapCallback {
    pub uniforms: Uniforms,
    /// New palette bytes when the map mode or ownership changed this frame.
    pub palette: Option<Vec<u8>>,
    /// Reclassified border segments after ownership changed.
    pub segments: Option<Vec<Segment>>,
    /// Recomputed distance fields after ownership changed.
    pub fields: Option<Vec<u8>>,
}

impl egui_wgpu::CallbackTrait for MapCallback {
    fn prepare(
        &self,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &egui_wgpu::ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(gpu) = resources.get::<MapGpu>() else {
            return Vec::new();
        };
        let mut u = self.uniforms;
        u.p1[1] = if gpu.srgb { 1.0 } else { 0.0 };
        queue.write_buffer(&gpu.uniforms, 0, bytemuck::bytes_of(&u));
        if let Some(p) = &self.palette {
            write_texture(queue, &gpu.palette, (gpu.palette_len, PALETTE_ROWS), 4, p);
        }
        if let Some(segs) = &self.segments {
            queue.write_buffer(&gpu.segments, 0, bytemuck::cast_slice(segs));
        }
        if let Some(f) = &self.fields {
            write_texture(queue, &gpu.fields, gpu.dims, 4, f);
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: eframe::egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        let Some(gpu) = resources.get::<MapGpu>() else {
            return;
        };
        pass.set_bind_group(0, &gpu.bind_group, &[]);
        pass.set_pipeline(&gpu.fill);
        pass.draw(0..3, 0..1);
        if gpu.segment_count > 0 {
            pass.set_pipeline(&gpu.lines);
            pass.set_vertex_buffer(0, gpu.segments.slice(..));
            pass.draw(0..6, 0..gpu.segment_count);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{FILL_SHADER, LINE_SHADER};

    /// Parses and validates the WGSL with naga so shader errors fail `cargo test`
    /// instead of panicking at startup.
    fn validate(src: &str) {
        let module = naga::front::wgsl::parse_str(src)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(src)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("WGSL validation");
    }

    #[test]
    fn fill_shader_validates() {
        validate(FILL_SHADER);
    }

    #[test]
    fn line_shader_validates() {
        validate(LINE_SHADER);
    }
}
