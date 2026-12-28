//! Immediate-mode 2D renderer for the editor UI (panels, text, Octicons,
//! Spectrum 2 rounded surfaces, graph and the viewport image). One instanced
//! quad pipeline draws everything. Colours come from `theme` (generated S2
//! tokens).

use crate::font;
use crate::icons;
use bytemuck::{Pod, Zeroable};
use std::borrow::Cow;

const UI_SHADER: &str = r#"
struct Uniforms {
  screen: vec4<f32>,
};
@group(0) @binding(0) var<uniform> U: Uniforms;
@group(0) @binding(1) var font_tex: texture_2d<f32>;
@group(0) @binding(2) var scene_tex: texture_2d<f32>;
@group(0) @binding(3) var samp_nearest: sampler;
@group(0) @binding(4) var samp_linear: sampler;
@group(0) @binding(5) var icon_tex: texture_2d<f32>;
@group(0) @binding(6) var thumb_tex: texture_2d<f32>;

struct Instance {
  @location(0) p0: vec2<f32>,
  @location(1) p1: vec2<f32>,
  @location(2) p2: vec2<f32>,
  @location(3) uv: vec4<f32>,
  @location(4) color: vec4<f32>,
  @location(5) mode: f32,
};

struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) color: vec4<f32>,
  @location(2) mode: f32,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, inst: Instance) -> VsOut {
  var corners = array<vec2<f32>, 6>(
    vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
    vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0)
  );
  let c = corners[vi];
  let px = inst.p0 + c.x * (inst.p1 - inst.p0) + c.y * (inst.p2 - inst.p0);
  var out: VsOut;
  out.pos = vec4<f32>(px.x / U.screen.x * 2.0 - 1.0, 1.0 - px.y / U.screen.y * 2.0, 0.0, 1.0);
  out.uv = vec2<f32>(mix(inst.uv.x, inst.uv.z, c.x), mix(inst.uv.y, inst.uv.w, c.y));
  out.color = inst.color;
  out.mode = inst.mode;
  return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
  let fa = textureSample(font_tex, samp_nearest, in.uv).r;
  let sc = textureSample(scene_tex, samp_linear, in.uv).rgb;
  if (in.mode < 0.5) {
    return in.color;
  }
  if (in.mode < 1.5) {
    return vec4<f32>(in.color.rgb, in.color.a * fa);
  }
  if (in.mode < 2.5) {
    return vec4<f32>(sc, 1.0);
  }
  if (in.mode < 3.5) {
    let th = textureSample(thumb_tex, samp_linear, in.uv).rgb;
    return vec4<f32>(th, 1.0);
  }
  let ia = textureSample(icon_tex, samp_linear, in.uv).r;
  return vec4<f32>(in.color.rgb, in.color.a * ia);
}
"#;

/// Convert an sRGB byte colour to linear floats for an sRGB target.
pub fn col(c: [u8; 3]) -> [f32; 4] {
    let l = |v: u8| (v as f32 / 255.0).powf(2.2);
    [l(c[0]), l(c[1]), l(c[2]), 1.0]
}

