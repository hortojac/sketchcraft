// The path tracer of pt.rs on the graphics card: the same steps in the same order, so the two make the same picture (their
// grain differs). What changes there changes here; the test in gpu.rs compares them.

struct Params {
  eye: vec4f,      // w: tan of half the view angle, up and down
  fwd: vec4f,      // w: width / height
  right: vec4f,    // w: ground height
  up: vec4f,       // w: sky strength
  sun: vec4f,      // w: 1 in a studio
  sun_e: vec4f,    // w: 1 with a ground
  ground: vec4f,   // w: the HDRI's strength
  size: vec4u,     // width, height, bounces, seed
  job: vec4u,      // first row, rows, first sample, samples
  env: vec4u,      // HDRI width (0: none), height, its rotation (bits of a float), triangles
}

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> nodes: array<vec4f>;   // 2 each: lo + first (bits), hi + count (bits)
@group(0) @binding(2) var<storage, read> tris: array<vec4f>;    // 9 each (TS): corner + material (bits), two edges, three corner normals, three corner tints
@group(0) @binding(3) var<storage, read> mats: array<vec4f>;    // MAT each, then one per texture: offset, w, h (bits)
@group(0) @binding(4) var<storage, read> texels: array<vec2u>;  // three 16-bit parts
@group(0) @binding(5) var<storage, read> env_px: array<vec4f>;
@group(0) @binding(6) var<storage, read> cdf: array<f32>;       // by row, then by pixel in each row
@group(0) @binding(7) var<storage, read_write> sums: array<vec4f>; // 3 each: light + saw the sky, albedo, normal

const PI = 3.14159265358979;
const TAU = 6.28318530717959;
const FAR = 1e30;
const SUN_COS = 0.99995;
const MAT = 6u;
const TS = 9u; // vec4s a triangle takes in `tris`
const NONE = 0xffffffffu;
const PAINT = 0u;
const GLASS = 2u;
const LIGHT = 3u;

var<private> rng: u32;

fn mix32(v: u32) -> u32 {
  let s = v * 747796405u + 2891336453u;
  let w = ((s >> ((s >> 28u) + 4u)) ^ s) * 277803737u;
  return (w >> 22u) ^ w;
}
fn rnd() -> f32 {
  rng = rng * 747796405u + 2891336453u;
  let w = ((rng >> ((rng >> 28u) + 4u)) ^ rng) * 277803737u;
  return f32(((w >> 22u) ^ w) >> 8u) / 16777216.0;
}

struct Hit { t: f32, tri: u32 }

fn slab(i: u32, o: vec3f, inv: vec3f, tmax: f32) -> f32 {
  let a = (nodes[2u * i].xyz - o) * inv;
  let b = (nodes[2u * i + 1u].xyz - o) * inv;
  let lo = min(a, b);
  let hi = max(a, b);
  let tn = max(lo.x, max(lo.y, lo.z));
  let tf = min(hi.x, min(hi.y, hi.z));
  return select(FAR * 4.0, tn, tf >= max(tn, 0.0) && tn < tmax);
}
fn away(v: f32) -> f32 { return select(v, select(1e-9, -1e-9, v < 0.0), abs(v) < 1e-9); }

/// The nearest hit. With `shadow`, whether light gets through: it stops at the first thing that is not glass (t = -1), and
/// otherwise gives some pane of glass, or nothing.
fn closest(o: vec3f, d: vec3f, shadow: bool) -> Hit {
  var best = Hit(FAR, NONE);
  var tmax = FAR;
  if (P.env.w == 0u) { return best; }
  let inv = 1.0 / vec3f(away(d.x), away(d.y), away(d.z));
  var stack: array<u32, 64>;
  var sp = 0u;
  var node = 0u;
  if (slab(0u, o, inv, FAR) > FAR) { return best; }
  loop {
    let first = bitcast<u32>(nodes[2u * node].w);
    let count = bitcast<u32>(nodes[2u * node + 1u].w);
    var next = NONE;
    if (count > 0u) {
      for (var i = first; i < first + count; i++) {
        let a = tris[TS * i].xyz;
        let e1 = tris[TS * i + 1u].xyz;
        let e2 = tris[TS * i + 2u].xyz;
        let p = cross(d, e2);
        let det = dot(e1, p);
        if (abs(det) < 1e-12) { continue; }
        let k = 1.0 / det;
        let s = o - a;
        let u = dot(s, p) * k;
        if (u < 0.0 || u > 1.0) { continue; }
        let q = cross(s, e1);
        let v = dot(d, q) * k;
        if (v < 0.0 || u + v > 1.0) { continue; }
        let t = dot(e2, q) * k;
        if (t > 1e-4 && t < tmax) {
          best = Hit(t, i);
          if (!shadow) { tmax = t; } else if (kind_of(i) != GLASS) { return Hit(-1.0, i); }
        }
      }
    } else {
      let dl = slab(first, o, inv, tmax);
      let dr = slab(first + 1u, o, inv, tmax);
      let l = dl <= FAR;
      let r = dr <= FAR;
      if (l && r) {
        let near_left = dl < dr;
        next = select(first + 1u, first, near_left);
        if (sp < 64u) {
          stack[sp] = select(first, first + 1u, near_left);
          sp++;
        }
      } else if (l) { next = first; } else if (r) { next = first + 1u; }
    }
    // a box put aside may lie behind what was hit since
    while (next == NONE && sp > 0u) {
      sp--;
      if (slab(stack[sp], o, inv, tmax) <= FAR) { next = stack[sp]; }
    }
    if (next == NONE) { break; }
    node = next;
  }
  return best;
}

