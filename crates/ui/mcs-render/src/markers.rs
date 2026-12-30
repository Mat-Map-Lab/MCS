//! Many round markers (waypoints, points of a fence, …) drawn on the GPU in one instanced call.
//! A set is sent again only when it changes: moving the map moves one uniform.
//!
//! Made when the first marker is: a map without any pays nothing.

use bytemuck::{Pod, Zeroable};
use egui::{Color32, FontId};
use egui_wgpu::{CallbackResources, CallbackTrait, RenderState, wgpu};

use crate::camera::Camera;

/// What can be written in a marker.
const GLYPHS: &str = "0123456789+-HLTRSFEGABCDJUWXY!?.";
const TEXT: usize = 8;

/// One marker. Sizes in points.
#[derive(Clone, Copy, PartialEq)]
pub struct Marker<'a> {
    /// World coordinates (2D) or px from the view's center.
    pub at: [f64; 2],
    pub text: &'a str,
    /// To the outside of its ring.
    pub radius: f32,
    pub ring_width: f32,
    /// A thin circle further out (it can be dragged); 0: none.
    pub halo: f32,
    pub fill: Color32,
    pub ring: Color32,
    pub text_color: Color32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    at: [f32; 2],
    size: [f32; 4],
    fill: [u8; 4],
    ring: [u8; 4],
    text_color: [u8; 4],
    text: [u8; TEXT],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, PartialEq)]
struct View {
    origin: [f32; 2],
    half_size: [f32; 2],
    corner: [f32; 2],
    scale: f32,
    ppp: f32,
}

#[derive(Clone)]
struct Glyphs {
    ppp: f32,
    bind: wgpu::BindGroup,
    /// Points from one character to the next.
    advance: f32,
}

/// What all sets share: the pipeline and the characters.
pub struct MarkerGpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    view_layout: wgpu::BindGroupLayout,
    glyph_layout: wgpu::BindGroupLayout,
    glyphs: Vec<Glyphs>,
}

impl MarkerGpu {
    pub fn new(rs: &RenderState) -> Self {
        let device = rs.device.clone();
        let uniform = |binding, size: usize| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: wgpu::BufferSize::new(size as u64),
            },
            count: None,
        };
        let view_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("markers"),
            entries: &[uniform(0, size_of::<View>())],
        });
        let glyph_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("marker glyphs"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                uniform(1, 16),
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("markers"),
            source: wgpu::ShaderSource::Wgsl(include_str!("markers.wgsl").into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("markers"),
            bind_group_layouts: &[Some(&view_layout), Some(&glyph_layout)],
            immediate_size: 0,
        });
        let attributes = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x4, 2 => Unorm8x4, 3 => Unorm8x4, 4 => Unorm8x4, 5 => Uint32x2];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("markers"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("marker_vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Instance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &attributes,
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: crate::gpu::no_stencil(),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("marker_fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: rs.target_format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            queue: rs.queue.clone(),
            device,
            pipeline,
            view_layout,
            glyph_layout,
            glyphs: Vec::new(),
        }
    }

    /// The characters as egui draws them at this scale, copied from its own font picture.
    fn glyphs(&mut self, ctx: &egui::Context) -> Glyphs {
        let ppp = ctx.pixels_per_point();
        // One for each scale: windows on two monitors are drawn in the same frame.
        if let Some(g) = self.glyphs.iter().find(|g| g.ppp == ppp) {
            return g.clone();
        }
        if self.glyphs.len() >= 4 {
            self.glyphs.remove(0);
        }
        let new = {
            let font = mcs_ui::theme::bold(11.0);
            let (rows, font_image) = ctx.fonts_mut(|f| {
                let rows: Vec<_> = GLYPHS
                    .chars()
                    .map(|c| {
                        let font = if c == '+' { FontId::proportional(13.0) } else { font.clone() };
                        f.layout_no_wrap(c.into(), font, Color32::WHITE)
                    })
                    .collect();
                (rows, f.image())
            });
            // Digits are all as wide; anything wider stands alone in its marker.
            let size = rows.first().map_or(egui::Vec2::ZERO, |g| g.size());
            let digit = (size.x * ppp).round().max(1.0) as usize;
            let height = (size.y * ppp).ceil().max(1.0) as usize;
            let mut pixels = vec![0u8; digit * GLYPHS.len() * height];
            let stride = digit * GLYPHS.len();
            let [w, h] = font_image.resolution();
            for (i, galley) in rows.iter().enumerate() {
                let Some(row) = galley.rows.first() else { continue };
                let Some(g) = row.row.glyphs.first() else { continue };
                let place = row.pos.to_vec2() + g.pos.to_vec2() + g.uv_rect.offset;
                let left = (place.x * ppp + (digit as f32 - g.advance_width * ppp) / 2.0).round() as i64;
                let top = (place.y * ppp + (height as f32 - galley.size().y * ppp) / 2.0).round() as i64;
                for y in g.uv_rect.min[1]..g.uv_rect.max[1] {
                    for x in g.uv_rect.min[0]..g.uv_rect.max[0] {
                        let to = (left + i64::from(x - g.uv_rect.min[0]), top + i64::from(y - g.uv_rect.min[1]));
                        let inside = (0..digit as i64).contains(&to.0) && (0..height as i64).contains(&to.1);
                        if !inside || usize::from(x) >= w || usize::from(y) >= h {
                            continue;
                        }
                        let from = font_image.pixels().get(usize::from(y) * w + usize::from(x));
                        let to = pixels.get_mut(to.1 as usize * stride + i * digit + to.0 as usize);
                        if let (Some(from), Some(to)) = (from, to) {
                            *to = from.a();
                        }
                    }
                }
            }
            let size = wgpu::Extent3d {
                width: stride as u32,
                height: height as u32,
                depth_or_array_layers: 1,
            };
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("marker glyphs"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            self.queue.write_texture(
                texture.as_image_copy(),
                &pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride as u32),
                    rows_per_image: None,
                },
                size,
            );
            let cell = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("marker glyphs"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.queue
                .write_buffer(&cell, 0, bytemuck::cast_slice(&[digit as i32, height as i32, digit as i32, 0]));
            let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("marker glyphs"),
                layout: &self.glyph_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&texture.create_view(&Default::default())),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: cell.as_entire_binding(),
                    },
                ],
            });
            Glyphs {
                ppp,
                bind,
                advance: digit as f32 / ppp,
            }
        };
        self.glyphs.push(new.clone());
        new
    }

    fn view(&self) -> OnView {
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("marker view"),
            size: size_of::<View>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("markers"),
            layout: &self.view_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        OnView { buffer, bind, sent: None }
    }
}