/// Convert an sRGB byte colour with alpha (`[r, g, b, a]`) to linear floats.
pub fn col4(c: [u8; 4]) -> [f32; 4] {
    let l = |v: u8| (v as f32 / 255.0).powf(2.2);
    [l(c[0]), l(c[1]), l(c[2]), c[3] as f32 / 255.0]
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    p0: [f32; 2],
    p1: [f32; 2],
    p2: [f32; 2],
    uv: [f32; 4],
    color: [f32; 4],
    mode: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ScreenUniform {
    screen: [f32; 4],
}

/// 2D UI renderer bound to a wgpu device and target format.
pub struct UiRenderer {
    pipeline: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    uniform_buf: wgpu::Buffer,
    font_tex: wgpu::Texture,
    icon_tex: wgpu::Texture,
    thumb_tex: wgpu::Texture,
    thumb_view: wgpu::TextureView,
    scene_tex: wgpu::Texture,
    scene_view: wgpu::TextureView,
    scene_size: (u32, u32),
    bind_group: wgpu::BindGroup,
    sampler_nearest: wgpu::Sampler,
    sampler_linear: wgpu::Sampler,
    instance_buf: wgpu::Buffer,
    capacity: usize,
    instances: Vec<Instance>,
    screen: [f32; 2],
    clear: [f32; 4],
}

impl UiRenderer {
    /// Create the UI pipeline, text and icon atlases and a 2x2 placeholder
    /// scene texture.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target_format: wgpu::TextureFormat,
    ) -> Self {
        let text_atlas = font::atlas();
        let font_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ui font atlas"),
            size: wgpu::Extent3d {
                width: text_atlas.width,
                height: text_atlas.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &font_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &text_atlas.pixels,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(text_atlas.width),
                rows_per_image: Some(text_atlas.height),
            },
            wgpu::Extent3d {
                width: text_atlas.width,
                height: text_atlas.height,
                depth_or_array_layers: 1,
            },
        );
        let icon_atlas = icons::atlas();
        let icon_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ui icon atlas"),
            size: wgpu::Extent3d {
                width: icon_atlas.width,
                height: icon_atlas.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &icon_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &icon_atlas.pixels,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(icon_atlas.width),
                rows_per_image: Some(icon_atlas.height),
            },
            wgpu::Extent3d {
                width: icon_atlas.width,
                height: icon_atlas.height,
                depth_or_array_layers: 1,
            },
        );
        let scene_tex = create_scene_texture(device, 2, 2);
        let scene_view = scene_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let thumb_tex = create_thumb_texture(device);
        let thumb_view = thumb_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ui screen uniform"),
            size: std::mem::size_of::<ScreenUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler_nearest = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ui nearest"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let sampler_linear = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ui linear"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ui bind group layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture_entry(1),
                texture_entry(2),
                sampler_entry(3),
                sampler_entry(4),
                texture_entry(5),
                texture_entry(6),
            ],
        });
        let bind_group = make_bind_group(
            device,
            &bgl,
            &uniform_buf,
            &font_tex,
            &scene_view,
            &sampler_nearest,
            &sampler_linear,
            &icon_tex,
            &thumb_view,
        );
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ui shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(UI_SHADER)),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ui pipeline layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ui pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Instance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &[
                        wgpu::VertexAttribute {
                            offset: 0,
                            shader_location: 0,
                            format: wgpu::VertexFormat::Float32x2,
                        },
                        wgpu::VertexAttribute {
                            offset: 8,
                            shader_location: 1,
                            format: wgpu::VertexFormat::Float32x2,
                        },
                        wgpu::VertexAttribute {
                            offset: 16,
                            shader_location: 2,
                            format: wgpu::VertexFormat::Float32x2,
                        },
                        wgpu::VertexAttribute {
                            offset: 24,
                            shader_location: 3,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                        wgpu::VertexAttribute {
                            offset: 40,
                            shader_location: 4,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                        wgpu::VertexAttribute {
                            offset: 56,
                            shader_location: 5,
                            format: wgpu::VertexFormat::Float32,
                        },
                    ],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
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
        let capacity = 8192usize;
        let instance_buf = create_instance_buf(device, capacity);
        UiRenderer {
            pipeline,
            bgl,
            uniform_buf,
            font_tex,
            icon_tex,
            thumb_tex,
            thumb_view,
            scene_tex,
            scene_view,
            scene_size: (2, 2),
            bind_group,
            sampler_nearest,
            sampler_linear,
            instance_buf,
            capacity,
            instances: Vec::with_capacity(capacity),
            screen: [1.0, 1.0],
            clear: [0.0, 0.0, 0.0, 1.0],
        }
    }

    /// Make sure the scene texture has the requested size and return its view
    /// for the terrain pass.
    pub fn ensure_scene(
        &mut self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
    ) -> &wgpu::TextureView {
        let width = width.max(16);
        let height = height.max(16);
        if self.scene_size != (width, height) {
            self.scene_tex = create_scene_texture(device, width, height);
            self.scene_view = self
                .scene_tex
                .create_view(&wgpu::TextureViewDescriptor::default());
            self.scene_size = (width, height);
            self.bind_group = make_bind_group(
                device,
                &self.bgl,
                &self.uniform_buf,
                &self.font_tex,
                &self.scene_view,
                &self.sampler_nearest,
                &self.sampler_linear,
                &self.icon_tex,
                &self.thumb_view,
            );
        }
        &self.scene_view
    }

    /// Start a new frame at `width` x `height` physical pixels.
    pub fn begin_frame(&mut self, width: f32, height: f32) {
        self.screen = [width.max(1.0), height.max(1.0)];
        self.instances.clear();
    }

    /// Set the clear colour of the UI pass.
    pub fn set_clear(&mut self, color: [f32; 4]) {
        self.clear = color;
    }

    /// Push a solid axis-aligned rectangle.
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        self.instances.push(Instance {
            p0: [x, y],
            p1: [x + w, y],
            p2: [x, y + h],
            uv: [0.0, 0.0, 1.0, 1.0],
            color,
            mode: 0.0,
        });
    }

    /// Push a rectangle outline of `t` pixels.
    pub fn rect_outline(&mut self, x: f32, y: f32, w: f32, h: f32, t: f32, color: [f32; 4]) {
        self.rect(x, y, w, t, color);
        self.rect(x, y + h - t, w, t, color);
        self.rect(x, y + t, t, h - 2.0 * t, color);
        self.rect(x + w - t, y + t, t, h - 2.0 * t, color);
    }

    /// Push a filled rounded rectangle (S2 medium radius, 8px).
    pub fn rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, color: [f32; 4]) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let r = r.max(0.0).min(w * 0.5).min(h * 0.5);
        if r < 0.75 {
            self.rect(x, y, w, h, color);
            return;
        }
        self.rect(x + r, y, w - 2.0 * r, h, color);
        self.rect(x, y + r, r, h - 2.0 * r, color);
        self.rect(x + w - r, y + r, r, h - 2.0 * r, color);
        self.disc(x + r, y + r, r, color);
        self.disc(x + w - r, y + r, r, color);
        self.disc(x + r, y + h - r, r, color);
        self.disc(x + w - r, y + h - r, r, color);
    }

    /// Push a rounded rectangle border of thickness `t`.
    #[allow(clippy::too_many_arguments)]
    pub fn rounded_rect_outline(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        t: f32,
        color: [f32; 4],
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let r = r.max(0.0).min(w * 0.5).min(h * 0.5);
        if r < 0.75 {
            self.rect_outline(x, y, w, h, t, color);
            return;
        }
        self.rect(x + r, y, w - 2.0 * r, t, color);
        self.rect(x + r, y + h - t, w - 2.0 * r, t, color);
        self.rect(x, y + r, t, h - 2.0 * r, color);
        self.rect(x + w - t, y + r, t, h - 2.0 * r, color);
        let cc = r - t * 0.5;
        let segs = ((r * 1.2).ceil() as usize).clamp(4, 12);
        let corners = [
            (x + r, y + r, std::f32::consts::PI),
            (x + w - r, y + r, std::f32::consts::PI * 1.5),
            (x + w - r, y + h - r, 0.0),
            (x + r, y + h - r, std::f32::consts::FRAC_PI_2),
        ];
        for (cx, cy, start) in corners {
            let mut prev = (cx + cc * start.cos(), cy + cc * start.sin());
            for i in 1..=segs {
                let a = start + std::f32::consts::FRAC_PI_2 * i as f32 / segs as f32;
                let p = (cx + cc * a.cos(), cy + cc * a.sin());
                self.line(prev.0, prev.1, p.0, p.1, t, color);
                prev = p;
            }
        }
    }

    /// Push a filled rotated/axis-aligned quad.
    fn quad(
        &mut self,
        p0: [f32; 2],
        p1: [f32; 2],
        p2: [f32; 2],
        uv: [f32; 4],
        color: [f32; 4],
        mode: f32,
    ) {
        self.instances.push(Instance {
            p0,
            p1,
            p2,
            uv,
            color,
            mode,
        });
    }

    /// Upload a full 512x512 RGBA8 thumbnail/map atlas into the secondary UI
    /// texture (used for material weight thumbnails and the map viewer).
    pub fn update_thumb(&mut self, queue: &wgpu::Queue, data: &[u8]) {
        if data.len() != 512 * 512 * 4 {
            return;
        }
        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &self.thumb_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(512 * 4),
                rows_per_image: Some(512),
            },
            wgpu::Extent3d {
                width: 512,
                height: 512,
                depth_or_array_layers: 1,
            },
        );
    }

    /// Draw a textured rectangle from the thumbnail atlas using UV coordinates
    /// (`u0, v0` top-left to `u1, v1` bottom-right).
    #[allow(clippy::too_many_arguments)]
    pub fn thumb_quad(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        u0: f32,
        v0: f32,
        u1: f32,
        v1: f32,
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        self.quad(
            [x, y],
            [x + w, y],
            [x, y + h],
            [u0, v0, u1, v1],
            [1.0, 1.0, 1.0, 1.0],
            3.0,
        );
    }

    /// Draw the viewport image into a rectangle.
    pub fn image(&mut self, x: f32, y: f32, w: f32, h: f32) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        self.quad(
            [x, y],
            [x + w, y],
            [x, y + h],
            [0.0, 0.0, 1.0, 1.0],
            [1.0, 1.0, 1.0, 1.0],
            2.0,
        );
    }

    /// Draw one line segment with a given thickness.
    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, thickness: f32, color: [f32; 4]) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-4 {
            return;
        }
        let nx = -dy / len * thickness * 0.5;
        let ny = dx / len * thickness * 0.5;
        self.quad(
            [x0 + nx, y0 + ny],
            [x1 + nx, y1 + ny],
            [x0 - nx, y0 - ny],
            [0.0, 0.0, 1.0, 1.0],
            color,
            0.0,
        );
    }

    /// Draw a circle outline.
    pub fn circle_outline(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        thickness: f32,
        color: [f32; 4],
        segments: usize,
    ) {
        let mut prev = (cx + radius, cy);
        for i in 1..=segments {
            let a = i as f32 / segments as f32 * std::f32::consts::TAU;
            let p = (cx + radius * a.cos(), cy + radius * a.sin());
            self.line(prev.0, prev.1, p.0, p.1, thickness, color);
            prev = p;
        }
    }

    /// Draw a filled circle using horizontal spans (for port dots and corners).
    pub fn disc(&mut self, cx: f32, cy: f32, radius: f32, color: [f32; 4]) {
        let steps = ((radius * 2.0).ceil() as usize).clamp(4, 24);
        let mut y = cy - radius;
        let step = (radius * 2.0) / steps as f32;
        for _ in 0..steps {
            let yy = y + step * 0.5;
            let dy = yy - cy;
            let half = (radius * radius - dy * dy).max(0.0).sqrt();
            self.rect(cx - half, y, half * 2.0, step, color);
            y += step;
        }
    }

    /// Draw a real Octicon from the icon atlas at `size` px (top-left at x, y).
    pub fn icon(&mut self, name: &str, x: f32, y: f32, size: f32, color: [f32; 4]) {
        if let Some(uv) = icons::atlas().uv(name) {
            self.quad([x, y], [x + size, y], [x, y + size], uv, color, 4.0);
        }
    }

    /// Draw an Octicon centred on `(cx, cy)`.
    pub fn icon_centered(&mut self, name: &str, cx: f32, cy: f32, size: f32, color: [f32; 4]) {
        self.icon(name, cx - size * 0.5, cy - size * 0.5, size, color);
    }

    /// Draw text at `(x, y)` (top-left of the line box) at `size` px and
    /// Primer `weight`. Returns the advance width in pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn text_px(
        &mut self,
        x: f32,
        y: f32,
        text: &str,
        size: f32,
        weight: u8,
        color: [f32; 4],
    ) -> f32 {
        let atlas = font::atlas();
        let key = font::size_key(size);
        let top = y.round();
        let mut pen = x.round();
        for ch in text.chars() {
            let Some(g) = atlas.glyph(weight, key, ch) else {
                pen += size * 0.3;
                continue;
            };
            if ch != ' ' && g.w > 0.0 && g.h > 0.0 {
                let gx = (pen + g.x).round();
                let gy = (top + g.y).round();
                self.quad([gx, gy], [gx + g.w, gy], [gx, gy + g.h], g.uv, color, 1.0);
            }
            pen += g.advance;
        }
        pen - x.round()
    }

    /// Width of `text` at `size` px and `weight`.
    pub fn text_width_px(&self, text: &str, size: f32, weight: u8) -> f32 {
        font::text_width_px(text, size, weight)
    }

    /// Draw text vertically centred in `(x, y, w, h)` and return its width.
    #[allow(clippy::too_many_arguments)]
    pub fn text_in(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        text: &str,
        size: f32,
        weight: u8,
        color: [f32; 4],
    ) -> f32 {
        let atlas = font::atlas();
        let key = font::size_key(size);
        let (_, line_h) = atlas.line_metrics(weight, key);
        let ty = y + (h - line_h).max(0.0) * 0.5;
        let tw = font::text_width_px(text, size, weight);
        let tx = x + (w - tw).max(0.0) * 0.5;
        self.text_px(tx, ty, text, size, weight, color);
        tw
    }

    /// Draw left-aligned text vertically centred in a box.
    #[allow(clippy::too_many_arguments)]
    pub fn text_left_in(
        &mut self,
        x: f32,
        y: f32,
        h: f32,
        text: &str,
        size: f32,
        weight: u8,
        color: [f32; 4],
    ) -> f32 {
        let atlas = font::atlas();
        let key = font::size_key(size);
        let (_, line_h) = atlas.line_metrics(weight, key);
        self.text_px(
            x,
            y + (h - line_h).max(0.0) * 0.5,
            text,
            size,
            weight,
            color,
        )
    }

    /// Draw right-aligned text at `right`, vertically centred in a box of
    /// height `h` starting at `y`.
    #[allow(clippy::too_many_arguments)]
    pub fn text_right_in(
        &mut self,
        right: f32,
        y: f32,
        h: f32,
        text: &str,
        size: f32,
        weight: u8,
        color: [f32; 4],
    ) -> f32 {
        let tw = font::text_width_px(text, size, weight);
        let atlas = font::atlas();
        let key = font::size_key(size);
        let (_, line_h) = atlas.line_metrics(weight, key);
        self.text_px(
            right - tw,
            y + (h - line_h).max(0.0) * 0.5,
            text,
            size,
            weight,
            color,
        );
        tw
    }

    /// Draw text clipped to `max_w` pixels, ending with an ellipsis.
    #[allow(clippy::too_many_arguments)]
    pub fn text_px_clipped(
        &mut self,
        x: f32,
        y: f32,
        max_w: f32,
        text: &str,
        size: f32,
        weight: u8,
        color: [f32; 4],
    ) -> f32 {
        if max_w <= 0.0 {
            return 0.0;
        }
        let full = font::text_width_px(text, size, weight);
        if full <= max_w {
            return self.text_px(x, y, text, size, weight, color);
        }
        let ell = font::text_width_px("...", size, weight);
        if ell >= max_w {
            return 0.0;
        }
        let mut out = String::new();
        let mut w = 0.0f32;
        for ch in text.chars() {
            let cw = font::text_width_px(&ch.to_string(), size, weight);
            if w + cw + ell > max_w {
                break;
            }
            out.push(ch);
            w += cw;
        }
        out.push_str("...");
        self.text_px(x, y, &out, size, weight, color)
    }

    /// Clipped text vertically centred in a box starting at `(x, y)`.
    #[allow(clippy::too_many_arguments)]
    pub fn text_left_clipped_in(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        text: &str,
        size: f32,
        weight: u8,
        color: [f32; 4],
    ) -> f32 {
        let atlas = font::atlas();
        let key = font::size_key(size);
        let (_, line_h) = atlas.line_metrics(weight, key);
        self.text_px_clipped(
            x,
            y + (h - line_h).max(0.0) * 0.5,
            w,
            text,
            size,
            weight,
            color,
        )
    }

    /// Submit the UI pass into `target_view`.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
    ) {
        let uniform = ScreenUniform {
            screen: [self.screen[0], self.screen[1], 0.0, 0.0],
        };
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&uniform));
        while self.instances.len() > self.capacity {
            self.capacity *= 2;
            self.instance_buf = create_instance_buf(device, self.capacity);
        }
        if !self.instances.is_empty() {
            queue.write_buffer(&self.instance_buf, 0, bytemuck::cast_slice(&self.instances));
        }
        let clear = self.clear;
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ui pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: clear[0] as f64,
                        g: clear[1] as f64,
                        b: clear[2] as f64,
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
        pass.set_vertex_buffer(0, self.instance_buf.slice(..));
        if !self.instances.is_empty() {
            pass.draw(0..6, 0..self.instances.len() as u32);
        }
    }
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

fn create_scene_texture(device: &wgpu::Device, width: u32, height: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ui scene preview"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

fn create_thumb_texture(device: &wgpu::Device) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ui thumbnail atlas"),
        size: wgpu::Extent3d {
            width: 512,
            height: 512,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

fn create_instance_buf(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ui instances"),
        size: (capacity.max(1) * std::mem::size_of::<Instance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

#[allow(clippy::too_many_arguments)]
fn make_bind_group(
    device: &wgpu::Device,
    bgl: &wgpu::BindGroupLayout,
    uniform_buf: &wgpu::Buffer,
    font_tex: &wgpu::Texture,
    scene_view: &wgpu::TextureView,
    sampler_nearest: &wgpu::Sampler,
    sampler_linear: &wgpu::Sampler,
    icon_tex: &wgpu::Texture,
    thumb_view: &wgpu::TextureView,
) -> wgpu::BindGroup {
    let font_view = font_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let icon_view = icon_tex.create_view(&wgpu::TextureViewDescriptor::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("ui bind group"),
        layout: bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&font_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(scene_view),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::Sampler(sampler_nearest),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::Sampler(sampler_linear),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::TextureView(&icon_view),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: wgpu::BindingResource::TextureView(thumb_view),
            },
        ],
    })
}