fn texel(i: u32, u: f32, v: f32) -> vec3f {
  let head = mats[i];
  let w = bitcast<u32>(head.y);
  let h = bitcast<u32>(head.z);
  let x = min(u32((u - floor(u)) * f32(w)), w - 1u);
  let y = min(u32((1.0 - (v - floor(v))) * f32(h)), h - 1u);
  let c = texels[bitcast<u32>(head.x) + y * w + x];
  return vec3f(f32(c.x & 0xffffu), f32(c.x >> 16u), f32(c.y & 0xffffu)) / 65535.0;
}

struct Frame { t: vec3f, b: vec3f }
fn basis(n: vec3f) -> Frame {
  let s = select(-1.0, 1.0, n.z >= 0.0);
  let a = -1.0 / (s + n.z);
  let b = n.x * n.y * a;
  return Frame(vec3f(1.0 + s * n.x * n.x * a, s * b, -s * n.x), vec3f(b, s + n.y * n.y * a, -n.y));
}
fn schlick(f0: vec3f, c: f32) -> vec3f {
  let x = clamp(1.0 - c, 0.0, 1.0);
  let x2 = x * x;
  return f0 + (1.0 - f0) * (x2 * x2 * x);
}
fn smith(nv: f32, a: f32) -> f32 {
  let a2 = a * a;
  return 2.0 * nv / max(nv + sqrt(a2 + (1.0 - a2) * nv * nv), 1e-12);
}
/// xyz: the response to light from `wi` seen from `wo`; w: the chance the bounce picks `wi`
fn bsdf(ns: vec3f, wo: vec3f, wi: vec3f, a: f32, f0: vec3f, diffuse: vec3f, p_spec: f32) -> vec4f {
  let ci = dot(ns, wi);
  if (ci <= 0.0) { return vec4f(0.0); }
  let nwo = max(dot(ns, wo), 1e-4);
  let h = normalize(wi + wo);
  let nh = max(dot(ns, h), 0.0);
  let hw = max(dot(h, wo), 1e-6);
  let fr = schlick(f0, hw);
  let a2 = a * a;
  let k = nh * nh * (a2 - 1.0) + 1.0;
  let dist = a2 / max(PI * k * k, 1e-12);
  let spec = fr * (dist * smith(nwo, a) * smith(ci, a) / max(4.0 * nwo * ci, 1e-6));
  return vec4f((1.0 - fr) * diffuse / PI + spec, p_spec * dist * nh / (4.0 * hw) + (1.0 - p_spec) * ci / PI);
}
fn mis(this_one: f32, other: f32) -> f32 {
  // (scaled by the larger first: the squares of a small sun's chance would not fit a float)
  let m = max(this_one, other);
  if (m <= 0.0) { return 0.0; }
  let a = this_one / m;
  let b = other / m;
  return a * a / (a * a + b * b);
}
fn sky(d: vec3f) -> vec3f {
  let base = mix(vec3f(0.70, 0.78, 0.90), vec3f(0.18, 0.34, 0.75), sqrt(max(d.z, 0.0)));
  let g = max(dot(d, P.sun.xyz), 0.0);
  let g2 = g * g;
  let g4 = g2 * g2;
  return (base + vec3f(1.0, 0.9, 0.75) * (g4 * g4 * 0.5)) * 0.55;
}

