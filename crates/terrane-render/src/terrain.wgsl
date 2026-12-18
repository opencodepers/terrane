// Terrane terrain shader: heightfield raymarch, soft sun shadows,
// horizon-based ambient occlusion and Meridian palette materials.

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
  flags: vec4<f32>,     // x: overlay colour mode, y: material channel bits, z: near plane, w: far plane
};

@group(0) @binding(0) var<uniform> U: Uniforms;
@group(0) @binding(1) var height_tex: texture_2d<f32>;
@group(0) @binding(2) var data_tex: texture_2d<f32>;
@group(0) @binding(3) var albedo_tex: texture_2d<f32>;
@group(0) @binding(4) var rough_tex: texture_2d<f32>;
@group(0) @binding(5) var normal_tex: texture_2d<f32>;

struct VsOut {
  @builtin(position) pos: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
  var positions = array<vec2<f32>, 3>(
    vec2<f32>(-1.0, -1.0),
    vec2<f32>(3.0, -1.0),
    vec2<f32>(-1.0, 3.0)
  );
  var out: VsOut;
  out.pos = vec4<f32>(positions[vid], 0.0, 1.0);
  return out;
}

fn lin(c: vec3<f32>) -> vec3<f32> {
  return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2));
}

fn dims() -> vec2<i32> {
  return vec2<i32>(i32(U.grid.x), i32(U.grid.y));
}

fn world_to_uv(xz: vec2<f32>) -> vec2<f32> {
  return xz / U.params.x + vec2<f32>(0.5, 0.5);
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

fn bilinear_data(uv: vec2<f32>) -> vec4<f32> {
  let d = dims();
  let p = clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)) *
    vec2<f32>(f32(d.x - 1), f32(d.y - 1));
  let i0 = vec2<i32>(i32(floor(p.x)), i32(floor(p.y)));
  let f = fract(p);
  let ix1 = min(i0.x + 1, d.x - 1);
  let iy1 = min(i0.y + 1, d.y - 1);
  let d00 = textureLoad(data_tex, i0, 0);
  let d10 = textureLoad(data_tex, vec2<i32>(ix1, i0.y), 0);
  let d01 = textureLoad(data_tex, vec2<i32>(i0.x, iy1), 0);
  let d11 = textureLoad(data_tex, vec2<i32>(ix1, iy1), 0);
  return mix(mix(d00, d10, f.x), mix(d01, d11, f.x), f.y);
}

fn mat_coords(uv: vec2<f32>) -> vec2<f32> {
  let d = dims();
  return clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)) *
    vec2<f32>(f32(d.x - 1), f32(d.y - 1));
}

fn sample_mat_albedo(uv: vec2<f32>) -> vec3<f32> {
  let d = dims();
  let p = mat_coords(uv);
  let i0 = vec2<i32>(i32(floor(p.x)), i32(floor(p.y)));
  let f = fract(p);
  let ix1 = min(i0.x + 1, d.x - 1);
  let iy1 = min(i0.y + 1, d.y - 1);
  let a = textureLoad(albedo_tex, i0, 0);
  let b = textureLoad(albedo_tex, vec2<i32>(ix1, i0.y), 0);
  let c = textureLoad(albedo_tex, vec2<i32>(i0.x, iy1), 0);
  let e = textureLoad(albedo_tex, vec2<i32>(ix1, iy1), 0);
  return mix(mix(a, b, f.x), mix(c, e, f.x), f.y).rgb;
}

fn sample_mat_rough(uv: vec2<f32>) -> f32 {
  let d = dims();
  let p = mat_coords(uv);
  let i0 = vec2<i32>(i32(floor(p.x)), i32(floor(p.y)));
  let f = fract(p);
  let ix1 = min(i0.x + 1, d.x - 1);
  let iy1 = min(i0.y + 1, d.y - 1);
  let r00 = textureLoad(rough_tex, i0, 0).x;
  let r10 = textureLoad(rough_tex, vec2<i32>(ix1, i0.y), 0).x;
  let r01 = textureLoad(rough_tex, vec2<i32>(i0.x, iy1), 0).x;
  let r11 = textureLoad(rough_tex, vec2<i32>(ix1, iy1), 0).x;
  return mix(mix(r00, r10, f.x), mix(r01, r11, f.x), f.y);
}

