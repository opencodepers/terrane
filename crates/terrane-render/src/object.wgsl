// Terrane mesh object shader: flat-shaded triangles lit by the terrain sun,
// tone mapped to match the terrain pass.

struct Uniforms {
  view_proj: mat4x4<f32>,
  eye: vec4<f32>,   // xyz eye, w world size
  sun: vec4<f32>,   // xyz sun direction, w exposure
  misc: vec4<f32>,  // x haze, y unused, z unused, w unused
};

@group(0) @binding(0) var<uniform> U: Uniforms;

struct VsIn {
  @location(0) pos: vec3<f32>,
  @location(1) normal: vec3<f32>,
  @location(2) color: vec3<f32>,
};

struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) world: vec3<f32>,
  @location(1) normal: vec3<f32>,
  @location(2) color: vec3<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
  var out: VsOut;
  out.pos = U.view_proj * vec4<f32>(in.pos, 1.0);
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

@fragment
fn fs_main(in: VsOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
  let W = U.eye.w;
  var n = normalize(in.normal);
  if (!front) {
    n = -n;
  }
  let L = normalize(U.sun.xyz);
  let albedo = lin(in.color);
  let diffuse = max(dot(n, L), 0.0);
  // Sky fill from above, warm ground bounce from below.
  let sky = vec3<f32>(0.62, 0.72, 0.85);
  let ground = vec3<f32>(0.42, 0.36, 0.28);
  let ambient = mix(ground, sky, clamp(n.y * 0.5 + 0.5, 0.0, 1.0)) * 0.42;
  let to_eye = normalize(U.eye.xyz - in.world);
  let h = normalize(L + to_eye);
  let spec = pow(max(dot(n, h), 0.0), 48.0) * 0.10;
  var color = albedo * (ambient + diffuse * 1.15 + 0.06) + vec3<f32>(spec);

  // Distance haze toward a light sky tone, like the terrain pass.
  let dist = length(U.eye.xyz - in.world);
  let haze = clamp(1.0 - exp(-(dist / max(W, 1.0)) * U.misc.x * 0.4), 0.0, 0.6);
  color = mix(color, vec3<f32>(0.42, 0.56, 0.68), haze);

  color = aces(color * U.sun.w);
  color = pow(clamp(color, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2));
  return vec4<f32>(color, 1.0);
}