// ---- the HDRI
fn env_uv(d: vec3f) -> vec2f {
  // (the pole has no angle of its own)
  let flat_dir = abs(d.x) + abs(d.y) < 1e-12;
  let angle = select(atan2(d.y, d.x), 0.0, flat_dir);
  let u = 0.5 - (angle - bitcast<f32>(P.env.z)) / TAU;
  return vec2f(u - floor(u), acos(clamp(d.z, -1.0, 1.0)) / PI);
}
fn env_cell(uv: vec2f) -> vec2u {
  return min(vec2u(uv * vec2f(P.env.xy)), P.env.xy - 1u);
}
fn env_at(x: f32, y: f32) -> vec3f {
  let w = f32(P.env.x);
  let cx = min(u32(x - w * floor(x / w)), P.env.x - 1u);
  return env_px[min(u32(max(y, 0.0)), P.env.y - 1u) * P.env.x + cx].xyz;
}
fn env_eval(d: vec3f) -> vec3f {
  let c = env_cell(env_uv(d));
  return env_px[c.y * P.env.x + c.x].xyz * P.ground.w;
}
fn env_smooth(d: vec3f) -> vec3f {
  let uv = env_uv(d);
  let fx = uv.x * f32(P.env.x) - 0.5;
  let fy = clamp(uv.y * f32(P.env.y) - 0.5, 0.0, f32(P.env.y - 1u));
  let x0 = floor(fx);
  let y0 = floor(fy);
  let top = mix(env_at(x0, y0), env_at(x0 + 1.0, y0), fx - x0);
  let bottom = mix(env_at(x0, y0 + 1.0), env_at(x0 + 1.0, y0 + 1.0), fx - x0);
  return mix(top, bottom, fy - y0) * P.ground.w;
}
fn env_pdf(d: vec3f) -> f32 {
  let uv = env_uv(d);
  let c = env_cell(uv);
  let row = P.env.y + 1u + c.y * (P.env.x + 1u);
  let all = cdf[P.env.y];
  if (all <= 0.0 || cdf[c.y + 1u] - cdf[c.y] <= 0.0) { return 0.0; }
  return (cdf[row + c.x + 1u] - cdf[row + c.x]) / all * f32(P.env.x * P.env.y) / (2.0 * PI * PI * max(sin(uv.y * PI), 1e-4));
}
/// the entry of cdf[start ..= start + n] that `t` of the way falls in, and how far through it
fn pick(start: u32, n: u32, t: f32) -> vec2f {
  let goal = t * cdf[start + n];
  var lo = 0u;
  var hi = n;
  while (hi - lo > 1u) {
    let mid = (lo + hi) / 2u;
    if (cdf[start + mid] <= goal) { lo = mid; } else { hi = mid; }
  }
  return vec2f(f32(lo), clamp((goal - cdf[start + lo]) / max(cdf[start + lo + 1u] - cdf[start + lo], 1e-20), 0.0, 1.0));
}

fn kind_of(tri: u32) -> u32 { return bitcast<u32>(mats[bitcast<u32>(tris[TS * tri].w) * MAT + 1u].y); }

/// light from direction `to` reaching `p`: glass lets it through, tinted
fn visible(p: vec3f, to: vec3f) -> vec3f {
  // nearly always all there is to know
  let any = closest(p, to, true);
  if (any.tri == NONE) { return vec3f(1.0); }
  if (any.t < 0.0) { return vec3f(0.0); }
  var o = p;
  var through = vec3f(1.0);
  for (var i = 0; i < 4; i++) {
    let h = closest(o, to, false);
    if (h.tri == NONE) { return through; }
    if (kind_of(h.tri) != GLASS) { return vec3f(0.0); }
    through *= mix(vec3f(0.85), mats[bitcast<u32>(tris[TS * h.tri].w) * MAT].xyz, 0.3);
    o += to * (h.t + 1e-3);
  }
  return through;
}

struct Path { light: vec3f, albedo: vec3f, normal: vec3f, missed: f32 }

