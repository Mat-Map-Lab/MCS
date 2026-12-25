//! Drawing the 2D map with wgpu, inside egui's render pass: all tiles in one texture array, drawn in
//! one instanced call; lines from point buffers that only grow. Tiles, lines and pipelines are shared
//! by all maps; each has its own view of them ([`ViewGpu`]).
//!
//! The 2D map must never pay for a 3D one: a 3D view (terrain, globe) gets its own pipelines and
//! depth buffer, made when it first opens, and shares only data ([`TileAtlas`], the loader).

use bytemuck::{Pod, Zeroable};
use eframe::egui;
use eframe::egui_wgpu::{self, CallbackResources, CallbackTrait, RenderState, wgpu};

use crate::tiles::TILE;

/// Tiles kept on the GPU, 256 KB each. A 4K map of two layers shows up to ~600.
pub const MAX_SLOTS: u32 = 1024;
const MAX_LINES: usize = 256;
/// Uniform offsets are multiples of 256 (wgpu's default limit).
const LINE_STRIDE: u64 = 256;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct TileInstance {
    /// Left, top, right, bottom in physical px from the center.
    pub rect: [f32; 4],
    pub uv: [f32; 4],
    pub slot: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LineView {
    color: [f32; 4],
    origin_px: [f32; 2],
    half_size: [f32; 2],
    scale: f32,
    half_width: f32,
    _pad: [f32; 2],
}

/// The array layers the device must allow for [`MAX_SLOTS`] tiles (what the adapter has at most).
pub fn device_limits(adapter: &wgpu::Adapter) -> wgpu::Limits {
    let has = adapter.limits();
    wgpu::Limits {
        max_texture_array_layers: has.max_texture_array_layers.min(MAX_SLOTS),
        max_texture_dimension_2d: has.max_texture_dimension_2d.min(16_384),
        max_buffer_size: has.max_buffer_size.min(1 << 30),
        ..if adapter.get_info().backend == wgpu::Backend::Gl {
            wgpu::Limits::downlevel_webgl2_defaults()
        } else {
            wgpu::Limits::default()
        }
    }
}

/// The tiles' pixels on the GPU: one texture array, a slot per tile.
pub struct TileAtlas {
    queue: wgpu::Queue,
    texture: wgpu::Texture,
    pub slots: u32,
}

/// The 2D maps' pipelines, one for all of them.
pub struct MapGpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    tile_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    tile_layout: wgpu::BindGroupLayout,
    line_layout: wgpu::BindGroupLayout,
    tiles: wgpu::TextureView,
    slots: u32,
    sampler: wgpu::Sampler,
}

/// One map's per-frame buffers: several maps are drawn in the same frame.
pub struct ViewGpu {
    tile_bind: wgpu::BindGroup,
    tile_view: wgpu::Buffer,
    instances: wgpu::Buffer,
    line_bind: wgpu::BindGroup,
    line_views: wgpu::Buffer,
}

/// A line's points on the GPU. Appending uploads only the new ones.
pub struct GpuLine {
    /// World coordinates the points are kept relative to.
    origin: Option<[f64; 2]>,
    buffer: Option<wgpu::Buffer>,
    points: Vec<[f32; 2]>,
    /// Points from here on are drawn; earlier ones are given up.
    start: usize,
    pub color: egui::Color32,
    /// Points (logical px).
    pub width: f32,
}

impl GpuLine {
    pub fn new(color: egui::Color32, width: f32) -> Self {
        Self {
            origin: None,
            buffer: None,
            points: Vec::new(),
            start: 0,
            color,
            width,
        }
    }

    pub fn len(&self) -> usize {
        self.points.len() - self.start
    }

    /// The segments drawn, as instances.
    pub fn segments(&self, points: usize) -> std::ops::Range<u32> {
        self.start as u32..points.saturating_sub(1) as u32
    }

    /// Give up the oldest points, down to `keep`. The number to drop from what is kept beside
    /// them, when enough gathered to make the buffer anew.
    pub fn trim(&mut self, gpu: &MapGpu, keep: usize) -> Option<usize> {
        self.start = self.start.max(self.points.len().saturating_sub(keep));
        if self.start < keep.max(1024) {
            return None;
        }
        let gone = std::mem::take(&mut self.start);
        self.points.drain(..gone);
        if let Some(b) = &self.buffer {
            gpu.queue.write_buffer(b, 0, bytemuck::cast_slice(&self.points));
        }
        Some(gone)
    }