fn sample_mat_normal(uv: vec2<f32>) -> vec3<f32> {
  let d = dims();
  let p = mat_coords(uv);
  let i0 = vec2<i32>(i32(floor(p.x)), i32(floor(p.y)));
  let f = fract(p);
  let ix1 = min(i0.x + 1, d.x - 1);
  let iy1 = min(i0.y + 1, d.y - 1);
  let n00 = textureLoad(normal_tex, i0, 0);
  let n10 = textureLoad(normal_tex, vec2<i32>(ix1, i0.y), 0);
  let n01 = textureLoad(normal_tex, vec2<i32>(i0.x, iy1), 0);
  let n11 = textureLoad(normal_tex, vec2<i32>(ix1, iy1), 0);
  return mix(mix(n00, n10, f.x), mix(n01, n11, f.x), f.y).rgb;
}

fn surface_normal(uv: vec2<f32>) -> vec3<f32> {
  let d = dims();
  let p = clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)) *
    vec2<f32>(f32(d.x - 1), f32(d.y - 1));
  let i = vec2<i32>(i32(round(p.x)), i32(round(p.y)));
  let xm = max(i.x - 1, 0);
  let xp = min(i.x + 1, d.x - 1);
  let ym = max(i.y - 1, 0);
  let yp = min(i.y + 1, d.y - 1);
  let hxm = textureLoad(height_tex, vec2<i32>(xm, i.y), 0).x;
  let hxp = textureLoad(height_tex, vec2<i32>(xp, i.y), 0).x;
  let hym = textureLoad(height_tex, vec2<i32>(i.x, ym), 0).x;
  let hyp = textureLoad(height_tex, vec2<i32>(i.x, yp), 0).x;
  let dx = U.params.x / max(f32(d.x - 1), 1.0);
  let dz = U.params.x / max(f32(d.y - 1), 1.0);
  let sx = max(f32(xp - xm), 1.0);
  let sz = max(f32(yp - ym), 1.0);
  let hx = (hxp - hxm) * U.params.y / (2.0 * 0.5 * sx * dx);
  let hz = (hyp - hym) * U.params.y / (2.0 * 0.5 * sz * dz);
  return normalize(vec3<f32>(-hx, 1.0, -hz));
}

fn curvature_at(uv: vec2<f32>) -> f32 {
  let d = dims();
  let p = clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)) *
    vec2<f32>(f32(d.x - 1), f32(d.y - 1));
  let i = vec2<i32>(i32(round(p.x)), i32(round(p.y)));
  let xm = max(i.x - 1, 0);
  let xp = min(i.x + 1, d.x - 1);
  let ym = max(i.y - 1, 0);
  let yp = min(i.y + 1, d.y - 1);
  let c = textureLoad(height_tex, i, 0).x;
  let hxm = textureLoad(height_tex, vec2<i32>(xm, i.y), 0).x;
  let hxp = textureLoad(height_tex, vec2<i32>(xp, i.y), 0).x;
  let hym = textureLoad(height_tex, vec2<i32>(i.x, ym), 0).x;
  let hyp = textureLoad(height_tex, vec2<i32>(i.x, yp), 0).x;
  let cell = U.params.x / max(f32(d.x - 1), 1.0);
  let lap = (hxp + hxm + hym + hyp - 4.0 * c) * U.params.y / (cell * cell);
  return clamp(lap * 30.0, -1.0, 1.0);
}

