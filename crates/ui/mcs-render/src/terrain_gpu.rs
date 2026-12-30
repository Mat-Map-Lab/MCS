//! The 3D view's pipelines, buffers and depth buffer. Made when a 3D view opens and dropped when it
//! closes, so the 2D map never pays for them. It draws to its own picture before egui's pass, and
//! egui's pass only copies that in.

use std::ops::Range;

use bytemuck::{Pod, Zeroable};
use egui_wgpu::{CallbackResources, CallbackTrait, RenderState, ScreenDescriptor, wgpu};
use mcs_vehicle::vehicle::VehicleClass;

use crate::gpu::{LinePipelines, TileAtlas, no_stencil, once};
use crate::line::{GpuLine, UNITS};
use crate::terrain::{Frame, Mat4};
use crate::vehicle_models::{Corner, Models};

/// Asked for where there is such a depth buffer: elsewhere a see-through line is darker where it
/// crosses itself.
pub const STENCIL_TOO: wgpu::Features = wgpu::Features::DEPTH32FLOAT_STENCIL8;
const SAMPLES: u32 = 4;
/// Corners along a piece of ground: 64 cells and the skirt around them.
const SIDE: u32 = 67;
const MAX_CHUNKS: usize = 4096;
const MAX_VEHICLES: usize = 256;
const MAX_LINES: usize = 256;
const MAX_RAYS: usize = 1024;
const LINE_STRIDE: u64 = 256;

/// Pictures over each other: the FAA chart's map has three, and one overlay.
pub const IMAGES: usize = 4;

/// A piece of ground: where it lies (west, north, east, south, m) and its images and heights
/// (u, v, size, slot; slot -1: none).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Chunk {
    pub rect: [f32; 4],
    /// Bottom first.
    pub images: [[f32; 4]; IMAGES],
    /// How much each covers.
    pub cover: [f32; IMAGES],
    pub height: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct VehicleInstance {
    /// Where (drawing coordinates) and how large, m.
    pub at: [f32; 4],
    pub right: [f32; 4],
    pub ahead: [f32; 4],
    /// Its last part: how much of it takes the place of the model's own colors.
    pub color: [f32; 4],
}

/// A straight line, made anew each frame (from a vehicle to the ground, along its heading, …).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Ray {
    /// Drawing coordinates, and half its width, physical px.
    from: [f32; 4],
    to: [f32; 4],
    color: [f32; 4],
}