    /// Its origin (world coordinates) and points, once it has any.
    pub fn on_gpu(&self) -> Option<([f64; 2], &wgpu::Buffer)> {
        Some((self.origin?, self.buffer.as_ref()?))
    }

    /// Its points, in world coordinates.
    pub fn points(&self) -> impl Iterator<Item = [f64; 2]> {
        let o = self.origin.unwrap_or_default();
        self.points.iter().map(move |p| [o[0] + f64::from(p[0]), o[1] + f64::from(p[1])])
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn append(&mut self, gpu: &MapGpu, new: impl IntoIterator<Item = [f64; 2]>) {
        let mut new = new.into_iter().peekable();
        let Some(&first) = new.peek() else { return };
        let origin = *self.origin.get_or_insert(first);
        let from = self.points.len();
        self.points.extend(new.map(|p| {
            // The short way round, so a line across the antimeridian stays in one piece.
            let dx = p[0] - origin[0];
            [(dx - dx.round()) as f32, (p[1] - origin[1]) as f32]
        }));
        let needed = std::mem::size_of_val(&self.points[..]) as u64;
        match &self.buffer {
            Some(b) if b.size() >= needed => {
                gpu.queue.write_buffer(b, (from * 8) as u64, bytemuck::cast_slice(&self.points[from..]));
            }
            _ => {
                let b = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("map line"),
                    size: (needed * 2).max(8 * 1024),
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                gpu.queue.write_buffer(&b, 0, bytemuck::cast_slice(&self.points));
                self.buffer = Some(b);
            }
        }
    }
}

impl TileAtlas {
    /// For `slots` tiles, or as many as the GPU takes.
    pub fn new(rs: &RenderState, slots: u32) -> Self {
        let device = &rs.device;
        let slots = device.limits().max_texture_array_layers.min(slots);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("map tiles"),
            size: wgpu::Extent3d {
                width: TILE,
                height: TILE,
                depth_or_array_layers: slots,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            // Not sRGB: egui's target takes gamma-encoded values, which tiles already are.
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        Self {
            queue: rs.queue.clone(),
            texture,
            slots,
        }
    }

    pub fn view(&self) -> wgpu::TextureView {
        self.texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        })
    }

    pub fn upload(&self, slot: u32, rgba: &[u8]) {
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: 0, y: 0, z: slot },
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(TILE * 4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: TILE,
                height: TILE,
                depth_or_array_layers: 1,
            },
        );
    }
}

impl MapGpu {
    pub fn new(rs: &RenderState, atlas: &TileAtlas) -> Self {
        let (device, queue) = (rs.device.clone(), rs.queue.clone());
        let texture_view = atlas.view();
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniform = |dynamic, size: usize| wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: dynamic,
                min_binding_size: wgpu::BufferSize::new(size as u64),
            },
            count: None,
        };
        let tile_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("map tiles"),
            entries: &[
                uniform(false, 8),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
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
        });
        let line_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("map lines"),
            entries: &[uniform(true, size_of::<LineView>())],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("map"),
            source: wgpu::ShaderSource::Wgsl(include_str!("map.wgsl").into()),
        });
        let pipeline = |label, layout: &wgpu::BindGroupLayout, vs, fs, buffers: &[Option<wgpu::VertexBufferLayout<'_>>]| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: rs.target_format,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let per_instance = |stride, attributes| {
            Some(wgpu::VertexBufferLayout {
                array_stride: stride,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes,
            })
        };
        let tile_attrs = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Uint32];
        let (a, b) = (wgpu::vertex_attr_array![0 => Float32x2], wgpu::vertex_attr_array![1 => Float32x2]);
        let tile_pipeline = pipeline(
            "map tiles",
            &tile_layout,
            "tile_vs",
            "tile_fs",
            &[per_instance(size_of::<TileInstance>() as u64, &tile_attrs)],
        );
        let line_pipeline = pipeline("map lines", &line_layout, "line_vs", "line_fs", &[per_instance(8, &a), per_instance(8, &b)]);
        Self {
            device,
            queue,
            tile_pipeline,
            line_pipeline,
            tile_layout,
            line_layout,
            tiles: texture_view,
            slots: atlas.slots,
            sampler,
        }
    }
}

