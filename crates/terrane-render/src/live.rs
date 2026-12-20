//! Reusable live terrain pipeline for the windowed editor.
//!
//! Unlike [`crate::render_heightfield`], which creates its own device and
//! renders to an offscreen texture, [`LiveTerrain`] takes an existing device
//! and draws the terrain shader into any render target (a window surface or an
//! offscreen preview texture). The editor uses it for the reduced-resolution
//! interactive preview and the progressive refine.

use crate::{
    base_colour, create_material_textures, normalize_maps, write_material_textures, MaterialMaps,
    RenderError, RenderMode, RenderObject, RenderOptions, Result,
};
use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use std::borrow::Cow;
use terrane_core::Heightfield;
use wgpu::util::DeviceExt;

const TERRAIN_SHADER: &str = include_str!("terrain.wgsl");
const OBJECT_SHADER: &str = include_str!("live_object.wgsl");

/// Colour of the selected object's bounding-box outline (sRGB).
pub const SELECTION_OUTLINE_COLOR: [f32; 3] = [0.35, 0.65, 1.0];
/// Gizmo X axis colour (sRGB red).
pub const GIZMO_X_COLOR: [f32; 3] = [1.0, 0.32, 0.29];
/// Gizmo Y axis colour (sRGB green).
pub const GIZMO_Y_COLOR: [f32; 3] = [0.25, 0.73, 0.31];
/// Gizmo Z axis colour (sRGB blue).
pub const GIZMO_Z_COLOR: [f32; 3] = [0.35, 0.65, 1.0];

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ObjVertex {
    pos: [f32; 3],
    normal: [f32; 3],
    color: [f32; 3],
}

/// One transform-gizmo axis segment. Colours are sRGB `0..=1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GizmoLine {
    /// Start point in centred render coordinates.
    pub a: [f32; 3],
    /// End point in centred render coordinates.
    pub b: [f32; 3],
    /// sRGB line colour.
    pub color: [f32; 3],
}

struct ObjectCache {
    objects: Vec<RenderObject>,
    selected: Option<String>,
    tri_buf: Option<wgpu::Buffer>,
    tri_count: u32,
    line_buf: Option<wgpu::Buffer>,
    line_count: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LiveUniform {
    pos: [f32; 4],
    forward: [f32; 4],
    right: [f32; 4],
    up: [f32; 4],
    sun: [f32; 4],
    params: [f32; 4],
    params2: [f32; 4],
    bg_top: [f32; 4],
    bg_bottom: [f32; 4],
    grid: [f32; 4],
    flags: [f32; 4],
}

/// A terrain shader pipeline bound to an existing wgpu device.
pub struct LiveTerrain {
    pipeline: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    uniform_buf: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    height_tex: wgpu::Texture,
    data_tex: wgpu::Texture,
    albedo_tex: wgpu::Texture,
    rough_tex: wgpu::Texture,
    normal_tex: wgpu::Texture,
    width: usize,
    height: usize,
    overlay_on: std::cell::Cell<bool>,
    material_flags: std::cell::Cell<u32>,
    obj_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    obj_cache: Option<ObjectCache>,
}

impl LiveTerrain {
    /// Create the pipeline and upload `hf` to GPU textures.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        hf: &Heightfield,
        target_format: wgpu::TextureFormat,
    ) -> Result<Self> {
        hf.validate()?;
        let (height_tex, data_tex) = create_textures(device, hf);
        write_textures(queue, &height_tex, &data_tex, hf);
        let (albedo_tex, rough_tex, normal_tex) =
            create_material_textures(device, queue, None, hf.width, hf.height);
        let uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("live terrain uniform"),
            contents: bytemuck::bytes_of(&zero_uniform()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("live terrain bind group layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let bind_group = make_bind_group(
            device,
            &bgl,
            &uniform_buf,
            &height_tex,
            &data_tex,
            &albedo_tex,
            &rough_tex,
            &normal_tex,
        );
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("live terrain shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(TERRAIN_SHADER)),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("live terrain pipeline layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("live terrain pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });
        let obj_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("live object shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(OBJECT_SHADER)),
        });
        let obj_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("live object pipeline layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let obj_vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<ObjVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 12,
                    shader_location: 1,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 24,
                    shader_location: 2,
                },
            ],
        };
        let obj_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("live object pipeline"),
            layout: Some(&obj_layout),
            vertex: wgpu::VertexState {
                module: &obj_shader,
                entry_point: "vs_object",
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[obj_vertex_layout.clone()],
            },
            fragment: Some(wgpu::FragmentState {
                module: &obj_shader,
                entry_point: "fs_object",
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });
        let line_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("live selection line pipeline"),
            layout: Some(&obj_layout),
            vertex: wgpu::VertexState {
                module: &obj_shader,
                entry_point: "vs_line",
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[obj_vertex_layout],
            },
            fragment: Some(wgpu::FragmentState {
                module: &obj_shader,
                entry_point: "fs_line",
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });
        Ok(LiveTerrain {
            pipeline,
            bgl,
            uniform_buf,
            bind_group,
            height_tex,
            data_tex,
            albedo_tex,
            rough_tex,
            normal_tex,
            width: hf.width,
            height: hf.height,
            overlay_on: std::cell::Cell::new(false),
            material_flags: std::cell::Cell::new(0),
            obj_pipeline,
            line_pipeline,
            obj_cache: None,
        })
    }

