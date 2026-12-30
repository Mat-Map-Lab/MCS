//! Drawing the 2D map with wgpu, inside egui's render pass: all tiles in one texture array, drawn in
//! one instanced call; lines from point buffers that only grow. Tiles, lines and pipelines are shared
//! by all maps; each has its own view of them ([`ViewGpu`]).
//!
//! Zoomed out it can be a globe (globe.wgsl): the same tiles and lines through pipelines of its own,
//! made when the first one is drawn.
//!
//! The 2D map must never pay for a 3D one: a 3D view (terrain) gets its own pipelines and
//! depth buffer, made when it first opens, and shares only data ([`TileAtlas`], the loader).

use std::sync::OnceLock;

use bytemuck::{Pod, Zeroable};
use egui_wgpu::{CallbackResources, CallbackTrait, RenderState, wgpu};

use crate::line::{GpuLine, UNITS};
use crate::stars::StarsGpu;
use crate::tiles::TILE;

/// Tiles kept on the GPU, 256 KB each. A 4K map of two layers shows up to ~600.
pub const MAX_SLOTS: u32 = 1024;
const MAX_LINES: usize = 256;
/// Uniform offsets are multiples of 256 (wgpu's default limit).
const LINE_STRIDE: u64 = 256;
/// A tile on a globe is a net of this many cells each way (globe.wgsl).
const GLOBE_CELLS: u32 = 16;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct TileInstance {
    /// Left, top, right, bottom from the center, in physical px; on a globe in world units.
    pub rect: [f32; 4],
    pub uv: [f32; 4],
    pub slot: u32,
    pub opacity: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LineView {
    color: [f32; 4],
    center: [i32; 2],
    rest: [f32; 2],
    half_size: [f32; 2],
    scale: f32,
    half_width: f32,
    globe: [f32; 4],
    tall: f32,
    shift: f32,
    _pad: [f32; 2],
}

/// What egui's own pass has beside its colors, so everything drawn in it is made for it. In a
/// browser eframe has no stencil there: depth is used as one ([`in_eguis_pass`]).
pub const STENCIL: wgpu::TextureFormat = if cfg!(target_arch = "wasm32") {
    wgpu::TextureFormat::Depth24Plus
} else {
    wgpu::TextureFormat::Stencil8
};

/// For what is drawn in egui's pass and doesn't look at the stencil.
pub fn no_stencil() -> Option<wgpu::DepthStencilState> {
    Some(wgpu::DepthStencilState {
        format: STENCIL,
        depth_write_enabled: Some(false),
        depth_compare: Some(wgpu::CompareFunction::Always),
        stencil: Default::default(),
        bias: Default::default(),
    })
}

/// A see-through line covers each pixel once: only where its number isn't yet, and a `core` leaves
/// it there. Edges add up, as those of lines side by side should.
pub fn once(core: bool) -> wgpu::StencilState {
    let face = wgpu::StencilFaceState {
        compare: wgpu::CompareFunction::NotEqual,
        fail_op: wgpu::StencilOperation::Keep,
        depth_fail_op: wgpu::StencilOperation::Keep,
        pass_op: if core {
            wgpu::StencilOperation::Replace
        } else {
            wgpu::StencilOperation::Keep
        },
    };
    wgpu::StencilState {
        front: face,
        back: face,
        read_mask: 0xff,
        write_mask: 0xff,
    }
}

/// [`once`], or None for all pixels, for a line drawn in egui's pass.
pub(crate) fn in_eguis_pass(core: Option<bool>) -> Option<wgpu::DepthStencilState> {
    let mut d = no_stencil()?;
    match core {
        // The line's number is its depth.
        Some(core) if STENCIL.has_depth_aspect() => {
            (d.depth_write_enabled, d.depth_compare) = (Some(core), Some(wgpu::CompareFunction::NotEqual));
        }
        Some(core) => d.stencil = once(core),
        None => {}
    }
    Some(d)
}

/// The number of a view's `i`th line in the stencil; 0 is none's.
pub fn stencil_number(i: usize) -> u32 {
    (i % 255) as u32 + 1
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct TileView {
    half_size: [f32; 2],
    relief: [f32; 2],
    relief_opacity: f32,
    _pad: [f32; 3],
    globe: [f32; 4],
}

/// A map's tiles, bottom first.
#[derive(Clone, Default)]
pub struct Tiles<'a> {
    pub all: &'a [TileInstance],
    /// Those of them that are heights, drawn as the Terrain overlay ...
    pub relief: std::ops::Range<usize>,
    /// ... between this lowest and highest ground (m), and covering this much. In these instances
    /// `opacity` is a texel's width, m.
    pub scale: [f32; 2],
    pub opacity: f32,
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

/// A solid line is drawn in one go; a see-through one's core first, then its edges.
#[derive(Clone)]
pub struct LinePipelines {
    pub solid: wgpu::RenderPipeline,
    pub core: wgpu::RenderPipeline,
    pub edge: wgpu::RenderPipeline,
}

/// What draws a flat map, or a globe.
struct Pipelines {
    tiles: wgpu::RenderPipeline,
    relief: wgpu::RenderPipeline,
    lines: LinePipelines,
    /// Of a tile.
    vertices: u32,
}

impl Pipelines {
    /// `layouts`: of the tiles, and of the lines.
    fn new(device: &wgpu::Device, shader: &wgpu::ShaderModule, format: wgpu::TextureFormat, layouts: [&wgpu::BindGroupLayout; 2], globe: bool) -> Self {
        let [tile_layout, line_layout] = layouts;
        let pipeline = |label, layout: &wgpu::BindGroupLayout, vs, fs, buffers: &[Option<wgpu::VertexBufferLayout<'_>>], core, primitive| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive,
                depth_stencil: in_eguis_pass(core),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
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
        let quad = wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        };
        // The far side of the globe faces away.
        let net = wgpu::PrimitiveState {
            cull_mode: Some(wgpu::Face::Back),
            ..Default::default()
        };
        let (tile_vs, tile, line_vs) = if globe {
            ("globe_tile_vs", net, "globe_line_vs")
        } else {
            ("tile_vs", quad, "line_vs")
        };
        let tile_attrs = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Uint32, 3 => Float32];
        let tile_buffers = [per_instance(size_of::<TileInstance>() as u64, &tile_attrs)];
        let of_tiles = |fs| pipeline("map tiles", tile_layout, tile_vs, fs, &tile_buffers, None, tile);
        let ends = wgpu::vertex_attr_array![0 => Sint32x2, 1 => Sint32x2, 2 => Sint32x2, 3 => Sint32x2];
        let ends = ends.map(|a| [wgpu::VertexAttribute { offset: 0, ..a }]);
        let ends = ends.each_ref().map(|a| per_instance(8, a));
        let line = |fs, core| pipeline("map lines", line_layout, line_vs, fs, &ends, core, quad);
        Self {
            tiles: of_tiles("tile_fs"),
            relief: of_tiles("relief_fs"),
            lines: LinePipelines {
                solid: line("line_fs", None),
                core: line("line_core_fs", Some(true)),
                edge: line("line_fs", Some(false)),
            },
            vertices: if globe { GLOBE_CELLS * GLOBE_CELLS * 6 } else { 4 },
        }
    }
}

/// The 2D maps' pipelines, one for all of them.
pub struct MapGpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    shader: wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    flat: Pipelines,
    /// Made when the first globe is drawn.
    globe: OnceLock<Pipelines>,
    /// Likewise, when space is first seen beside one.
    stars: OnceLock<StarsGpu>,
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
                uniform(false, size_of::<TileView>()),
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
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("line.wgsl"),
                    include_str!("relief.wgsl"),
                    include_str!("map.wgsl"),
                    include_str!("globe.wgsl")
                )
                .into(),
            ),
        });
        let format = rs.target_format;
        let flat = Pipelines::new(&device, &shader, format, [&tile_layout, &line_layout], false);
        Self {
            device,
            queue,
            shader,
            format,
            flat,
            globe: OnceLock::new(),
            stars: OnceLock::new(),
            tile_layout,
            line_layout,
            tiles: texture_view,
            slots: atlas.slots,
            sampler,
        }
    }

    pub(crate) fn stars(&self) -> &StarsGpu {
        self.stars.get_or_init(|| StarsGpu::new(&self.device, self.format))
    }

    fn pipelines(&self, globe: bool) -> &Pipelines {
        if !globe {
            return &self.flat;
        }
        let layouts = [&self.tile_layout, &self.line_layout];
        self.globe
            .get_or_init(|| Pipelines::new(&self.device, &self.shader, self.format, layouts, true))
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
        let tile_view = buffer("map view", size_of::<TileView>() as u64, wgpu::BufferUsages::UNIFORM);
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
        tiles: Tiles<'_>,
        lines: impl Iterator<Item = &'a GpuLine>,
    ) -> egui::Shape {
        let half = rect.size() * pixels_per_point / 2.0;
        let round = camera.round();
        let globe = round.map_or([0.0; 4], |g| [g.radius, g.psi, g.sin, g.cos].map(|v| v as f32));
        let pipelines = gpu.pipelines(round.is_some());
        let max = (self.instances.size() / size_of::<TileInstance>() as u64) as usize;
        let all = tiles.all.get(..tiles.all.len().min(max)).unwrap_or_default();
        // The second shape of a frame has lines only: it leaves the first one's as they are.
        if !all.is_empty() {
            let view = TileView {
                half_size: [half.x, half.y],
                relief: tiles.scale,
                relief_opacity: tiles.opacity,
                _pad: [0.0; 3],
                globe,
            };
            gpu.queue.write_buffer(&self.tile_view, 0, bytemuck::bytes_of(&view));
            gpu.queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(all));
        }
        let [a, b] = [tiles.relief.start, tiles.relief.end].map(|i| i.min(all.len()));
        let part = |r: std::ops::Range<usize>, pipeline: &wgpu::RenderPipeline| (!r.is_empty()).then(|| (pipeline.clone(), r));
        let parts = [
            part(0..a, &pipelines.tiles),
            part(a..b, &pipelines.relief),
            part(b..all.len(), &pipelines.tiles),
        ];

        let mut draws = Vec::new();
        let mut views = Vec::new();
        let scale = camera.scale() / UNITS;
        // On a globe the equator is drawn larger than the middle of the view.
        let largest = round.map_or(scale, |g| scale / g.cos);
        // Each once in every copy of the world in view: those in the middle first, should there be too many.
        let lines: Vec<&GpuLine> = lines.collect();
        let shifts = std::iter::once(0.0).chain(camera.copies(f64::from(half.x) * 2.0));
        for (shift, l) in shifts.flat_map(|s| lines.iter().map(move |l| (s, *l))).take(MAX_LINES) {
            let Some((buffer, segments)) = l.at_scale(largest) else { continue };
            let (center, rest, tall) = l.split([camera.x, camera.y]);
            let view = LineView {
                // Premultiplied and gamma-encoded, as egui's own colors.
                color: l.color.to_array().map(|c| f32::from(c) / 255.0),
                center,
                rest,
                half_size: [half.x, half.y],
                scale: scale as f32,
                half_width: l.width * pixels_per_point / 2.0,
                globe,
                tall,
                shift: shift as f32,
                _pad: [0.0; 2],
            };
            views.resize(draws.len() * LINE_STRIDE as usize, 0u8);
            views.extend_from_slice(bytemuck::bytes_of(&view));
            draws.push((buffer.clone(), segments, l.see_through()));
        }
        gpu.queue.write_buffer(&self.line_views, 0, &views);
        egui_wgpu::Callback::new_paint_callback(
            rect,
            Paint {
                parts,
                tile_bind: self.tile_bind.clone(),
                instances: self.instances.clone(),
                vertices: pipelines.vertices,
                pipelines: pipelines.lines.clone(),
                line_bind: self.line_bind.clone(),
                lines: draws,
            },
        )
        .into()
    }
}