impl ViewGpu {
    pub fn new(gpu: &MapGpu) -> Self {
        let device = &gpu.device;
        let buffer = |label, size, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let tile_view = buffer("map view", 16, wgpu::BufferUsages::UNIFORM);
        // Every slot can be drawn four times over (a parent standing in for several tiles).
        let instance_bytes = u64::from(gpu.slots) * 4 * size_of::<TileInstance>() as u64;
        let instances = buffer("map tile instances", instance_bytes, wgpu::BufferUsages::VERTEX);
        let line_views = buffer("map line views", MAX_LINES as u64 * LINE_STRIDE, wgpu::BufferUsages::UNIFORM);

        let tile_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("map tiles"),
            layout: &gpu.tile_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: tile_view.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&gpu.tiles),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&gpu.sampler),
                },
            ],
        });
        let line_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("map lines"),
            layout: &gpu.line_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &line_views,
                    offset: 0,
                    size: wgpu::BufferSize::new(size_of::<LineView>() as u64),
                }),
            }],
        });
        Self {
            tile_bind,
            tile_view,
            instances,
            line_bind,
            line_views,
        }
    }

    /// The shape that draws this frame's map in `rect`; `lines` are drawn in order over the tiles.
    pub fn paint<'a>(
        &self,
        gpu: &MapGpu,
        rect: egui::Rect,
        pixels_per_point: f32,
        camera: &crate::camera::Camera,
        tiles: &[TileInstance],
        lines: impl Iterator<Item = &'a GpuLine>,
    ) -> egui::Shape {
        let half = rect.size() * pixels_per_point / 2.0;
        gpu.queue.write_buffer(&self.tile_view, 0, bytemuck::bytes_of(&[half.x, half.y, 0.0, 0.0]));
        let max = (self.instances.size() / size_of::<TileInstance>() as u64) as usize;
        let tiles = &tiles[..tiles.len().min(max)];
        gpu.queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(tiles));

        let mut draws = Vec::new();
        let mut views = Vec::new();
        for l in lines.take(MAX_LINES) {
            let (Some(origin), Some(buffer)) = (l.origin, &l.buffer) else { continue };
            if l.segments(l.points.len()).is_empty() {
                continue;
            }
            let at = camera.to_px(origin);
            let view = LineView {
                // Premultiplied and gamma-encoded, as egui's own colors.
                color: l.color.to_array().map(|c| f32::from(c) / 255.0),
                origin_px: [at[0] as f32, at[1] as f32],
                half_size: [half.x, half.y],
                scale: camera.scale() as f32,
                half_width: l.width * pixels_per_point / 2.0,
                _pad: [0.0; 2],
            };
            views.resize(draws.len() * LINE_STRIDE as usize, 0u8);
            views.extend_from_slice(bytemuck::bytes_of(&view));
            draws.push((buffer.clone(), l.segments(l.points.len())));
        }
        gpu.queue.write_buffer(&self.line_views, 0, &views);
        egui_wgpu::Callback::new_paint_callback(
            rect,
            Paint {
                tile_pipeline: gpu.tile_pipeline.clone(),
                tile_bind: self.tile_bind.clone(),
                instances: self.instances.clone(),
                tile_count: tiles.len() as u32,
                line_pipeline: gpu.line_pipeline.clone(),
                line_bind: self.line_bind.clone(),
                lines: draws,
            },
        )
        .into()
    }
}

struct Paint {
    tile_pipeline: wgpu::RenderPipeline,
    tile_bind: wgpu::BindGroup,
    instances: wgpu::Buffer,
    tile_count: u32,
    line_pipeline: wgpu::RenderPipeline,
    line_bind: wgpu::BindGroup,
    lines: Vec<(wgpu::Buffer, std::ops::Range<u32>)>,
}

impl CallbackTrait for Paint {
    fn paint(&self, _info: egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, _resources: &CallbackResources) {
        if self.tile_count > 0 {
            pass.set_pipeline(&self.tile_pipeline);
            pass.set_bind_group(0, &self.tile_bind, &[]);
            pass.set_vertex_buffer(0, self.instances.slice(..));
            pass.draw(0..4, 0..self.tile_count);
        }
        if !self.lines.is_empty() {
            pass.set_pipeline(&self.line_pipeline);
        }
        for (i, (points, segments)) in self.lines.iter().enumerate() {
            pass.set_bind_group(0, &self.line_bind, &[i as u32 * LINE_STRIDE as u32]);
            pass.set_vertex_buffer(0, points.slice(..));
            pass.set_vertex_buffer(1, points.slice(8..));
            pass.draw(0..4, segments.clone());
        }
    }
}
