// Live editor mesh-object shader. Reuses the terrain LiveUniform and height
// texture so objects line up with the raymarched terrain camera and are
// discarded where the terrain surface hides them. Line entry points draw the
// selection bounding box and axis gizmo on top.

struct Uniforms {
  pos: vec4<f32>,       // eye.xyz, tan(half fov)
  forward: vec4<f32>,   // xyz, aspect
  right: vec4<f32>,     // xyz, pixel width
  up: vec4<f32>,        // xyz, pixel height
  sun: vec4<f32>,       // xyz sun dir, exposure
  params: vec4<f32>,    // world size, height scale * exaggeration, sea level y, max y
  params2: vec4<f32>,   // exaggeration, shaded mode, show water, haze
  bg_top: vec4<f32>,
  bg_bottom: vec4<f32>,
  grid: vec4<f32>,      // width, height, has maps, open sea
  flags: vec4<f32>,
};

@group(0) @binding(0) var<uniform> U: Uniforms;
@group(0) @binding(1) var height_tex: texture_2d<f32>;

struct VsIn {
  @location(0) pos: vec3<f32>,
  @location(1) normal: vec3<f32>,
  @location(2) color: vec3<f32>,
};

struct VsOut {
  @builtin(position) clip: vec4<f32>,
  @location(0) world: vec3<f32>,
  @location(1) normal: vec3<f32>,
  @location(2) color: vec3<f32>,
};

fn project(p: vec3<f32>) -> vec4<f32> {
  let d = p - U.pos.xyz;
  let x = dot(d, U.right.xyz);
  let y = dot(d, U.up.xyz);
  let z = dot(d, U.forward.xyz);
  if (z <= 0.01) {
    return vec4<f32>(2.0, 2.0, 2.0, 1.0);
  }
  let tan_half = U.pos.w;
  let aspect = U.forward.w;
  // Clip w is view depth; NDC divides by w, so x and y are not pre-divided
  // by z here. NDC z is fixed at 0.5 because the live target has no depth.
  return vec4<f32>(x / (tan_half * aspect), y / tan_half, 0.5 * z, z);
}

@vertex
fn vs_object(in: VsIn) -> VsOut {
  var out: VsOut;
  out.clip = project(in.pos);
  out.world = in.pos;
  out.normal = in.normal;
  out.color = in.color;
  return out;
}

@vertex
fn vs_line(in: VsIn) -> VsOut {
  var out: VsOut;
  out.clip = project(in.pos);
  out.world = in.pos;
  out.normal = in.normal;
  out.color = in.color;
  return out;
}

fn lin(c: vec3<f32>) -> vec3<f32> {
  return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2));
}

fn aces(x: vec3<f32>) -> vec3<f32> {
  let a = 2.51;
  let b = 0.03;
  let c = 2.43;
  let d = 0.59;
  let e = 0.14;
  return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn dims() -> vec2<i32> {
  return vec2<i32>(i32(U.grid.x), i32(U.grid.y));
}

fn world_to_uv(xz: vec2<f32>) -> vec2<f32> {
  return xz / max(U.params.x, 1e-6) + vec2<f32>(0.5, 0.5);
}

fn bilinear_h(uv: vec2<f32>) -> f32 {
  let d = dims();
  let p = clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)) *
    vec2<f32>(f32(d.x - 1), f32(d.y - 1));
  let i0 = vec2<i32>(i32(floor(p.x)), i32(floor(p.y)));
  let f = fract(p);
  let ix1 = min(i0.x + 1, d.x - 1);
  let iy1 = min(i0.y + 1, d.y - 1);
  let h00 = textureLoad(height_tex, i0, 0).x;
  let h10 = textureLoad(height_tex, vec2<i32>(ix1, i0.y), 0).x;
  let h01 = textureLoad(height_tex, vec2<i32>(i0.x, iy1), 0).x;
  let h11 = textureLoad(height_tex, vec2<i32>(ix1, iy1), 0).x;
  return mix(mix(h00, h10, f.x), mix(h01, h11, f.x), f.y);
}

@fragment
fn fs_object(in: VsOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
  let uv = world_to_uv(in.world.xz);
  if (uv.x >= 0.0 && uv.x <= 1.0 && uv.y >= 0.0 && uv.y <= 1.0) {
    let terrain_y = bilinear_h(uv) * U.params.y;
    // Hidden behind the terrain surface.
    if (in.world.y < terrain_y - 0.05) {
      discard;
    }
  }
  let W = U.params.x;
  var n = normalize(in.normal);
  if (!front) {
    n = -n;
  }
  let L = normalize(U.sun.xyz);
  let albedo = lin(in.color);
  let diffuse = max(dot(n, L), 0.0);
  let sky = vec3<f32>(0.62, 0.72, 0.85);
  let ground = vec3<f32>(0.42, 0.36, 0.28);
  let ambient = mix(ground, sky, clamp(n.y * 0.5 + 0.5, 0.0, 1.0)) * 0.42;
  let to_eye = normalize(U.pos.xyz - in.world);
  let h = normalize(L + to_eye);
  let spec = pow(max(dot(n, h), 0.0), 48.0) * 0.10;
  var color = albedo * (ambient + diffuse * 1.15 + 0.06) + vec3<f32>(spec);

  let dist = length(U.pos.xyz - in.world);
  let haze = clamp(1.0 - exp(-(dist / max(W, 1.0)) * U.params2.w * 0.4), 0.0, 0.6);
  color = mix(color, vec3<f32>(0.42, 0.56, 0.68), haze);

  color = aces(color * U.sun.w);
  color = pow(clamp(color, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2));
  return vec4<f32>(color, 1.0);
}

@fragment
fn fs_line(in: VsOut) -> @location(0) vec4<f32> {
  // The colour is authored in sRGB; the live target is sRGB-encoded on write.
  return vec4<f32>(lin(in.color), 1.0);
}