struct Paint {
    /// The tiles, bottom first: heights are drawn otherwise.
    parts: [Option<(wgpu::RenderPipeline, std::ops::Range<usize>)>; 3],
    /// Of a tile.
    vertices: u32,
    tile_bind: wgpu::BindGroup,
    instances: wgpu::Buffer,
    pipelines: LinePipelines,
    line_bind: wgpu::BindGroup,
    /// Points, segments, see-through.
    lines: Vec<(wgpu::Buffer, std::ops::Range<u32>, bool)>,
}

impl CallbackTrait for Paint {
    fn paint(&self, info: egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, _resources: &CallbackResources) {
        for (pipeline, r) in self.parts.iter().flatten() {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &self.tile_bind, &[]);
            // From where they start, not with a first instance: WebGL2 has none.
            pass.set_vertex_buffer(0, self.instances.slice((r.start * size_of::<TileInstance>()) as u64..));
            pass.draw(0..self.vertices, 0..r.len() as u32);
        }
        let viewport = info.viewport_in_pixels();
        let depth = |pass: &mut wgpu::RenderPass<'_>, from, to| {
            let [x, y, w, h] = [viewport.left_px, viewport.top_px, viewport.width_px, viewport.height_px].map(|v| v as f32);
            pass.set_viewport(x, y, w, h, from, to);
        };
        for (i, (points, segments, see_through)) in self.lines.iter().enumerate() {
            pass.set_bind_group(0, &self.line_bind, &[i as u32 * LINE_STRIDE as u32]);
            for k in 0..4 {
                pass.set_vertex_buffer(k, points.slice(u64::from(k) * 8..));
            }
            if STENCIL.has_depth_aspect() {
                let number = stencil_number(i) as f32 / 256.0;
                depth(pass, number, number);
            }
            self.pipelines.draw(pass, i, segments.clone(), *see_through);
        }
        if STENCIL.has_depth_aspect() {
            depth(pass, 0.0, 1.0);
        }
    }
}

impl LinePipelines {
    /// The `i`th line of a view, its buffers set.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, i: usize, segments: std::ops::Range<u32>, see_through: bool) {
        if see_through {
            pass.set_stencil_reference(stencil_number(i));
            pass.set_pipeline(&self.core);
            pass.draw(0..4, segments.clone());
            pass.set_pipeline(&self.edge);
        } else {
            pass.set_pipeline(&self.solid);
        }
        pass.draw(0..4, segments);
    }
}
