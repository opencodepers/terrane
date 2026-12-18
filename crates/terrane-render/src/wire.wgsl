// Terrane wireframe shader: depth-tested mesh lines coloured by elevation.

struct Uniforms {
  view_proj: mat4x4<f32>,
  eye: vec4<f32>,
  params: vec4<f32>,      // world size, haze, width, height
  color_low: vec4<f32>,
  color_high: vec4<f32>,
  color_bg: vec4<f32>,
};

@group(0) @binding(0) var<uniform> U: Uniforms;

struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) height: f32,
  @location(1) world_pos: vec3<f32>,
};

@vertex
fn vs_main(
  @location(0) pos: vec3<f32>,
  @location(1) height: f32
) -> VsOut {
  var out: VsOut;
  out.pos = U.view_proj * vec4<f32>(pos, 1.0);
  out.height = clamp(height, 0.0, 1.0);
  out.world_pos = pos;
  return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
  let t = pow(clamp(in.height, 0.0, 1.0), 0.75);
  var c = mix(U.color_low.rgb, U.color_high.rgb, t);
  let d = length(in.world_pos - U.eye.xyz) / max(U.params.x, 1.0);
  let fade = exp(-d * U.params.y * 0.55);
  c = mix(U.color_bg.rgb * 1.6, c * 1.55, clamp(fade + 0.25, 0.0, 1.0));
  let out_c = pow(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2));
  return vec4<f32>(out_c, 1.0);
}