    fn ensure_object_cache(&mut self, device: &wgpu::Device, opts: &RenderOptions) {
        let unchanged = match &self.obj_cache {
            Some(c) => c.objects == opts.objects && c.selected == opts.selected_object,
            None => false,
        };
        if unchanged {
            return;
        }
        let mut tri_verts: Vec<ObjVertex> = Vec::new();
        for o in &opts.objects {
            for t in &o.triangles {
                let a = o.vertices[t[0] as usize];
                let b = o.vertices[t[1] as usize];
                let c = o.vertices[t[2] as usize];
                let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let w = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                let nx = u[1] * w[2] - u[2] * w[1];
                let ny = u[2] * w[0] - u[0] * w[2];
                let nz = u[0] * w[1] - u[1] * w[0];
                let len = (nx * nx + ny * ny + nz * nz).sqrt();
                let n = if len > 1e-12 {
                    [nx / len, ny / len, nz / len]
                } else {
                    [0.0, 1.0, 0.0]
                };
                for p in [a, b, c] {
                    tri_verts.push(ObjVertex {
                        pos: p,
                        normal: n,
                        color: o.color,
                    });
                }
            }
        }
        let mut line_verts: Vec<ObjVertex> = Vec::new();
        if let Some(selected) = &opts.selected_object {
            if let Some(o) = opts.objects.iter().find(|o| &o.name == selected) {
                for (a, b, color) in selection_segments(&o.vertices) {
                    line_verts.push(ObjVertex {
                        pos: a,
                        normal: [0.0; 3],
                        color,
                    });
                    line_verts.push(ObjVertex {
                        pos: b,
                        normal: [0.0; 3],
                        color,
                    });
                }
            }
        }
        let tri_count = tri_verts.len() as u32;
        let line_count = line_verts.len() as u32;
        let tri_buf = if tri_verts.is_empty() {
            None
        } else {
            Some(
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("live object vertices"),
                    contents: bytemuck::cast_slice(&tri_verts),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
            )
        };
        let line_buf = if line_verts.is_empty() {
            None
        } else {
            Some(
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("live selection lines"),
                    contents: bytemuck::cast_slice(&line_verts),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
            )
        };
        self.obj_cache = Some(ObjectCache {
            objects: opts.objects.clone(),
            selected: opts.selected_object.clone(),
            tri_buf,
            tri_count,
            line_buf,
            line_count,
        });
    }