struct OnGpu {
    instances: wgpu::Buffer,
    /// One for each copy of the world they are drawn in.
    views: Vec<OnView>,
}

struct OnView {
    buffer: wgpu::Buffer,
    bind: wgpu::BindGroup,
    sent: Option<View>,
}

/// How many worlds to the side of where they are the markers may be in view (from, to): `origin` px from the
/// middle of a view this wide, each within half a world of it, and reaching `reach` px around their places.
fn turns(origin: f64, world: f64, width: f64, reach: f64) -> std::ops::RangeInclusive<i32> {
    let far = width / 2.0 + reach + world / 2.0;
    ((-far - origin) / world).ceil() as i32..=((far - origin) / world).floor() as i32
}

/// Markers drawn together, the last on top.
#[derive(Default)]
pub struct MarkerSet {
    /// Places are world coordinates: the short way round from the first.
    world: bool,
    origin: [f64; 2],
    markers: Vec<Instance>,
    changed: bool,
    gpu: Option<OnGpu>,
}

impl MarkerSet {
    /// Start over, with places in world coordinates or in px from the view's center.
    pub fn clear(&mut self, world: bool) {
        self.world = world;
        self.markers.clear();
        self.changed = true;
    }

    pub fn len(&self) -> usize {
        self.markers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.markers.is_empty()
    }

    pub fn push(&mut self, m: Marker<'_>) {
        if self.markers.is_empty() {
            self.origin = m.at;
        }
        let dx = m.at[0] - self.origin[0];
        let dx = if self.world { dx - dx.round() } else { dx };
        let mut text = [0u8; TEXT];
        for (to, c) in text.iter_mut().zip(m.text.chars()) {
            *to = GLYPHS.find(c).map_or(0, |i| i as u8 + 1);
        }
        // `size.w` is the text's length here; `paint` knows the characters' width.
        self.markers.push(Instance {
            at: [dx as f32, (m.at[1] - self.origin[1]) as f32],
            size: [m.radius, m.ring_width, m.halo, m.text.len().min(TEXT) as f32],
            fill: m.fill.to_array(),
            ring: m.ring.to_array(),
            text_color: m.text_color.to_array(),
            text,
        });
        self.changed = true;
    }

