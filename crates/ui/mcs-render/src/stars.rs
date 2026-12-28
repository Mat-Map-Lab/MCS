//! The stars behind a globe: those really there, behind the Earth as seen from high above the middle
//! of the view at that moment, north up. The globe itself is drawn as from endlessly far away; the
//! stars as a camera sees them, 90 degrees of the sky from corner to corner whatever the zoom.
//!
//! The Earth's rotation and its axis' slow turn are the IAU 2006 ones (Capitaine et al. 2003;
//! the rotation angle: IERS Conventions 2010, eq. 5.15). Left out, as less than a pixel: nutation,
//! aberration, and UTC being up to 0.9 s off the Earth's rotation.

use std::io::Read as _;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use bytemuck::{Pod, Zeroable};
use egui_wgpu::{CallbackResources, CallbackTrait, wgpu};
use wgpu::util::DeviceExt as _;

use crate::camera::Camera;
use crate::gpu::{MapGpu, in_eguis_pass};

/// Compressed with Brotli; what is in it: scripts/stars.mjs.
static STARS: &[u8] = include_bytes!("../stars/stars.bin");
const COLORS: usize = 32;

/// A star as the GPU reads it.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Star {
    /// Its direction in J2000 axes, times 32767.
    toward: [i16; 3],
    /// Its magnitude, times 1000.
    magnitude: i16,
    color: [u8; 4],
}

/// The stars in the file; none if it can't be read.
fn unpack() -> Vec<Star> {
    let mut all = Vec::new();
    if let Err(e) = brotli_decompressor::Decompressor::new(STARS, 4096).read_to_end(&mut all) {
        log::error!("The stars can't be read: {e}");
        return Vec::new();
    }
    let Some((colors, stars)) = all.split_at_checked(COLORS * 3) else {
        return Vec::new();
    };
    let n = stars.len() / 5;
    let column = |i: usize| stars.iter().skip(i * n).take(n).copied();
    let mut u = 0u32;
    let v = column(1).zip(column(2)).map(|(low, high)| u16::from_le_bytes([low, high]));
    let looks = column(3).zip(column(4));
    let star = |((step, v), (magnitude, color)): ((u8, u16), (u8, u8))| {
        u += u32::from(step);
        // Back from an octahedron laid flat.
        let flat = |v: u32| v as f32 / 65_535.0 * 2.0 - 1.0;
        let (a, b) = (flat(u), flat(u32::from(v)));
        let up = 1.0 - a.abs() - b.abs();
        let under = (-up).max(0.0);
        let at = [a - under.copysign(a), b - under.copysign(b), up];
        let len = at[0].hypot(at[1]).hypot(at[2]);
        let color = colors.as_chunks::<3>().0.get(usize::from(color)).unwrap_or(&[255; 3]);
        Star {
            toward: at.map(|v| (v / len * 32_767.0).round() as i16),
            magnitude: i16::from(magnitude) * 50 - 1500,
            color: [color[0], color[1], color[2], 255],
        }
    };
    column(0).zip(v).zip(looks).map(star).collect()
}

type Axes = [[f64; 3]; 3];

/// Which way right, up and away from the eye are among the stars (J2000 axes), looking down at this
/// place (degrees) from above, north up.
fn axes(at: SystemTime, lat: f64, lon: f64) -> Axes {
    let unix = match at.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs_f64(),
        Err(e) => -e.duration().as_secs_f64(),
    };
    // Since J2000: days, centuries.
    let days = unix / 86_400.0 - 10_957.5;
    let t = days / 36_525.0;
    let arcsec = |v: f64| (v / 3600.0).to_radians();
    let turned = 0.779_057_273_264 + 0.002_737_811_911_354_48 * days + days.rem_euclid(1.0);
    let sidereal = turned.rem_euclid(1.0) * std::f64::consts::TAU + arcsec(0.014_506 + (4_612.156_534 + 1.391_581_7 * t) * t);

    let (sin, cos) = lat.to_radians().sin_cos();
    let (s, c) = (sidereal + lon.to_radians()).sin_cos();
    // From the axes of that day back to J2000's.
    let zeta = arcsec(2.650_545 + (2_306.083_227 + 0.298_849_9 * t) * t);
    let z = arcsec(-2.650_545 + (2_306.077_181 + 1.092_734_8 * t) * t);
    let theta = arcsec((2_004.191_903 - 0.429_493_4 * t) * t);
    let about_pole = |[x, y, up]: [f64; 3], by: f64| {
        let (s, c) = by.sin_cos();
        [c * x - s * y, s * x + c * y, up]
    };
    [[-s, c, 0.0], [-sin * c, -sin * s, cos], [-cos * c, -cos * s, -sin]].map(|v| {
        let [x, y, up] = about_pole(v, -z);
        let (s, c) = theta.sin_cos();
        about_pole([c * x + s * up, y, c * up - s * x], -zeta)
    })
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Sky {
    right: [f32; 4],
    up: [f32; 4],
    away: [f32; 4],
    focal: f32,
    // In WGSL a vec3f starts at a multiple of 16 bytes.
    _pad: [f32; 7],
}