    /// Upload new heightfield data. Recreates textures when the grid size
    /// changes.
    pub fn update(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        hf: &Heightfield,
    ) -> Result<()> {
        hf.validate()?;
        if hf.width != self.width || hf.height != self.height {
            let (height_tex, data_tex) = create_textures(device, hf);
            self.height_tex = height_tex;
            self.data_tex = data_tex;
            self.width = hf.width;
            self.height = hf.height;
            let (albedo_tex, rough_tex, normal_tex) =
                create_material_textures(device, queue, None, hf.width, hf.height);
            self.albedo_tex = albedo_tex;
            self.rough_tex = rough_tex;
            self.normal_tex = normal_tex;
            self.material_flags.set(0);
            self.bind_group = make_bind_group(
                device,
                &self.bgl,
                &self.uniform_buf,
                &self.height_tex,
                &self.data_tex,
                &self.albedo_tex,
                &self.rough_tex,
                &self.normal_tex,
            );
        }
        write_textures(queue, &self.height_tex, &self.data_tex, hf);
        self.overlay_on.set(false);
        Ok(())
    }

    /// Show or clear an editor colour overlay (mask or splat view).
    ///
    /// When `overlay` is `Some`, one linear RGB colour per cell is written to
    /// the data texture and the terrain shader uses it as albedo. When it is
    /// `None`, the erosion maps are restored.
    pub fn set_overlay(
        &self,
        queue: &wgpu::Queue,
        hf: &Heightfield,
        overlay: Option<&[[u8; 3]]>,
    ) -> Result<()> {
        match overlay {
            Some(cols) => {
                if cols.len() != hf.cells() {
                    return Err(RenderError::Invalid(format!(
                        "overlay has {} cells, expected {}",
                        cols.len(),
                        hf.cells()
                    )));
                }
                let mut data = Vec::with_capacity(cols.len() * 4);
                for c in cols {
                    let lin = |v: u8| (v as f32 / 255.0).powf(2.2);
                    data.extend_from_slice(&[lin(c[0]), lin(c[1]), lin(c[2]), 1.0]);
                }
                write_data_texture(queue, &self.data_tex, &data, hf.width, hf.height);
                self.overlay_on.set(true);
            }
            None => {
                if self.overlay_on.get() {
                    let map_data = normalize_maps(hf);
                    write_data_texture(queue, &self.data_tex, &map_data, hf.width, hf.height);
                    self.overlay_on.set(false);
                }
            }
        }
        Ok(())
    }

    /// Replace or clear the baked material channels (albedo, roughness,
    /// normal). The editor uses this for the Texture view and for colour-mode
    /// previews with baked albedo.
    ///
    /// The map grid must match the current heightfield grid; `None` restores
    /// the built-in palette materials.
    pub fn set_material(
        &mut self,
        queue: &wgpu::Queue,
        material: Option<&MaterialMaps>,
    ) -> Result<()> {
        if let Some(m) = material {
            m.validate()?;
            if m.width != self.width || m.height != self.height {
                return Err(RenderError::Invalid(format!(
                    "material maps are {}x{}, but the live terrain is {}x{}",
                    m.width, m.height, self.width, self.height
                )));
            }
        }
        let flags = material.map(|m| m.flags()).unwrap_or(0);
        write_material_textures(
            queue,
            &self.albedo_tex,
            &self.rough_tex,
            &self.normal_tex,
            material,
            self.width,
            self.height,
        );
        self.material_flags.set(flags);
        Ok(())
    }