impl Ray {
    pub fn new(from: [f64; 3], to: [f64; 3], width_px: f64, color: egui::Color32) -> Self {
        let at = |[x, y, z]: [f64; 3], w: f64| [x, y, z, w].map(|v| v as f32);
        Self {
            from: at(from, width_px / 2.0),
            to: at(to, 0.0),
            color: color.to_array().map(|c| f32::from(c) / 255.0),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Scene {
    view_proj: Mat4,
    eye: [f32; 4],
    edge: [f32; 4],
    horizon: [f32; 4],
    zenith: [f32; 4],
    misc: [f32; 4],
    look: [f32; 4],
    relief: [f32; 4],
    grid: [f32; 4],
    overlay: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LineView {
    color: [f32; 4],
    center: [i32; 2],
    rest: [f32; 2],
    meters: f32,
    half_width: f32,
    tall: f32,
    _pad: f32,
}

/// The altitudes of a line's points on the GPU (its places are the 2D map's [`GpuLine`]).
#[derive(Default)]
pub struct GpuAltitudes {
    buffer: Option<wgpu::Buffer>,
    sent: usize,
}

impl GpuAltitudes {
    /// Send what `alts` has more than last time. As a line's points: one before them, one after.
    pub fn sync(&mut self, gpu: &TerrainGpu, alts: &[f32]) {
        if self.sent == alts.len() {
            return;
        }
        let needed = (alts.len() as u64 + 2) * 4;
        let from = match &self.buffer {
            Some(b) if b.size() >= needed && self.sent < alts.len() => self.sent,
            _ => {
                self.buffer = Some(gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("line altitudes"),
                    size: (needed * 2).max(512),
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
                0
            }
        };
        if let (Some(b), Some(new)) = (&self.buffer, alts.get(from..)) {
            gpu.queue.write_buffer(b, (from as u64 + 1) * 4, bytemuck::cast_slice(new));
        }
        self.sent = alts.len();
    }
}

struct Targets {
    size: [u32; 2],
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    picture: wgpu::TextureView,
    copy_bind: wgpu::BindGroup,
}

pub struct TerrainGpu {
    depth: wgpu::TextureFormat,
    with_stencil: bool,
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    scene: wgpu::Buffer,
    scene_bind: wgpu::BindGroup,
    chunks: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_count: u32,
    vehicles: wgpu::Buffer,
    models: Models,
    corners: wgpu::Buffer,
    line_views: wgpu::Buffer,
    line_bind: wgpu::BindGroup,
    rays: wgpu::Buffer,
    ground: wgpu::RenderPipeline,
    sky: wgpu::RenderPipeline,
    /// Behind the terrain, and before it.
    ray: [wgpu::RenderPipeline; 2],
    lines: LinePipelines,
    /// Of a line, what is behind the terrain.
    hidden: wgpu::RenderPipeline,
    /// Behind the terrain, and before it.
    vehicle: [wgpu::RenderPipeline; 2],
    copy: wgpu::RenderPipeline,
    copy_layout: wgpu::BindGroupLayout,
    targets: Option<Targets>,
}

/// Two triangles for each cell of the grid.
fn grid_indices() -> Vec<u16> {
    let at = |x: u32, y: u32| (y * SIDE + x) as u16;
    (0..SIDE - 1)
        .flat_map(|y| (0..SIDE - 1).flat_map(move |x| [at(x, y), at(x, y + 1), at(x + 1, y), at(x + 1, y), at(x, y + 1), at(x + 1, y + 1)]))
        .collect()
}

impl TerrainGpu {
    pub fn new(rs: &RenderState, images: &TileAtlas, heights: &TileAtlas) -> Self {
        let device = rs.device.clone();
        let buffer = |label, size: usize, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let scene = buffer("3D scene", size_of::<Scene>(), wgpu::BufferUsages::UNIFORM);
        let chunks = buffer("3D ground", MAX_CHUNKS * size_of::<Chunk>(), wgpu::BufferUsages::VERTEX);
        let vehicles = buffer("3D vehicles", MAX_VEHICLES * size_of::<VehicleInstance>(), wgpu::BufferUsages::VERTEX);
        let models = Models::build();
        let corners = buffer("3D vehicle models", size_of_val(&models.corners[..]), wgpu::BufferUsages::VERTEX);
        rs.queue.write_buffer(&corners, 0, bytemuck::cast_slice(&models.corners));
        let line_views = buffer("3D line views", MAX_LINES * LINE_STRIDE as usize, wgpu::BufferUsages::UNIFORM);
        let rays = buffer("3D rays", MAX_RAYS * size_of::<Ray>(), wgpu::BufferUsages::VERTEX);
        let grid = grid_indices();
        let indices = buffer("3D grid", size_of_val(&grid[..]), wgpu::BufferUsages::INDEX);
        rs.queue.write_buffer(&indices, 0, bytemuck::cast_slice(&grid));

        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty,
            count: None,
        };
        let uniform = |dynamic, size: usize| wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: dynamic,
            min_binding_size: wgpu::BufferSize::new(size as u64),
        };
        let texture = |view_dimension| wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension,
            multisampled: false,
        };
        let scene_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("3D scene"),
            entries: &[
                entry(0, uniform(false, size_of::<Scene>())),
                entry(1, texture(wgpu::TextureViewDimension::D2Array)),
                entry(2, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                entry(3, texture(wgpu::TextureViewDimension::D2Array)),
            ],
        });
        let line_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("3D lines"),
            entries: &[entry(0, uniform(true, size_of::<LineView>()))],
        });
        let copy_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("3D picture"),
            entries: &[entry(0, texture(wgpu::TextureViewDimension::D2))],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let scene_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("3D scene"),
            layout: &scene_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: scene.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&images.view()),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&heights.view()),
                },
            ],
        });
        let line_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("3D lines"),
            layout: &line_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &line_views,
                    offset: 0,
                    size: wgpu::BufferSize::new(size_of::<LineView>() as u64),
                }),
            }],
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("3D"),
            source: wgpu::ShaderSource::Wgsl(concat!(include_str!("line.wgsl"), include_str!("relief.wgsl"), include_str!("terrain.wgsl")).into()),
        });
        let copy_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("3D picture"),
            source: wgpu::ShaderSource::Wgsl(include_str!("copy.wgsl").into()),
        });
        let with_stencil = device.features().contains(STENCIL_TOO);
        let depth = if with_stencil {
            wgpu::TextureFormat::Depth32FloatStencil8
        } else {
            wgpu::TextureFormat::Depth32Float
        };
        struct Kind<'a> {
            label: &'a str,
            shader: &'a wgpu::ShaderModule,
            entry: [&'a str; 2],
            layouts: &'a [Option<&'a wgpu::BindGroupLayout>],
            buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
            topology: wgpu::PrimitiveTopology,
            /// Writes depth; None: no depth buffer at all.
            depth: Option<bool>,
            /// Only what is behind something.
            behind: bool,
            blend: Option<wgpu::BlendState>,
            stencil: wgpu::StencilState,
        }
        let pipeline = |k: Kind<'_>| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(k.label),
                bind_group_layouts: k.layouts,
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(k.label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: k.shader,
                    entry_point: Some(k.entry[0]),
                    compilation_options: Default::default(),
                    buffers: k.buffers,
                },
                primitive: wgpu::PrimitiveState {
                    topology: k.topology,
                    ..Default::default()
                },
                depth_stencil: k.depth.map_or_else(no_stencil, |write| {
                    Some(wgpu::DepthStencilState {
                        format: depth,
                        depth_write_enabled: Some(write),
                        // Reversed: nearer is greater.
                        depth_compare: Some(if k.behind {
                            wgpu::CompareFunction::Less
                        } else {
                            wgpu::CompareFunction::GreaterEqual
                        }),
                        stencil: k.stencil.clone(),
                        bias: Default::default(),
                    })
                }),
                multisample: wgpu::MultisampleState {
                    count: if k.depth.is_some() { SAMPLES } else { 1 },
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: k.shader,
                    entry_point: Some(k.entry[1]),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: rs.target_format,
                        blend: k.blend,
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
        let seven = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4];
        let four = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4];
        let ends = wgpu::vertex_attr_array![
            0 => Sint32x2, 1 => Sint32x2, 2 => Sint32x2, 3 => Sint32x2, 4 => Float32, 5 => Float32, 6 => Float32, 7 => Float32
        ];
        let ends = ends.map(|a| [wgpu::VertexAttribute { offset: 0, ..a }]);
        let scene_only: &[Option<&wgpu::BindGroupLayout>] = &[Some(&scene_layout)];
        let list = wgpu::PrimitiveTopology::TriangleList;
        let ground = pipeline(Kind {
            label: "3D ground",
            shader: &shader,
            entry: ["ground_vs", "ground_fs"],
            layouts: scene_only,
            buffers: &[per_instance(size_of::<Chunk>() as u64, &seven)],
            topology: list,
            depth: Some(true),
            behind: false,
            blend: None,
            stencil: Default::default(),
        });
        let corner = wgpu::vertex_attr_array![4 => Float32x3, 5 => Float32x3, 6 => Float32x3];
        let vehicle = [true, false].map(|behind| {
            pipeline(Kind {
                label: "3D vehicles",
                shader: &shader,
                entry: ["vehicle_vs", if behind { "vehicle_behind_fs" } else { "vehicle_fs" }],
                layouts: scene_only,
                buffers: &[
                    per_instance(size_of::<VehicleInstance>() as u64, &four),
                    Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<Corner>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &corner,
                    }),
                ],
                topology: list,
                depth: Some(!behind),
                behind,
                blend: behind.then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                stencil: Default::default(),
            })
        });
        let sky = pipeline(Kind {
            label: "3D sky",
            shader: &shader,
            entry: ["sky_vs", "sky_fs"],
            layouts: scene_only,
            buffers: &[],
            topology: list,
            depth: Some(false),
            behind: false,
            blend: None,
            stencil: Default::default(),
        });
        let ends = ends.each_ref().map(|a| per_instance(a[0].format.size(), a));
        let line = |fs, stencil, behind| {
            pipeline(Kind {
                label: "3D lines",
                shader: &shader,
                entry: ["line_vs", fs],
                layouts: &[Some(&scene_layout), Some(&line_layout)],
                buffers: &ends,
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                depth: Some(false),
                behind,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                stencil,
            })
        };
        let hidden = line("line_behind_fs", Default::default(), true);
        let solid = line("line_fs", Default::default(), false);
        let lines = if with_stencil {
            LinePipelines {
                core: line("line_core_fs", once(true), false),
                edge: line("line_fs", once(false), false),
                solid,
            }
        } else {
            LinePipelines {
                core: solid.clone(),
                edge: solid.clone(),
                solid,
            }
        };
        let three = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4];
        let ray = [true, false].map(|behind| {
            pipeline(Kind {
                label: "3D rays",
                shader: &shader,
                entry: ["ray_vs", if behind { "ray_behind_fs" } else { "ray_fs" }],
                layouts: scene_only,
                buffers: &[per_instance(size_of::<Ray>() as u64, &three)],
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                depth: Some(false),
                behind,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                stencil: Default::default(),
            })
        });
        let copy = pipeline(Kind {
            label: "3D picture",
            shader: &copy_shader,
            entry: ["copy_vs", "copy_fs"],
            layouts: &[Some(&copy_layout)],
            buffers: &[],
            topology: list,
            depth: None,
            behind: false,
            blend: None,
            stencil: Default::default(),
        });
        Self {
            queue: rs.queue.clone(),
            format: rs.target_format,
            scene,
            scene_bind,
            chunks,
            indices,
            index_count: grid.len() as u32,
            vehicles,
            models,
            corners,
            line_views,
            line_bind,
            rays,
            ground,
            sky,
            ray,
            lines,
            hidden,
            vehicle,
            copy,
            copy_layout,
            targets: None,
            depth,
            with_stencil,
            device,
        }
    }

    /// The pictures to draw into, made again when the view's size changes.
    fn targets(&mut self, size: [u32; 2]) -> &Targets {
        if self.targets.as_ref().is_some_and(|t| t.size != size) {
            self.targets = None;
        }
        self.targets.get_or_insert_with(|| {
            let make = |label, format, sample_count, more| {
                let t = self.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | more,
                    view_formats: &[],
                });
                t.create_view(&Default::default())
            };
            let none = wgpu::TextureUsages::empty();
            let picture = make("3D picture", self.format, 1, wgpu::TextureUsages::TEXTURE_BINDING);
            Targets {
                size,
                color: make("3D color", self.format, SAMPLES, none),
                depth: make("3D depth", self.depth, SAMPLES, none),
                copy_bind: self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("3D picture"),
                    layout: &self.copy_layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&picture),
                    }],
                }),
                picture,
            }
        })
    }

    /// The shape that draws this frame in `rect`.
    #[allow(clippy::too_many_arguments)] // one scene, drawn from one place
    pub fn paint<'a>(
        &mut self,
        rect: egui::Rect,
        pixels_per_point: f32,
        frame: &Frame,
        edge: [f32; 4],
        [look, mut relief, grid]: [[f32; 4]; 3],
        // The Terrain overlay: lowest and highest ground, how much it covers.
        overlay: [f32; 3],
        chunks: &[Chunk],
        vehicles: &mut [(VehicleClass, VehicleInstance)],
        lines: impl Iterator<Item = (&'a GpuLine, &'a GpuAltitudes)>,
        rays: &[Ray],
    ) -> egui::Shape {
        let [turned, horizon] = frame.horizon();
        let [x, y, z] = frame.eye.map(|v| v as f32);
        relief[2] = pixels_per_point;
        let scene = Scene {
            view_proj: frame.view_proj,
            eye: [x, y, z, frame.exaggeration as f32],
            edge,
            horizon: [0.72, 0.80, 0.88, 1.0],
            zenith: [0.25, 0.45, 0.72, 1.0],
            misc: [
                (frame.size_px[0] / 2.0) as f32,
                (frame.size_px[1] / 2.0) as f32,
                frame.z0 as f32,
                horizon as f32,
            ],
            look,
            relief,
            grid,
            overlay: [overlay[0], overlay[1], overlay[2], turned as f32],
        };
        let chunks = chunks.get(..chunks.len().min(MAX_CHUNKS)).unwrap_or_default();
        // Those of one class are drawn at once.
        let most = vehicles.len().min(MAX_VEHICLES);
        let vehicles = vehicles.get_mut(..most).unwrap_or_default();
        vehicles.sort_by_key(|v| v.0 as u8);
        let mut models = Vec::new();
        let mut from = 0;
        for of_one in vehicles.chunk_by(|a, b| a.0 == b.0) {
            let Some((class, _)) = of_one.first() else { continue };
            let to = from + of_one.len() as u32;
            models.push([self.models.of(*class), from..to]);
            from = to;
        }
        let vehicles: Vec<VehicleInstance> = vehicles.iter().map(|v| v.1).collect();
        self.queue.write_buffer(&self.scene, 0, bytemuck::bytes_of(&scene));
        self.queue.write_buffer(&self.chunks, 0, bytemuck::cast_slice(chunks));
        self.queue.write_buffer(&self.vehicles, 0, bytemuck::cast_slice(&vehicles));

        let mut draws = Vec::new();
        let mut views = Vec::new();
        for (l, alts) in lines.take(MAX_LINES) {
            let (Some((places, segments)), Some(alt)) = (l.whole(alts.sent), &alts.buffer) else {
                continue;
            };
            let (center, rest, tall) = l.split(frame.origin);
            let view = LineView {
                color: l.color.to_array().map(|c| f32::from(c) / 255.0),
                center,
                rest,
                meters: (frame.meters / UNITS) as f32,
                half_width: l.width * pixels_per_point / 2.0,
                tall,
                _pad: 0.0,
            };
            views.resize(draws.len() * LINE_STRIDE as usize, 0u8);
            views.extend_from_slice(bytemuck::bytes_of(&view));
            draws.push((places.clone(), alt.clone(), segments, l.see_through()));
        }
        self.queue.write_buffer(&self.line_views, 0, &views);
        let rays = rays.get(..rays.len().min(MAX_RAYS)).unwrap_or_default();
        self.queue.write_buffer(&self.rays, 0, bytemuck::cast_slice(rays));

        let size = frame.size_px.map(|v| (v.round() as u32).max(1));
        let t = self.targets(size);
        let (color, depth, picture, copy_bind) = (t.color.clone(), t.depth.clone(), t.picture.clone(), t.copy_bind.clone());
        egui_wgpu::Callback::new_paint_callback(
            rect,
            Paint {
                color,
                depth,
                picture,
                copy_bind,
                scene_bind: self.scene_bind.clone(),
                line_bind: self.line_bind.clone(),
                chunks: (self.chunks.clone(), chunks.len() as u32),
                indices: (self.indices.clone(), self.index_count),
                vehicles: (self.vehicles.clone(), self.corners.clone(), models),
                lines: draws,
                rays: (self.rays.clone(), rays.len() as u32),
                ray: self.ray.clone(),
                ground: self.ground.clone(),
                sky: self.sky.clone(),
                pipelines: self.lines.clone(),
                hidden: self.hidden.clone(),
                with_stencil: self.with_stencil,
                vehicle: self.vehicle.clone(),
                copy: self.copy.clone(),
            },
        )
        .into()
    }
}