    /// The shape that draws them; None without any.
    pub fn paint(&mut self, gpu: &mut Option<MarkerGpu>, rs: &RenderState, ctx: &egui::Context, rect: egui::Rect, camera: &Camera) -> Option<egui::Shape> {
        if self.markers.is_empty() {
            return None;
        }
        let gpu = gpu.get_or_insert_with(|| MarkerGpu::new(rs));
        let glyphs = gpu.glyphs(ctx);
        let (glyph_bind, advance, ppp) = (glyphs.bind.clone(), glyphs.advance, glyphs.ppp);
        let bytes = size_of_val(&self.markers[..]) as u64;
        if self.gpu.as_ref().is_none_or(|g| g.instances.size() < bytes) {
            self.gpu = Some(OnGpu {
                instances: gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("markers"),
                    size: (bytes * 2).max(4096),
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }),
                views: Vec::new(),
            });
            self.changed = true;
        }
        let on_gpu = self.gpu.as_mut()?;
        let scaled = on_gpu.views.iter().any(|v| v.sent.is_some_and(|v| v.ppp != ppp));
        if std::mem::take(&mut self.changed) || scaled {
            let sized: Vec<Instance> = self
                .markers
                .iter()
                .map(|m| {
                    // A pill once the text no longer fits the circle.
                    let room = 2.0 * (m.size[0] - m.size[1]) - 2.0;
                    let mut m = *m;
                    m.size[3] = ((m.size[3] * advance - room) / 2.0).max(0.0);
                    m
                })
                .collect();
            gpu.queue.write_buffer(&on_gpu.instances, 0, bytemuck::cast_slice(&sized));
        }
        let half = rect.size() * ppp / 2.0;
        let (origin, scale) = if self.world {
            (camera.to_px(self.origin), camera.scale())
        } else {
            (self.origin, 1.0)
        };
        let turns = if self.world {
            let reach = self.markers.iter().map(|m| m.size[0].max(m.size[2]) + m.size[3] * advance).fold(0.0, f32::max);
            turns(origin[0], scale, f64::from(half.x) * 2.0, f64::from(reach * ppp))
        } else {
            0..=0
        };
        let mut binds = Vec::new();
        for (i, k) in turns.enumerate() {
            let view = View {
                origin: [(origin[0] + f64::from(k) * scale) as f32, origin[1] as f32],
                half_size: [half.x, half.y],
                corner: [rect.min.x * ppp, rect.min.y * ppp],
                scale: scale as f32,
                ppp,
            };
            if on_gpu.views.len() <= i {
                on_gpu.views.push(gpu.view());
            }
            let Some(on_view) = on_gpu.views.get_mut(i) else { continue };
            if on_view.sent != Some(view) {
                on_view.sent = Some(view);
                gpu.queue.write_buffer(&on_view.buffer, 0, bytemuck::bytes_of(&view));
            }
            binds.push(on_view.bind.clone());
        }
        let paint = Paint {
            pipeline: gpu.pipeline.clone(),
            binds,
            glyphs: glyph_bind,
            instances: on_gpu.instances.clone(),
            count: self.markers.len() as u32,
        };
        Some(egui_wgpu::Callback::new_paint_callback(rect, paint).into())
    }
}

struct Paint {
    pipeline: wgpu::RenderPipeline,
    binds: Vec<wgpu::BindGroup>,
    glyphs: wgpu::BindGroup,
    instances: wgpu::Buffer,
    count: u32,
}

impl CallbackTrait for Paint {
    fn paint(&self, _info: egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, _resources: &CallbackResources) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(1, &self.glyphs, &[]);
        pass.set_vertex_buffer(0, self.instances.slice(..));
        for bind in &self.binds {
            pass.set_bind_group(0, bind, &[]);
            pass.draw(0..4, 0..self.count);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markers_are_drawn_in_every_copy_of_the_world_in_view() {
        // Close up only where they are, or on the other side of the world's edge.
        assert_eq!(turns(100.0, 1e6, 2000.0, 20.0), 0..=0);
        assert_eq!(turns(-499_500.0, 1e6, 2000.0, 20.0), 0..=1);
        // Almost two worlds wide: one that is 500 px east of the first is seen west of it too.
        let all = turns(392.0, 1024.0, 1970.0, 20.0);
        assert!(all.contains(&0) && all.contains(&-1), "{all:?}");
    }
}