fn trace(o0: vec3f, d0: vec3f) -> Path {
  var o = o0;
  var d = d0;
  var out = Path(vec3f(0.0), vec3f(0.0), vec3f(0.0), 0.0);
  var beta = vec3f(1.0);
  var specular = true;
  var bounce_pdf = -1.0;
  let studio = P.sun.w > 0.5;
  let has_env = P.env.x > 0u;
  let sun = P.sun.xyz;
  for (var depth = 0u; depth < P.size.z; depth++) {
    let hit = closest(o, d, false);
    var tg = FAR;
    if (d.z < -1e-6 && !studio && P.sun_e.w > 0.5) { tg = (P.right.w - o.z) / d.z; }
    var t = tg;
    var n = vec3f(0.0, 0.0, 1.0);
    var ns = n;
    var kind = PAINT;
    var albedo = P.ground.xyz;
    var rough = 0.9;
    var metal = 0.0;
    if (hit.tri != NONE && hit.t < tg) {
      t = hit.t;
      n = normalize(cross(tris[TS * hit.tri + 1u].xyz, tris[TS * hit.tri + 2u].xyz));
      let m = bitcast<u32>(tris[TS * hit.tri].w) * MAT;
      kind = bitcast<u32>(mats[m + 1u].y);
      if (kind != GLASS && dot(n, d) > 0.0) { n = -n; }
      // soft edges: the corner normals blended at the hit, on the side of the face the ray sees (as `Tri::shading_at`)
      var sn = n;
      var tint = vec3f(1.0);
      {
        let ti = TS * hit.tri;
        let e1 = tris[ti + 1u].xyz;
        let e2 = tris[ti + 2u].xyz;
        let w0 = o + d * t - tris[ti].xyz;
        let d11 = dot(e1, e1);
        let d12 = dot(e1, e2);
        let d22 = dot(e2, e2);
        let dw1 = dot(w0, e1);
        let dw2 = dot(w0, e2);
        let den = max(d11 * d22 - d12 * d12, 1e-30);
        let bu = clamp((d22 * dw1 - d12 * dw2) / den, 0.0, 1.0);
        let bv = clamp((d11 * dw2 - d12 * dw1) / den, 0.0, 1.0);
        let bw = 1.0 - bu - bv;
        var s = normalize(tris[ti + 3u].xyz * bw + tris[ti + 4u].xyz * bu + tris[ti + 5u].xyz * bv);
        if (dot(n, normalize(cross(e1, e2))) < 0.0) { s = -s; }
        if (!(dot(s, n) > 0.05)) { s = n; }
        sn = s;
        tint = tris[ti + 6u].xyz * bw + tris[ti + 7u].xyz * bu + tris[ti + 8u].xyz * bv;
      }
      ns = sn;
      albedo = mats[m].xyz;
      rough = mats[m].w;
      metal = mats[m + 1u].x;
      let tex = bitcast<u32>(mats[m + 1u].z);
      if (tex != NONE) {
        let q = o + d * t - mats[m + 4u].xyz;
        let u = dot(q, mats[m + 2u].xyz) / mats[m + 2u].w;
        let v = dot(q, mats[m + 3u].xyz) / mats[m + 3u].w;
        albedo = texel(tex, u, v);
        let maps = bitcast<vec4u>(mats[m + 5u]);
        if (maps.x != NONE) { rough *= texel(maps.x, u, v).y; }
        if (maps.y != NONE) { metal *= texel(maps.y, u, v).z; }
        if (maps.z != NONE) {
          let flat_t = mats[m + 2u].xyz - sn * dot(mats[m + 2u].xyz, sn);
          if (length(flat_t) > 1e-12) {
            let tangent = normalize(flat_t);
            var b = cross(sn, tangent);
            if (dot(b, mats[m + 3u].xyz) < 0.0) { b = -b; }
            let c = texel(maps.z, u, v) * 2.0 - 1.0;
            let strength = mats[m + 1u].w;
            ns = normalize(tangent * (c.x * strength) + b * (c.y * strength) + sn * max(c.z, 0.05));
          }
        }
      }
      albedo *= tint;
    } else if (tg <= 1e-4 || tg >= FAR) {
      if (depth == 0u) { out.missed = 1.0; }
      if (studio && !has_env) {
        out.light += beta * 0.035;
      } else if (has_env) {
        if (bounce_pdf >= 0.0) { out.light += beta * env_eval(d) * (P.up.w * mis(bounce_pdf, env_pdf(d))); } else { out.light += beta * env_smooth(d) * P.up.w; }
      } else {
        var s = sky(d) * P.up.w;
        if (specular && dot(d, sun) > SUN_COS) { s += P.sun_e.xyz * 2000.0; }
        out.light += beta * s;
      }
      break;
    }
    let p = o + d * t;
    if (depth == 0u) {
      out.albedo = albedo;
      out.normal = ns;
    }
    if (kind == LIGHT) {
      out.light += beta * albedo * 6.0;
      break;
    }
    if (kind == GLASS) {
      let f = clamp(schlick(vec3f(0.04), abs(dot(n, d))).x * 2.0, 0.12, 1.0);
      if (rnd() < f) { d = d - n * (2.0 * dot(d, n)); } else { beta *= mix(vec3f(0.55), albedo * 0.7, 0.35); }
      o = p + d * 1e-3;
      specular = true;
      bounce_pdf = -1.0;
      continue;
    }
    let a = max(rough * rough, 0.02);
    let f0 = mix(vec3f(0.04), albedo, metal);
    let diffuse = albedo * (1.0 - metal);
    let wo = -d;
    let p_spec = 0.25 + 0.75 * metal;
    if (!studio && !has_env) {
      let cs = dot(ns, sun);
      if (cs > 0.0 && dot(n, sun) > 0.0) {
        let f = basis(sun);
        let rad = sqrt(1.0 - SUN_COS * SUN_COS);
        let j1 = (rnd() - 0.5) * 2.0 * rad;
        let j2 = (rnd() - 0.5) * 2.0 * rad;
        let vis = visible(p + n * 1e-3, normalize(sun + f.t * j1 + f.b * j2));
        out.light += beta * vis * P.sun_e.xyz * bsdf(ns, wo, sun, a, f0, diffuse, p_spec).xyz * cs;
      }
    }
    if (has_env) {
      let u1 = rnd();
      let u2 = rnd();
      let row = pick(0u, P.env.y, u1);
      let col = pick(P.env.y + 1u + u32(row.x) * (P.env.x + 1u), P.env.x, u2);
      let phi = bitcast<f32>(P.env.z) + (0.5 - (col.x + col.y) / f32(P.env.x)) * TAU;
      let theta = (row.x + row.y) / f32(P.env.y) * PI;
      let wi = vec3f(sin(theta) * cos(phi), sin(theta) * sin(phi), cos(theta));
      let pe = env_pdf(wi);
      let ci = dot(ns, wi);
      if (pe > 1e-8 && ci > 0.0 && dot(n, wi) > 0.0) {
        let vis = visible(p + n * 1e-3, wi);
        let f = bsdf(ns, wo, wi, a, f0, diffuse, p_spec);
        out.light += beta * vis * env_eval(wi) * P.up.w * f.xyz * (ci * mis(pe, f.w) / pe);
      }
    }
    var wi: vec3f;
    // one coin, reused for the `specular` flag below, so the two can't disagree (#846/#43)
    let took_spec = rnd() < p_spec;
    if (took_spec) {
      let u1 = rnd();
      let ph = TAU * rnd();
      let th = atan(a * sqrt(u1 / max(1.0 - u1, 1e-6)));
      let f = basis(ns);
      let h = normalize(f.t * (sin(th) * cos(ph)) + f.b * (sin(th) * sin(ph)) + ns * cos(th));
      wi = d - h * (2.0 * dot(d, h));
    } else {
      let u1 = rnd();
      let ph = TAU * rnd();
      let f = basis(ns);
      wi = normalize(f.t * (sqrt(u1) * cos(ph)) + f.b * (sqrt(u1) * sin(ph)) + ns * sqrt(max(1.0 - u1, 0.0)));
    }
    let ci = dot(ns, wi);
    if (ci <= 0.0 || dot(n, wi) <= 0.0) { break; }
    let f = bsdf(ns, wo, wi, a, f0, diffuse, p_spec);
    if (f.w < 1e-8) { break; }
    beta *= f.xyz * (ci / f.w);
    bounce_pdf = f.w;
    specular = rough < 0.15 && took_spec;
    if (depth >= 3u) {
      let q = min(max(beta.x, max(beta.y, beta.z)), 0.95);
      if (rnd() > q) { break; }
      beta /= q;
    }
    o = p + n * 1e-3;
    d = wi;
  }
  return out;
}