struct Paint {
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    picture: wgpu::TextureView,
    copy_bind: wgpu::BindGroup,
    scene_bind: wgpu::BindGroup,
    line_bind: wgpu::BindGroup,
    chunks: (wgpu::Buffer, u32),
    indices: (wgpu::Buffer, u32),
    /// Which corners for which vehicles.
    vehicles: (wgpu::Buffer, wgpu::Buffer, Vec<[Range<u32>; 2]>),
    /// Places, altitudes, segments, see-through.
    lines: Vec<(wgpu::Buffer, wgpu::Buffer, Range<u32>, bool)>,
    rays: (wgpu::Buffer, u32),
    ray: [wgpu::RenderPipeline; 2],
    ground: wgpu::RenderPipeline,
    sky: wgpu::RenderPipeline,
    pipelines: LinePipelines,
    hidden: wgpu::RenderPipeline,
    with_stencil: bool,
    vehicle: [wgpu::RenderPipeline; 2],
    copy: wgpu::RenderPipeline,
}

impl CallbackTrait for Paint {
    fn prepare(
        &self,
        _device: &wgpu::Device,
        _queue: &wgpu::Queue,
        _screen: &ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        _resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("3D view"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.color,
                depth_slice: None,
                resolve_target: Some(&self.picture),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: self.with_stencil.then_some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0),
                    store: wgpu::StoreOp::Discard,
                }),
            }),
            ..Default::default()
        });
        pass.set_bind_group(0, &self.scene_bind, &[]);
        pass.set_pipeline(&self.ground);
        pass.set_vertex_buffer(0, self.chunks.0.slice(..));
        pass.set_index_buffer(self.indices.0.slice(..), wgpu::IndexFormat::Uint16);
        pass.draw_indexed(0..self.indices.1, 0, 0..self.chunks.1);
        // First behind the terrain: after the other its own far side would show through.
        for pipeline in &self.vehicle {
            pass.set_pipeline(pipeline);
            pass.set_vertex_buffer(0, self.vehicles.0.slice(..));
            pass.set_vertex_buffer(1, self.vehicles.1.slice(..));
            for [corners, which] in &self.vehicles.2 {
                pass.draw(corners.clone(), which.clone());
            }
        }
        // Where nothing else is.
        pass.set_pipeline(&self.sky);
        pass.draw(0..3, 0..1);
        for (i, (places, alts, segments, see_through)) in self.lines.iter().enumerate() {
            pass.set_bind_group(1, &self.line_bind, &[i as u32 * LINE_STRIDE as u32]);
            for k in 0..4 {
                pass.set_vertex_buffer(k, places.slice(u64::from(k) * 8..));
                pass.set_vertex_buffer(k + 4, alts.slice(u64::from(k) * 4..));
            }
            pass.set_pipeline(&self.hidden);
            pass.draw(0..4, segments.clone());
            self.pipelines.draw(&mut pass, i, segments.clone(), *see_through && self.with_stencil);
        }
        if self.rays.1 > 0 {
            pass.set_vertex_buffer(0, self.rays.0.slice(..));
            for pipeline in &self.ray {
                pass.set_pipeline(pipeline);
                pass.draw(0..4, 0..self.rays.1);
            }
        }
        Vec::new()
    }

    fn paint(&self, _info: egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, _resources: &CallbackResources) {
        pass.set_pipeline(&self.copy);
        pass.set_bind_group(0, &self.copy_bind, &[]);
        pass.draw(0..3, 0..1);
    }
}