/// What all maps share.
pub(crate) struct StarsGpu {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    stars: wgpu::Buffer,
    count: u32,
}

impl StarsGpu {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("stars"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(size_of::<Sky>() as u64),
                },
                count: None,
            }],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("stars"),
            source: wgpu::ShaderSource::Wgsl(include_str!("stars.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("stars"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("stars"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("star_vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Star>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![0 => Snorm16x4, 1 => Unorm8x4],
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: in_eguis_pass(None),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("star_fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let all = unpack();
        let stars = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("stars"),
            contents: bytemuck::cast_slice(&all),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let count = all.len() as u32;
        Self {
            pipeline,
            layout,
            stars,
            count,
        }
    }
}

/// One map's view of them; nothing until its globe's edge is first seen.
#[derive(Default)]
pub struct ViewStars(OnceLock<(wgpu::Buffer, wgpu::BindGroup)>);

impl ViewStars {
    /// The shape that draws them over all of `rect`; None: no space to be seen there.
    pub fn paint(&self, gpu: &MapGpu, rect: egui::Rect, pixels_per_point: f32, camera: &Camera, now: SystemTime) -> Option<egui::Shape> {
        let half = rect.size() * pixels_per_point / 2.0;
        if !camera.sees_edge([f64::from(half.x) * 2.0, f64::from(half.y) * 2.0]) {
            return None;
        }
        let shared = gpu.stars();
        let (buffer, bind) = self.0.get_or_init(|| {
            let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("stars' view"),
                size: size_of::<Sky>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("stars' view"),
                layout: &shared.layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                }],
            });
            (buffer, bind)
        });
        let (lat, lon) = crate::camera::lat_lon([camera.x, camera.y]);
        let [right, up, away] = axes(now, lat, lon).map(|v| v.map(|v| v as f32));
        let with = |[x, y, z]: [f32; 3], w| [x, y, z, w];
        let sky = Sky {
            right: with(right, half.x),
            up: with(up, half.y),
            away: with(away, pixels_per_point),
            focal: half.length(),
            _pad: [0.0; 7],
        };
        gpu.queue.write_buffer(buffer, 0, bytemuck::bytes_of(&sky));
        let paint = Paint {
            pipeline: shared.pipeline.clone(),
            bind: bind.clone(),
            stars: shared.stars.clone(),
            count: shared.count,
        };
        Some(egui_wgpu::Callback::new_paint_callback(rect, paint).into())
    }
}

struct Paint {
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    stars: wgpu::Buffer,
    count: u32,
}

impl CallbackTrait for Paint {
    fn paint(&self, _info: egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, _resources: &CallbackResources) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.set_vertex_buffer(0, self.stars.slice(..));
        pass.draw(0..4, 0..self.count);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Against Skyfield 1.55: how far right, up and away these are, seen from above that place.
    #[test]
    fn the_stars_are_where_they_really_are() {
        const SIRIUS: &str = "Sirius";
        const CANOPUS: &str = "Canopus";
        const VEGA: &str = "Vega";
        let bright: Vec<Star> = unpack().into_iter().filter(|s| s.magnitude < 200).collect();
        let skies = [
            // 2026-12-27 18:00 UTC
            (
                1_798_394_400,
                41.86,
                -87.6,
                [
                    (SIRIUS, [-0.0493, 0.42342, 0.90458]),
                    (CANOPUS, [0.02637, -0.18865, 0.9817]),
                    (VEGA, [0.01129, -0.05313, -0.99852]),
                ],
            ),
            // 2030-06-01 03:30 UTC
            (
                1_906_515_000,
                -33.9,
                151.2,
                [
                    (SIRIUS, [0.13747, 0.28918, -0.94734]),
                    (CANOPUS, [0.02948, -0.3229, -0.94598]),
                    (VEGA, [-0.08313, 0.08815, 0.99263]),
                ],
            ),
        ];
        for (unix, lat, lon, stars) in skies {
            let axes = axes(UNIX_EPOCH + Duration::from_secs(unix), lat, lon);
            for (name, there) in stars {
                let near = |s: &Star| {
                    let s = s.toward.map(|v| f64::from(v) / 32_767.0);
                    let at = axes.map(|a| a[0] * s[0] + a[1] * s[1] + a[2] * s[2]);
                    at.iter().zip(there).all(|(a, b)| (a - b).abs() < 2e-4)
                };
                assert_eq!(bright.iter().filter(|s| near(s)).count(), 1, "{name}");
            }
        }
    }

    #[test]
    fn the_file_is_whole() {
        let stars = unpack();
        assert_eq!(stars.len(), 5070);
        for s in &stars {
            let [x, y, z] = s.toward.map(|v| f64::from(v) / 32_767.0);
            assert!((x.hypot(y).hypot(z) - 1.0).abs() < 1e-4 && (-1500..=6000).contains(&s.magnitude));
        }
        // Sirius: the brightest, and bluish.
        let first = stars.iter().min_by_key(|s| s.magnitude).unwrap();
        assert!(
            first.magnitude == -1450 && first.color[2] > first.color[0],
            "{} {:?}",
            first.magnitude,
            first.color
        );
    }
}