fn hash21(p: vec2<f32>) -> f32 {
  let q = fract(p * vec2<f32>(123.34, 456.21));
  let d = q + dot(q, q + 45.32);
  return fract(d.x * d.y);
}

fn vnoise(p: vec2<f32>) -> f32 {
  let i = floor(p);
  let f = fract(p);
  let u = f * f * (3.0 - 2.0 * f);
  let a = hash21(i);
  let b = hash21(i + vec2<f32>(1.0, 0.0));
  let c = hash21(i + vec2<f32>(0.0, 1.0));
  let d = hash21(i + vec2<f32>(1.0, 1.0));
  return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fbm3(p: vec2<f32>) -> f32 {
  var s = 0.0;
  var a = 0.5;
  var q = p;
  for (var i = 0; i < 4; i = i + 1) {
    s += a * vnoise(q);
    q = q * 2.03 + vec2<f32>(17.1, 9.2);
    a *= 0.5;
  }
  return s;
}

fn sky_color(rd: vec3<f32>) -> vec3<f32> {
  let t = clamp(rd.y * 1.5 + 0.22, 0.0, 1.0);
  var c = mix(U.bg_bottom.rgb, U.bg_top.rgb, pow(t, 0.75));
  let sun_dot = max(dot(rd, normalize(U.sun.xyz)), 0.0);
  c += lin(vec3<f32>(1.0, 0.86, 0.62)) * pow(sun_dot, 380.0) * 3.2;
  c += lin(vec3<f32>(1.0, 0.68, 0.42)) * pow(sun_dot, 10.0) * 0.18;
  return c;
}

fn sun_shadow(p: vec3<f32>, L: vec3<f32>) -> f32 {
  let W = U.params.x;
  var occl = 0.0;
  let steps = 34;
  let max_d = W * 0.42;
  let base_step = max_d / f32(steps);
  var t = base_step * 0.5;
  for (var i = 0; i < steps; i = i + 1) {
    let q = p + L * t;
    let uv = world_to_uv(q.xz);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
      break;
    }
    let ty = bilinear_h(uv) * U.params.y;
    let gap = ty - q.y;
    if (gap > 0.0) {
      occl = max(occl, clamp(gap / (t * 0.018 + W * 0.0025), 0.0, 1.0));
    }
    t += base_step;
  }
  return clamp(1.0 - occl, 0.0, 1.0);
}

fn horizon_ao(p: vec3<f32>, n: vec3<f32>) -> f32 {
  let W = U.params.x;
  var occ = 0.0;
  for (var k = 0; k < 6; k = k + 1) {
    let a = f32(k) * 1.0471976 + 0.4;
    let dir = vec2<f32>(cos(a), sin(a));
    var max_slope = -0.25;
    var dist = W * 0.02;
    for (var s = 0; s < 5; s = s + 1) {
      let q = p + vec3<f32>(dir.x, 0.0, dir.y) * dist;
      let uv = world_to_uv(q.xz);
      if (uv.x > 0.0 && uv.x < 1.0 && uv.y > 0.0 && uv.y < 1.0) {
        let ty = bilinear_h(uv) * U.params.y;
        max_slope = max(max_slope, (ty - p.y) / dist);
      }
      dist *= 1.9;
    }
    occ += clamp(max_slope * 0.9 + (1.0 - n.y) * 0.15, 0.0, 1.0);
  }
  occ /= 6.0;
  return clamp(1.0 - occ * 0.8, 0.12, 1.0);
}