@compute @workgroup_size(8, 4)
fn main(@builtin(global_invocation_id) id: vec3u) {
  let x = id.x;
  let y = P.job.x + id.y;
  if (x >= P.size.x || id.y >= P.job.y) { return; }
  let i = y * P.size.x + x;
  var light = vec4f(0.0);
  var albedo = vec3f(0.0);
  var normal = vec3f(0.0);
  for (var s = P.job.z; s < P.job.z + P.job.w; s++) {
    rng = mix32(i + mix32(s + mix32(P.size.w)));
    let px = (f32(x) + rnd()) / f32(P.size.x) * 2.0 - 1.0;
    let py = 1.0 - (f32(y) + rnd()) / f32(P.size.y) * 2.0;
    let path = trace(P.eye.xyz, normalize(P.fwd.xyz + P.right.xyz * (px * P.eye.w * P.fwd.w) + P.up.xyz * (py * P.eye.w)));
    let top = max(path.light.x, max(path.light.y, path.light.z));
    light += vec4f(path.light * select(1.0, 40.0 / top, top > 40.0), path.missed);
    albedo += path.albedo;
    normal += path.normal;
  }
  sums[3u * i] += light;
  sums[3u * i + 1u] += vec4f(albedo, 0.0);
  sums[3u * i + 2u] += vec4f(normal, 0.0);
}