    /// Draw the terrain into `target_view` at `width` x `height` pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        width: u32,
        height: u32,
        opts: &RenderOptions,
        hf: &Heightfield,
    ) {
        self.ensure_object_cache(device, opts);
        let uniform = build_uniform(
            hf,
            opts,
            width,
            height,
            self.overlay_on.get(),
            self.material_flags.get(),
        );
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&uniform));
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("live terrain pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.043,
                        g: 0.086,
                        b: 0.125,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.draw(0..3, 0..1);
        if let Some(cache) = &self.obj_cache {
            if opts.mode != RenderMode::Wireframe && cache.tri_count > 0 {
                if let Some(vb) = &cache.tri_buf {
                    pass.set_pipeline(&self.obj_pipeline);
                    pass.set_bind_group(0, &self.bind_group, &[]);
                    pass.set_vertex_buffer(0, vb.slice(..));
                    pass.draw(0..cache.tri_count, 0..1);
                }
            }
            if cache.line_count > 0 {
                if let Some(vb) = &cache.line_buf {
                    pass.set_pipeline(&self.line_pipeline);
                    pass.set_bind_group(0, &self.bind_group, &[]);
                    pass.set_vertex_buffer(0, vb.slice(..));
                    pass.draw(0..cache.line_count, 0..1);
                }
            }
        }
    }
}

/// Axis-aligned bounding box of a mesh in centred render coordinates.
pub fn bbox_min_max(vertices: &[[f32; 3]]) -> Option<([f32; 3], [f32; 3])> {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    let mut any = false;
    for v in vertices {
        if v.iter().any(|c| !c.is_finite()) {
            continue;
        }
        any = true;
        for i in 0..3 {
            min[i] = min[i].min(v[i]);
            max[i] = max[i].max(v[i]);
        }
    }
    if any {
        Some((min, max))
    } else {
        None
    }
}

fn corners(min: [f32; 3], max: [f32; 3]) -> [[f32; 3]; 8] {
    [
        [min[0], min[1], min[2]],
        [max[0], min[1], min[2]],
        [max[0], min[1], max[2]],
        [min[0], min[1], max[2]],
        [min[0], max[1], min[2]],
        [max[0], max[1], min[2]],
        [max[0], max[1], max[2]],
        [min[0], max[1], max[2]],
    ]
}