fn land_material(h: f32, n: vec3<f32>, p: vec3<f32>, data: vec4<f32>, curv: f32) -> vec3<f32> {
  let sea_norm = U.params.z / max(U.params.y, 1e-6);
  let e = clamp((h - sea_norm) / max(1.0 - sea_norm, 0.05), 0.0, 1.0);
  let slope = clamp(1.0 - n.y, 0.0, 1.0);
  let wxz = p.xz;
  let n1 = fbm3(wxz * 0.0009 + vec2<f32>(3.1, 7.7));
  let n2 = fbm3(wxz * 0.0045 + vec2<f32>(11.3, 2.9));
  let n3 = vnoise(wxz * 0.075);

  let sand = lin(vec3<f32>(0.890, 0.824, 0.651));
  let grass = lin(vec3<f32>(0.455, 0.565, 0.345));
  let forest = lin(vec3<f32>(0.212, 0.365, 0.262));
  let rock_a = lin(vec3<f32>(0.506, 0.478, 0.431));
  let rock_b = lin(vec3<f32>(0.295, 0.278, 0.259));
  let snow = lin(vec3<f32>(0.905, 0.925, 0.945));
  let sed = lin(vec3<f32>(0.769, 0.604, 0.424));
  let ero_c = lin(vec3<f32>(0.706, 0.333, 0.227));
  let wet_c = lin(vec3<f32>(0.184, 0.435, 0.502));
  let flow_c = lin(vec3<f32>(0.310, 0.820, 0.773));

  // Vegetation base, mottled by noise.
  let veg = mix(grass, forest, smoothstep(0.05, 0.45, e + (n1 - 0.5) * 0.12));
  // Strata-tinted rock.
  let strata = 0.5 + 0.5 * sin(e * 46.0 + n1 * 5.0 + n2 * 2.0);
  let rock = mix(rock_a, rock_b, clamp(smoothstep(0.3, 0.85, slope) * 0.65 + strata * 0.25 + (n2 - 0.5) * 0.2, 0.0, 1.0));

  // Rock on steep faces and above the tree line.
  let steep = smoothstep(0.14, 0.44, slope);
  let high_rock = smoothstep(0.42 + (n1 - 0.5) * 0.12, 0.62 + (n1 - 0.5) * 0.12, e);
  var col = mix(veg, rock, clamp(steep * 0.95 + high_rock * 0.7, 0.0, 1.0));

  // Sediment in basins and floodplains.
  let dep = smoothstep(0.15, 0.85, data.y) * (1.0 - steep * 0.6) * (1.0 - high_rock * 0.55);
  col = mix(col, sed * (0.88 + 0.2 * n2), dep * 0.24);

  // Erosion scars on exposed slopes and channels.
  let ero = smoothstep(0.15, 0.9, data.x);
  col = mix(col, ero_c * (0.72 + 0.28 * n2), ero * 0.18 * (0.3 + 0.7 * smoothstep(0.08, 0.45, slope)));

  // Beaches near sea level on gentle ground.
  let coast = 1.0 - smoothstep(0.010, 0.048, e + (n2 - 0.5) * 0.02);
  let beach = coast * (1.0 - smoothstep(0.12, 0.3, slope));
  col = mix(col, sand * (0.92 + 0.16 * n3), beach * 0.85);

  // Wet ground darkens and cools.
  let wet = clamp(data.w, 0.0, 1.0);
  col = mix(col, col * vec3<f32>(0.66, 0.73, 0.77), wet * 0.24);

  // Flow sheen in strong gullies only.
  let fv = smoothstep(0.7, 0.99, data.z);
  col = mix(col, flow_c * 0.55, fv * 0.16 * (1.0 - high_rock * 0.5));

  // Snow caps on high, gentler ground.
  let snow_line = 0.79 + (n1 - 0.5) * 0.12;
  let snow_m = smoothstep(snow_line - 0.05, snow_line + 0.09, e) * (1.0 - smoothstep(0.36, 0.7, slope));
  col = mix(col, snow, snow_m);

  // Curvature: ridges catch light and snow, hollows stay dark and wet.
  col *= 1.0 + clamp(curv, -0.45, 0.35) * 0.3;
  // Fine texture variation.
  col *= 0.95 + 0.10 * n3;
  return max(col, vec3<f32>(0.0));
}

fn clay_material(h: f32, n: vec3<f32>, curv: f32) -> vec3<f32> {
  let sea_norm = U.params.z / max(U.params.y, 1e-6);
  let e = clamp((h - sea_norm) / max(1.0 - sea_norm, 0.05), 0.0, 1.0);
  let slope = clamp(1.0 - n.y, 0.0, 1.0);
  let low = lin(vec3<f32>(0.25, 0.30, 0.34));
  let high = lin(vec3<f32>(0.76, 0.73, 0.66));
  var col = mix(low, high, pow(e, 0.8));
  col = mix(col, lin(vec3<f32>(0.45, 0.42, 0.39)), smoothstep(0.25, 0.7, slope) * 0.55);
  col *= 1.0 + clamp(curv, -0.4, 0.3) * 0.35;
  return col;
}

fn aces(x: vec3<f32>) -> vec3<f32> {
  let a = 2.51;
  let b = 0.03;
  let c = 2.43;
  let d = 0.59;
  let e = 0.14;
  return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn shade_surface(
  albedo: vec3<f32>,
  n: vec3<f32>,
  p: vec3<f32>,
  view_dir: vec3<f32>,
  L: vec3<f32>,
  ao: f32,
  sh: f32,
  spec_strength: f32,
  spec_power: f32
) -> vec3<f32> {
  let sun_col = lin(vec3<f32>(1.0, 0.93, 0.80));
  let diff = max(dot(n, L), 0.0);
  let sky_amb = mix(
    lin(vec3<f32>(0.34, 0.36, 0.36)),
    lin(vec3<f32>(0.52, 0.66, 0.82)),
    clamp(0.5 + 0.5 * n.y, 0.0, 1.0)
  );
  var c = albedo * (sun_col * diff * sh * 2.05 + sky_amb * ao * 0.5);
  let hvec = normalize(L + view_dir);
  let spec = pow(max(dot(n, hvec), 0.0), spec_power) * spec_strength * sh;
  c += sun_col * spec;
  return c;
}

fn water_color(
  p: vec3<f32>,
  rd: vec3<f32>,
  L: vec3<f32>,
  t: f32
) -> vec3<f32> {
  let W = U.params.x;
  let uv = world_to_uv(p.xz);
  let ground = bilinear_h(uv) * U.params.y;
  let depth = max(U.params.z - ground, 0.0);
  let depth_f = clamp(depth / max(U.params.z * 0.55, W * 0.006), 0.0, 1.0);
  let deep = lin(vec3<f32>(0.080, 0.300, 0.350));
  let shallow = lin(vec3<f32>(0.360, 0.760, 0.720));
  let base = mix(shallow, deep, pow(depth_f, 0.6));

  // Ripple normal from low-frequency noise (static, deterministic).
  let rr = p.xz * 0.025;
  let e = 0.5;
  let h0 = fbm3(rr);
  let hx = fbm3(rr + vec2<f32>(e, 0.0));
  let hz = fbm3(rr + vec2<f32>(0.0, e));
  let n = normalize(vec3<f32>((h0 - hx) * 0.45, 1.0, (h0 - hz) * 0.45));

  let sh = mix(1.0, sun_shadow(vec3<f32>(p.x, U.params.z, p.z), L), 0.55);
  let view_dir = -rd;
  let diff = max(dot(n, L), 0.0);
  let fres = pow(1.0 - max(dot(n, view_dir), 0.0), 4.0);
  let sky = sky_color(reflect(rd, n));
  let sun_col = lin(vec3<f32>(1.0, 0.93, 0.80));
  let hvec = normalize(L + view_dir);
  let spec = pow(max(dot(n, hvec), 0.0), 220.0) * sh * 2.4 +
    pow(max(dot(n, hvec), 0.0), 30.0) * sh * 0.18;
  var c = base * (0.5 + 0.55 * diff * sh + 0.3 * sh) + sky * fres * 0.5 + sun_col * spec;
  // Soft foam line near the shore.
  let foam = (1.0 - smoothstep(0.0, 0.018, depth_f)) * 0.22;
  c = mix(c, lin(vec3<f32>(0.93, 0.96, 0.97)), foam * smoothstep(0.35, 0.65, fbm3(p.xz * 0.12 + vec2<f32>(3.0, 8.0))));
  // On closed terrains fade the sea into the horizon sky near the tile edge.
  let edge = min(min(uv.x, 1.0 - uv.x), min(uv.y, 1.0 - uv.y));
  let edge_f = select(smoothstep(0.0, 0.16, edge), 1.0, U.grid.w > 0.5);
  c = mix(sky_color(normalize(vec3<f32>(rd.x, 0.04, rd.z))), c, edge_f);
  return c;
}

struct FsOut {
  @location(0) color: vec4<f32>,
  @builtin(frag_depth) depth: f32,
};

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> FsOut {
  let W = U.params.x;
  let ndc = vec2<f32>(
    frag.x / U.right.w * 2.0 - 1.0,
    1.0 - frag.y / U.up.w * 2.0
  );
  let tan_half = U.pos.w;
  let aspect = U.forward.w;
  let rd = normalize(U.forward.xyz + U.right.xyz * ndc.x * tan_half * aspect + U.up.xyz * ndc.y * tan_half);
  let ro = U.pos.xyz;
  let L = normalize(U.sun.xyz);
  let sea_y = U.params.z;
  let show_water = U.params2.z > 0.5 && sea_y > 0.001;

  // Terrain bounding box.
  let bmin = vec3<f32>(-W * 0.5, 0.0, -W * 0.5);
  let bmax = vec3<f32>(W * 0.5, max(U.params.w, sea_y) + W * 0.015, W * 0.5);
  let inv = vec3<f32>(
    1.0 / select(rd.x, 1e-7, abs(rd.x) < 1e-7),
    1.0 / select(rd.y, 1e-7, abs(rd.y) < 1e-7),
    1.0 / select(rd.z, 1e-7, abs(rd.z) < 1e-7)
  );
  let ta = (bmin - ro) * inv;
  let tb = (bmax - ro) * inv;
  let ts = min(ta, tb);
  let tg = max(ta, tb);
  let t_enter = max(max(ts.x, ts.y), max(ts.z, 0.0));
  let t_exit = min(min(tg.x, tg.y), tg.z);

  // Terrain raymarch.
  var hit = false;
  var t_hit = 0.0;
  if (t_exit > t_enter) {
    var t = t_enter;
    var t_prev = t_enter;
    let step_base = W * 0.0017;
    for (var i = 0; i < 900; i = i + 1) {
      if (t > t_exit) {
        break;
      }
      let p = ro + rd * t;
      let uv = world_to_uv(p.xz);
      let h = bilinear_h(uv) * U.params.y;
      if (p.y <= h) {
        hit = true;
        t_hit = t;
        break;
      }
      let gap = p.y - h;
      t_prev = t;
      t += max(step_base, gap * 0.42);
    }
    if (hit) {
      // Bisect between the last above point and the first below point.
      var lo = t_prev;
      var hi = t_hit;
      for (var i = 0; i < 6; i = i + 1) {
        let mid = 0.5 * (lo + hi);
        let p = ro + rd * mid;
        let h = bilinear_h(world_to_uv(p.xz)) * U.params.y;
        if (p.y <= h) {
          hi = mid;
        } else {
          lo = mid;
        }
      }
      t_hit = 0.5 * (lo + hi);
    }
  }

  // Water plane intersection.
  var t_water = -1.0;
  if (show_water && rd.y < -1e-5) {
    let tw = (sea_y - ro.y) / rd.y;
    if (tw > 0.0) {
      let pw = ro + rd * tw;
      let extent = select(W * 0.5, W * 20.0, U.grid.w > 0.5);
      if (abs(pw.x) <= extent && abs(pw.z) <= extent) {
        t_water = tw;
      }
    }
  }

  var color = vec3<f32>(0.0);
  var dist = 1e9;
  var surface = false;

  if (show_water && t_water > 0.0 && (!hit || t_water < t_hit)) {
    let p = ro + rd * t_water;
    dist = t_water;
    surface = true;
    color = water_color(p, rd, L, t_water);
  } else if (hit) {
    let p = ro + rd * t_hit;
    dist = t_hit;
    surface = true;
    let uv = world_to_uv(p.xz);
    let h = bilinear_h(uv);
    let n = surface_normal(uv);
    let curv = curvature_at(uv);
    let data = bilinear_data(uv);
    let eps = W * 0.0015;
    let sh = sun_shadow(p + n * eps, L);
    let ao = horizon_ao(p, n);
    let shaded = U.params2.y > 0.5;
    let mat = i32(U.flags.y + 0.5);
    let has_albedo = (mat & 1) != 0;
    let has_rough = (mat & 2) != 0;
    let has_normal = (mat & 4) != 0;
    // Normal map perturbs the shading normal; a neutral (0.5, 0.5, 1) map
    // leaves the geometric normal unchanged.
    var n_shade = n;
    if (has_normal) {
      let t = sample_mat_normal(uv) * 2.0 - vec3<f32>(1.0);
      n_shade = normalize(n + vec3<f32>(t.x, 0.0, -t.y) * 0.85 * clamp(t.z, 0.0, 1.0));
    }
    let rough = select(0.55, clamp(sample_mat_rough(uv), 0.0, 1.0), has_rough);
    let mat_spec = select(1.0, 1.0 - 0.85 * rough, has_rough);
    if (U.flags.x > 0.5) {
      // Editor overlay view: data texture holds linear RGB mask or splat colours.
      let alb = clamp(data.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
      color = shade_surface(alb, n, p, -rd, L, ao, sh, 0.03, 24.0);
    } else if (shaded) {
      let alb = clay_material(h, n, curv);
      let power = select(24.0, mix(96.0, 8.0, rough), has_rough);
      color = shade_surface(alb, n_shade, p, -rd, L, ao, sh, 0.06 * mat_spec, power);
    } else {
      var alb = land_material(h, n, p, data, curv);
      if (has_albedo) {
        // Baked albedo is stored as sRGB RGB8; linearise before lighting.
        let tex = lin(sample_mat_albedo(uv));
        alb = tex * (1.0 + clamp(curv, -0.45, 0.35) * 0.22);
      }
      let snow_spec = 0.12 * smoothstep(0.35, 0.75, n.y);
      let power = select(42.0, mix(96.0, 8.0, rough), has_rough);
      color = shade_surface(alb, n_shade, p, -rd, L, ao, sh, snow_spec * mat_spec, power);
    }
  } else {
    color = sky_color(rd);
    dist = W * 8.0;
  }

  // Atmospheric haze toward the sky colour.
  if (dist < W * 7.0) {
    let hz = 1.0 - exp(-(dist / W) * U.params2.w * 0.4);
    let haze_col = sky_color(normalize(vec3<f32>(rd.x, max(rd.y, 0.02), rd.z)));
    color = mix(color, haze_col, clamp(hz, 0.0, 0.6));
  }

  // Tone map and gamma.
  color = aces(color * U.sun.w);
  color = pow(clamp(color, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2));

  // Perspective depth of the raymarched surface so mesh objects can depth-test
  // against the terrain in the same render pass. The sky stays at depth 1.
  var out_depth = 1.0;
  if (surface) {
    let near = U.flags.z;
    let far = U.flags.w;
    let fz = max(dist * dot(rd, U.forward.xyz), 0.0001);
    out_depth = clamp(far * (fz - near) / (fz * (far - near)), 0.0, 1.0);
  }
  var out: FsOut;
  out.color = vec4<f32>(color, 1.0);
  out.depth = out_depth;
  return out;
}