/// The 12 edges of a mesh's bounding box, as `(start, end)` pairs.
pub fn bbox_edges(vertices: &[[f32; 3]]) -> Vec<([f32; 3], [f32; 3])> {
    let Some((min, max)) = bbox_min_max(vertices) else {
        return Vec::new();
    };
    let c = corners(min, max);
    let pairs = [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    pairs.iter().map(|&(i, j)| (c[i], c[j])).collect()
}

/// Flat line-list vertices (24 points: 12 edges, two endpoints each) for a
/// selection bounding-box outline.
pub fn bbox_wireframe(vertices: &[[f32; 3]]) -> Vec<[f32; 3]> {
    bbox_edges(vertices)
        .into_iter()
        .flat_map(|(a, b)| [a, b])
        .collect()
}

/// Three axis gizmo segments at the bounding-box base centre: +X red, +Y
/// green and +Z blue. Each axis is 12% of the largest bbox extent (minimum
/// 0.5 m).
pub fn gizmo_lines(vertices: &[[f32; 3]]) -> Vec<GizmoLine> {
    let Some((min, max)) = bbox_min_max(vertices) else {
        return Vec::new();
    };
    let origin = [(min[0] + max[0]) * 0.5, min[1], (min[2] + max[2]) * 0.5];
    let max_extent = (max[0] - min[0]).max(max[1] - min[1]).max(max[2] - min[2]);
    let len = (max_extent * 0.12).max(0.5);
    vec![
        GizmoLine {
            a: origin,
            b: [origin[0] + len, origin[1], origin[2]],
            color: GIZMO_X_COLOR,
        },
        GizmoLine {
            a: origin,
            b: [origin[0], origin[1] + len, origin[2]],
            color: GIZMO_Y_COLOR,
        },
        GizmoLine {
            a: origin,
            b: [origin[0], origin[1], origin[2] + len],
            color: GIZMO_Z_COLOR,
        },
    ]
}

fn selection_segments(vertices: &[[f32; 3]]) -> Vec<([f32; 3], [f32; 3], [f32; 3])> {
    let mut out: Vec<([f32; 3], [f32; 3], [f32; 3])> = bbox_edges(vertices)
        .into_iter()
        .map(|(a, b)| (a, b, SELECTION_OUTLINE_COLOR))
        .collect();
    for g in gizmo_lines(vertices) {
        out.push((g.a, g.b, g.color));
    }
    out
}

fn zero_uniform() -> LiveUniform {
    LiveUniform {
        pos: [0.0; 4],
        forward: [0.0; 4],
        right: [0.0; 4],
        up: [0.0; 4],
        sun: [0.0; 4],
        params: [0.0; 4],
        params2: [0.0; 4],
        bg_top: [0.0; 4],
        bg_bottom: [0.0; 4],
        grid: [0.0; 4],
        flags: [0.0; 4],
    }
}

fn create_textures(device: &wgpu::Device, hf: &Heightfield) -> (wgpu::Texture, wgpu::Texture) {
    let size = wgpu::Extent3d {
        width: hf.width as u32,
        height: hf.height as u32,
        depth_or_array_layers: 1,
    };
    let height_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("live heightfield"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let data_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("live erosion maps"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    (height_tex, data_tex)
}

fn write_textures(
    queue: &wgpu::Queue,
    height_tex: &wgpu::Texture,
    data_tex: &wgpu::Texture,
    hf: &Heightfield,
) {
    let extent = wgpu::Extent3d {
        width: hf.width as u32,
        height: hf.height as u32,
        depth_or_array_layers: 1,
    };
    queue.write_texture(
        wgpu::ImageCopyTexture {
            texture: height_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytemuck::cast_slice(&hf.data),
        wgpu::ImageDataLayout {
            offset: 0,
            bytes_per_row: Some(hf.width as u32 * 4),
            rows_per_image: Some(hf.height as u32),
        },
        extent,
    );
    let map_data = normalize_maps(hf);
    queue.write_texture(
        wgpu::ImageCopyTexture {
            texture: data_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytemuck::cast_slice(&map_data),
        wgpu::ImageDataLayout {
            offset: 0,
            bytes_per_row: Some(hf.width as u32 * 16),
            rows_per_image: Some(hf.height as u32),
        },
        extent,
    );
}

fn write_data_texture(
    queue: &wgpu::Queue,
    data_tex: &wgpu::Texture,
    data: &[f32],
    width: usize,
    height: usize,
) {
    queue.write_texture(
        wgpu::ImageCopyTexture {
            texture: data_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytemuck::cast_slice(data),
        wgpu::ImageDataLayout {
            offset: 0,
            bytes_per_row: Some(width as u32 * 16),
            rows_per_image: Some(height as u32),
        },
        wgpu::Extent3d {
            width: width as u32,
            height: height as u32,
            depth_or_array_layers: 1,
        },
    );
}

#[allow(clippy::too_many_arguments)]
fn make_bind_group(
    device: &wgpu::Device,
    bgl: &wgpu::BindGroupLayout,
    uniform_buf: &wgpu::Buffer,
    height_tex: &wgpu::Texture,
    data_tex: &wgpu::Texture,
    albedo_tex: &wgpu::Texture,
    rough_tex: &wgpu::Texture,
    normal_tex: &wgpu::Texture,
) -> wgpu::BindGroup {
    let height_view = height_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let data_view = data_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let albedo_view = albedo_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let rough_view = rough_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let normal_view = normal_tex.create_view(&wgpu::TextureViewDescriptor::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("live terrain bind group"),
        layout: bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&height_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&data_view),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(&albedo_view),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::TextureView(&rough_view),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::TextureView(&normal_view),
            },
        ],
    })
}

fn build_uniform(
    hf: &Heightfield,
    opts: &RenderOptions,
    width: u32,
    height: u32,
    overlay_mode: bool,
    material_flags: u32,
) -> LiveUniform {
    let (min_h, max_h) = hf.min_max();
    let exag = opts.exaggeration;
    let height_scale_eff = hf.meta.height_scale_m * exag;
    let sea_norm = hf.meta.sea_level();
    let sea_y = sea_norm * height_scale_eff;
    let max_y =
        (max_h.max(if opts.show_water { sea_norm } else { min_h })).max(0.05) * height_scale_eff;
    let world = hf.meta.world_size_m;

    let mut border_cells = 0usize;
    let mut border_under = 0usize;
    for x in 0..hf.width {
        for y in [0, hf.height - 1] {
            border_cells += 1;
            if hf.get(x, y) <= sea_norm + 0.01 {
                border_under += 1;
            }
        }
    }
    for y in 1..hf.height.saturating_sub(1) {
        for x in [0, hf.width - 1] {
            border_cells += 1;
            if hf.get(x, y) <= sea_norm + 0.01 {
                border_under += 1;
            }
        }
    }
    let open_sea = opts.show_water
        && sea_norm > 0.01
        && border_cells > 0
        && (border_under as f32 / border_cells as f32) > 0.75;

    let tx = (opts.target_x - 0.5) * world;
    let tz = (opts.target_z - 0.5) * world;
    let target_y = match opts.target_height {
        Some(h) => h * height_scale_eff,
        None => 0.38 * max_h.max(0.1) * height_scale_eff,
    };
    let target = Vec3::new(tx, target_y, tz);
    let az = opts.azimuth.to_radians();
    let el = opts.elevation.to_radians();
    let dist = world * 1.3 / opts.zoom;
    let eye = target + Vec3::new(az.sin() * el.cos(), el.sin(), -az.cos() * el.cos()) * dist;
    let forward = (target - eye).normalize();
    let right = forward.cross(Vec3::Y).normalize();
    let up = right.cross(forward).normalize();
    let tan_half = (opts.fov_deg.to_radians() * 0.5).tan();
    let aspect = width as f32 / height.max(1) as f32;

    let sun_az = opts.sun_azimuth.to_radians();
    let sun_alt = opts.sun_altitude.to_radians();
    let sun_dir = Vec3::new(
        sun_alt.cos() * sun_az.sin(),
        sun_alt.sin(),
        -sun_alt.cos() * sun_az.cos(),
    )
    .normalize();

    LiveUniform {
        pos: [eye.x, eye.y, eye.z, tan_half],
        forward: [forward.x, forward.y, forward.z, aspect],
        right: [right.x, right.y, right.z, width as f32],
        up: [up.x, up.y, up.z, height as f32],
        sun: [sun_dir.x, sun_dir.y, sun_dir.z, opts.exposure],
        params: [world, height_scale_eff, sea_y, max_y],
        params2: [
            exag,
            if opts.mode == RenderMode::Shaded {
                1.0
            } else {
                0.0
            },
            if opts.show_water { 1.0 } else { 0.0 },
            opts.haze,
        ],
        bg_top: base_colour([0x0C, 0x1E, 0x2E]),
        bg_bottom: base_colour([0x5D, 0x83, 0x96]),
        grid: [
            hf.width as f32,
            hf.height as f32,
            if hf.maps.is_empty() { 0.0 } else { 1.0 },
            if open_sea { 1.0 } else { 0.0 },
        ],
        flags: [
            if overlay_mode { 1.0 } else { 0.0 },
            material_flags as f32,
            0.0,
            0.0,
        ],
    }
}

/// Helper for the editor: validate that a render mode is supported live.
pub fn check_live_mode(mode: RenderMode) -> Result<()> {
    if mode == RenderMode::Wireframe {
        return Err(RenderError::Invalid(
            "the live editor preview supports colour and shaded modes".to_string(),
        ));
    }
    Ok(())
}
