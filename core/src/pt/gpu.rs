//! The path tracer on the graphics card (gpu.wgsl), through Metal, DirectX 12 or Vulkan. It takes the scene `build_scene`
//! made and gives the sums `pass` gives, so everything after it (passes, denoiser, tone mapping) is the same.
//!
//! The processor stays in charge of what is right: a card is used only after it has drawn a small scene the way the
//! processor does (`agrees`), and whatever goes wrong (no card, a driver error, a scene too big for it) means the processor
//! does the work. `SKETCHCRAFT_GPU=0` turns it off.

use super::{Bvh, Kind, Mat, PtOpts, Scene, Sums, Texture, Tri, View};
use glam::{Vec3, Vec4};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Less work than this (pixels x samples) is done sooner than it is sent.
const WORTH_IT: usize = 60_000;
/// How long one piece of work should keep the card: it also draws the screen, and Windows stops a card busy for 2 seconds.
const PIECE: Duration = Duration::from_millis(60);
/// A piece that takes longer than this is given up on.
const GIVE_UP: Duration = Duration::from_secs(20);
/// How long the first render waits for the card before the processor starts without it.
const READY: Duration = Duration::from_secs(2);
const NONE: u32 = u32::MAX;
/// How many boxes the shader can put aside on its way down: its `stack`.
const STACK: usize = 64;

pub(super) struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    /// something went wrong: not used again in this run
    broken: Arc<AtomicBool>,
    /// one render at a time (and the rows x samples a piece holds, as last found)
    pace: Mutex<f64>,
}

/// A scene in the card's memory.
pub(super) struct Uploaded {
    nodes: wgpu::Buffer,
    tris: wgpu::Buffer,
    mats: wgpu::Buffer,
    texels: wgpu::Buffer,
    env: wgpu::Buffer,
    cdf: wgpu::Buffer,
}

/// The futures here are done when they are made (only a browser's take time).
fn now<T>(f: impl std::future::Future<Output = T>) -> T {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::yield_now();
    }
}

/// The card, once it has shown it can do this. The first call gets it ready, which is a fraction of a second on most
/// machines; some drivers take far longer over the shader, and until they are done the processor draws.
fn card() -> Option<&'static Gpu> {
    static CARD: OnceLock<Option<Gpu>> = OnceLock::new();
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        if std::env::var("SKETCHCRAFT_GPU").is_ok_and(|v| v == "0") {
            let _ = CARD.set(None);
            return;
        }
        let ready = || {
            // a driver may well panic on a machine nobody has tried: then there is no card
            let _ = CARD.set(std::panic::catch_unwind(|| Gpu::open().filter(Gpu::agrees)).ok().flatten());
        };
        if std::thread::Builder::new().name("graphics card".into()).spawn(ready).is_err() {
            let _ = CARD.set(None);
        }
        let t = Instant::now();
        while CARD.get().is_none() && t.elapsed() < READY && !crate::deadline::over() {
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    CARD.get()?.as_ref().filter(|g| !g.broken.load(Ordering::Relaxed))
}

/// `pass` on the card; None: the processor does it.
pub(super) fn pass(scene: &Scene, view: &View, o: &PtOpts, w: usize, h: usize, seed: u32, spp: u32) -> Option<Sums> {
    if w * h * (spp as usize) < WORTH_IT {
        return None;
    }
    let g = card()?;
    let up = scene.on_card.get_or_init(|| g.upload(scene)).as_ref()?;
    g.pass(scene, up, view, o, w, h, seed, spp)
}

/// Levels of boxes in boxes.
fn depth(b: &Bvh) -> usize {
    let (mut deepest, mut todo) = (0, vec![(0usize, 1usize)]);
    while let Some((i, d)) = todo.pop() {
        let Some(n) = b.nodes.get(i) else { continue };
        deepest = deepest.max(d);
        if n.count == 0 && n.start as usize > i {
            todo.extend([(n.start as usize, d + 1), (n.start as usize + 1, d + 1)]);
        }
    }
    deepest
}

fn bits(v: u32) -> f32 {
    f32::from_bits(v)
}
/// Plain numbers as bytes, as the card reads them.
fn bytes(v: &[[f32; 4]]) -> Vec<u8> {
    v.iter().flatten().flat_map(|x| x.to_bits().to_le_bytes()).collect()
}
fn v4(v: Vec3, w: f32) -> [f32; 4] {
    [v.x, v.y, v.z, w]
}

impl Gpu {
    fn open() -> Option<Gpu> {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::METAL | wgpu::Backends::DX12 | wgpu::Backends::VULKAN;
        desc.flags = wgpu::InstanceFlags::empty();
        let instance = wgpu::Instance::new(desc);
        let adapter = now(instance.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() })).ok()?;
        // a "card" that is a program on the processor is slower than ours
        if adapter.get_info().device_type == wgpu::DeviceType::Cpu {
            return None;
        }
        let limits = wgpu::Limits { max_buffer_size: adapter.limits().max_buffer_size, max_storage_buffer_binding_size: adapter.limits().max_storage_buffer_binding_size, ..Default::default() };
        let (device, queue) = now(adapter.request_device(&wgpu::DeviceDescriptor { label: Some("render"), required_limits: limits, ..Default::default() })).ok()?;
        let broken = Arc::new(AtomicBool::new(false));
        let (a, b) = (broken.clone(), broken.clone());
        device.on_uncaptured_error(Arc::new(move |_| a.store(true, Ordering::Relaxed)));
        device.set_device_lost_callback(move |_, _| b.store(true, Ordering::Relaxed));
        let source = wgpu::ShaderModuleDescriptor { label: Some("render"), source: wgpu::ShaderSource::Wgsl(include_str!("gpu.wgsl").into()) };
        // SAFETY: the shader is ours, every index in it comes from the tables `upload` makes (or is held to their size), and its
        // loops end. The checks this leaves out cost a good part of the time.
        let module = unsafe { device.create_shader_module_trusted(source, wgpu::ShaderRuntimeChecks::unchecked()) };
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some("render"), layout: None, module: &module, entry_point: Some("main"), compilation_options: Default::default(), cache: None });
        (!broken.load(Ordering::Relaxed)).then(|| Gpu { device, queue, pipeline, broken, pace: Mutex::new(0.0) })
    }

    fn buffer(&self, data: &[u8], usage: wgpu::BufferUsages) -> Option<wgpu::Buffer> {
        let size = data.len().max(16).next_multiple_of(16) as u64;
        if size > self.device.limits().max_storage_buffer_binding_size as u64 {
            return None;
        }
        let b = self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        self.queue.write_buffer(&b, 0, data);
        Some(b)
    }

    fn upload(&self, s: &Scene) -> Option<Uploaded> {
        if depth(&s.bvh) > STACK {
            return None;
        }
        let nodes: Vec<[f32; 4]> = s.bvh.nodes.iter().flat_map(|n| [v4(n.b.lo, bits(n.start)), v4(n.b.hi, bits(n.count))]).collect();
        let tris: Vec<[f32; 4]> = s.bvh.tris.iter().flat_map(|t| [v4(t.a, bits(t.mat)), v4(t.e1, 0.0), v4(t.e2, 0.0), v4(t.ns[0], 0.0), v4(t.ns[1], 0.0), v4(t.ns[2], 0.0), v4(t.tint[0], 0.0), v4(t.tint[1], 0.0), v4(t.tint[2], 0.0)]).collect();
        // the textures' places come after the materials (6 entries each) in the same table
        let first = s.mats.len() as u32 * 6;
        let tex = |i: Option<usize>| bits(i.map_or(NONE, |i| first + i as u32));
        let mut mats: Vec<[f32; 4]> = Vec::new();
        for m in &s.mats {
            let kind = match m.kind {
                Kind::Paint => 0,
                Kind::Metal => 1,
                Kind::Glass => 2,
                Kind::Light => 3,
            };
            let (i, tu, tv, origin, w, h) = m.tex.map_or((None, Vec3::X, Vec3::Y, Vec3::ZERO, 1.0, 1.0), |t| (Some(t.0), t.1, t.2, t.3, t.4, t.5));
            let maps = m.maps;
            mats.extend([
                v4(m.color, m.rough),
                [m.metal, bits(kind), tex(i), maps.map_or(0.0, |k| k.strength)],
                v4(tu, w),
                v4(tv, h),
                v4(origin, 0.0),
                [tex(maps.and_then(|k| k.rough)), tex(maps.and_then(|k| k.metal)), tex(maps.and_then(|k| k.normal)), 0.0],
            ]);
        }
        let mut at = 0u32;
        let mut texels: Vec<u8> = Vec::new();
        for t in &s.textures {
            mats.push([bits(at), bits(t.w as u32), bits(t.h as u32), 0.0]);
            at = at.checked_add(t.px.len() as u32)?;
            let part = |v: f32| (v.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16;
            texels.extend(t.px.iter().flat_map(|c| [part(c.x), part(c.y), part(c.z), 0]).flat_map(u16::to_le_bytes));
        }
        let (env, cdf) = s.env.as_ref().map_or((vec![], vec![]), |e| {
            let (px, cdf) = e.tables();
            (px.iter().map(|c| v4(*c, 0.0)).collect(), cdf.iter().flat_map(|v| v.to_le_bytes()).collect())
        });
        let st = wgpu::BufferUsages::STORAGE;
        let up = Uploaded { nodes: self.buffer(&bytes(&nodes), st)?, tris: self.buffer(&bytes(&tris), st)?, mats: self.buffer(&bytes(&mats), st)?, texels: self.buffer(&texels, st)?, env: self.buffer(&bytes(&env), st)?, cdf: self.buffer(&cdf, st)? };
        (!self.broken.load(Ordering::Relaxed)).then_some(up)
    }

    /// Wait for what was sent; false when the card is not to be trusted any more.
    fn wait(&self) -> bool {
        let fine = self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: Some(GIVE_UP) }).is_ok();
        if !fine {
            self.broken.store(true, Ordering::Relaxed);
        }
        !self.broken.load(Ordering::Relaxed)
    }

    #[allow(clippy::too_many_arguments)]
    fn pass(&self, s: &Scene, up: &Uploaded, v: &View, o: &PtOpts, w: usize, h: usize, seed: u32, spp: u32) -> Option<Sums> {
        let mut pace = self.pace.lock().unwrap_or_else(|e| e.into_inner());
        let size = (w * h * 48) as u64;
        if size > self.device.limits().max_storage_buffer_binding_size as u64 {
            return None;
        }
        let make = |usage| self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage, mapped_at_creation: false });
        let sums = make(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC);
        let back = make(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST);
        let params = self.buffer(&[0; 160], wgpu::BufferUsages::UNIFORM)?;
        let parts = [&params, &up.nodes, &up.tris, &up.mats, &up.texels, &up.env, &up.cdf, &sums];
        let entries: Vec<_> = parts.iter().enumerate().map(|(i, b)| wgpu::BindGroupEntry { binding: i as u32, resource: b.as_entire_binding() }).collect();
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.pipeline.get_bind_group_layout(0), entries: &entries });
        let (ew, eh, rotation, strength) = s.env.as_ref().map_or((0, 0, 0.0, 0.0), |e| e.shape());
        let flag = |b: bool| if b { 1.0 } else { 0.0 };
        let fixed = [v4(v.eye, v.tan), v4(v.fwd, v.aspect), v4(v.right, s.ground_z), v4(v.up, s.sky_strength), v4(s.sun, flag(s.studio)), v4(s.sun_color * s.sun_strength, flag(s.ground)), v4(s.ground_color, strength), [w as u32, h as u32, o.bounces.max(1), seed].map(bits)];
        // pieces: some rows of one sample, or whole samples of the picture, as many as `PIECE` allows
        let (mut y, mut sample) = (0usize, 0u32);
        if *pace <= 0.0 {
            *pace = 20_000.0;
        }
        while sample < spp {
            if crate::deadline::over() {
                break;
            }
            let whole = ((*pace / (w * h) as f64) as u32).clamp(1, spp - sample);
            let rows = if y == 0 && *pace >= (w * h) as f64 { h } else { ((*pace / w as f64) as usize).max(4).min(h - y) };
            let samples = if rows == h { whole } else { 1 };
            let mut p = fixed.to_vec();
            p.push([y as u32, rows as u32, sample, samples].map(bits));
            p.push([ew as u32, eh as u32, rotation.to_bits(), s.bvh.tris.len() as u32].map(bits));
            self.queue.write_buffer(&params, 0, &bytes(&p));
            let t = Instant::now();
            let mut enc = self.device.create_command_encoder(&Default::default());
            {
                let mut c = enc.begin_compute_pass(&Default::default());
                c.set_pipeline(&self.pipeline);
                c.set_bind_group(0, &group, &[]);
                c.dispatch_workgroups((w as u32).div_ceil(8), (rows as u32).div_ceil(4), 1);
            }
            self.queue.submit([enc.finish()]);
            if !self.wait() {
                return None;
            }
            // the next piece: what would take `PIECE` at this speed (not more than 4 times this one: rows differ)
            let did = (w * rows) as f64 * samples as f64;
            *pace = (did * PIECE.as_secs_f64() / t.elapsed().as_secs_f64().max(1e-4)).clamp(did / 8.0, did * 4.0).clamp(1_000.0, 1e9);
            y += rows;
            if y >= h {
                (y, sample) = (0, sample + samples);
            }
        }
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_buffer_to_buffer(&sums, 0, &back, 0, size);
        self.queue.submit([enc.finish()]);
        let mapped = Arc::new(AtomicBool::new(false));
        let m = mapped.clone();
        back.slice(..).map_async(wgpu::MapMode::Read, move |r| m.store(r.is_ok(), Ordering::Relaxed));
        if !self.wait() || !mapped.load(Ordering::Relaxed) {
            return None;
        }
        let data = back.slice(..).get_mapped_range().ok()?;
        let px: Vec<Vec4> = data.chunks_exact(16).map(|b| Vec4::from_array(std::array::from_fn(|i| f32::from_le_bytes([b[4 * i], b[4 * i + 1], b[4 * i + 2], b[4 * i + 3]])))).collect();
        // a number that is none would spread over the picture
        let sane = |v: Vec4| if v.is_finite() { v } else { Vec4::ZERO };
        let part = |k: usize| px.iter().skip(k).step_by(3).map(|v| sane(*v).truncate()).collect();
        Some((part(0), part(1), part(2), px.iter().step_by(3).map(|v| sane(*v).w).collect()))
    }

    /// Does the card draw what the processor draws? A small scene with every kind of material, drawn by both.
    fn agrees(&self) -> bool {
        let s = check_scene();
        let (w, h, spp) = (48usize, 32usize, 96u32);
        let o = PtOpts { width: w as u32, height: h as u32, bounces: 5, ..Default::default() };
        let v = View::of(&o, w, h);
        let Some(up) = self.upload(&s) else { return false };
        let Some(ours) = self.pass(&s, &up, &v, &o, w, h, 1, spp) else { return false };
        let theirs = super::pass_on_processor(&s, &v, &o, w, h, 2, spp);
        // blocks of 8 x 8: thousands of samples each, so what is left of the grain is small
        let k = 1.0 / spp as f32;
        let mut off = 0.0f32;
        for (by, bx) in (0..h).step_by(8).flat_map(|y| (0..w).step_by(8).map(move |x| (y, x))) {
            let mean = |p: &[Vec3]| (0..64).map(|i| p[(by + i / 8) * w + bx + i % 8] * k).sum::<Vec3>() / 64.0;
            for (a, b) in [(&ours.0, &theirs.0), (&ours.1, &theirs.1), (&ours.2, &theirs.2)] {
                off += (mean(a) - mean(b)).abs().element_sum() / 3.0;
            }
        }
        off / ((w * h / 64) as f32) < 0.05
    }
}

/// A floor, a textured wall, a metal one, a lamp and a pane of glass.
fn check_scene() -> Scene {
    let quad = |a: [f32; 3], e1: [f32; 3], e2: [f32; 3], mat: u32| {
        let (a, e1, e2) = (Vec3::from(a), Vec3::from(e1), Vec3::from(e2));
        let n = e1.cross(e2).normalize();
        [Tri::flat(a, e1, e1 + e2, n, mat), Tri::flat(a, e1 + e2, e2, n, mat)]
    };
    let mat = |kind, color: [f32; 3], rough, metal| Mat { kind, color: color.into(), rough, metal, tex: None, maps: None };
    // the floor has soft corners and a vertex-colour tint, so the card's blending of both is compared too
    let soft = |mut t: Tri| {
        if t.mat == 0 {
            t.ns = [t.n, (t.n + Vec3::new(0.5, 0.2, 0.0)).normalize(), (t.n + Vec3::new(-0.2, 0.5, 0.0)).normalize()];
            t.tint = [Vec3::ONE, Vec3::new(1.0, 0.4, 0.4), Vec3::new(0.5, 0.8, 1.0)];
        }
        t
    };
    let mut wall = mat(Kind::Paint, [0.5; 3], 0.6, 0.0);
    wall.tex = Some((0, Vec3::Y, Vec3::Z, Vec3::ZERO, 1.5, 1.0));
    Scene {
        studio: false,
        bvh: Bvh::build(
            [
                quad([-3.0, -3.0, 0.0], [6.0, 0.0, 0.0], [0.0, 6.0, 0.0], 0),
                quad([-3.0, -3.0, 0.0], [0.0, 6.0, 0.0], [0.0, 0.0, 4.0], 1),
                quad([-3.0, 3.0, 0.0], [6.0, 0.0, 0.0], [0.0, 0.0, 3.0], 2),
                quad([0.5, 0.5, 0.0], [2.0, 0.0, 0.0], [0.0, 0.0, 2.0], 3),
                quad([-2.0, 0.0, 1.0], [0.6, 0.0, 0.0], [0.0, 0.6, 0.0], 4),
            ]
            .concat()
            .into_iter()
            .map(soft)
            .collect(),
        ),
        mats: vec![mat(Kind::Paint, [0.7, 0.4, 0.3], 0.8, 0.0), wall, mat(Kind::Metal, [0.8, 0.7, 0.5], 0.3, 1.0), mat(Kind::Glass, [0.6, 0.7, 0.8], 0.1, 0.0), mat(Kind::Light, [1.0, 0.9, 0.7], 0.6, 0.0)],
        textures: vec![Texture { w: 2, h: 2, px: vec![Vec3::new(0.8, 0.1, 0.1), Vec3::new(0.1, 0.8, 0.1), Vec3::new(0.1, 0.1, 0.8), Vec3::splat(0.6)] }],
        ground_z: -0.01,
        sun: Vec3::new(0.5, -0.6, 0.7).normalize(),
        sun_strength: 2.4,
        sun_color: Vec3::new(1.0, 0.94, 0.86),
        sky_strength: 1.0,
        ground: true,
        ground_color: Vec3::splat(0.3),
        env: None,
        on_card: OnceLock::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hdri::{EnvMap, Hdr};
    use crate::render::CameraSpec;

    /// Off by how much, on average over blocks of 16 x 16 pixels, as a share of the picture's own brightness.
    fn off(a: &[Vec3], b: &[Vec3], w: usize, h: usize, spp: (u32, u32)) -> f32 {
        let (mut diff, mut all) = (0.0, 0.0);
        for (by, bx) in (0..h).step_by(16).flat_map(|y| (0..w).step_by(16).map(move |x| (y, x))) {
            let mean = |p: &[Vec3], spp: u32| (0..256).map(|i| p[(by + i / 16) * w + bx + i % 16] / spp as f32).sum::<Vec3>() / 256.0;
            let (a, b) = (mean(a, spp.0), mean(b, spp.1));
            diff += (a - b).abs().element_sum();
            all += b.element_sum();
        }
        diff / all
    }

    /// The card and the processor draw the same light, albedo and normals, in every kind of scene (#43). Says nothing where
    /// there is no card (CI): renders are the processor's there.
    #[test]
    fn the_card_draws_what_the_processor_draws() {
        let Some(g) = card() else { return println!("no graphics card here: not compared") };
        let (w, h) = (160usize, 112usize);
        let mut o = PtOpts { width: w as u32, height: h as u32, bounces: 6, ..Default::default() };
        o.camera = CameraSpec { eye: [2.8, -2.6, 2.2], target: [-0.8, 1.0, 0.8], fov: 60.0 };
        let sun = check_scene();
        let studio = Scene { studio: true, ..check_scene() };
        // a dark sky with one bright patch, turned
        let px = (0..64 * 32).map(|i| if (20..24).contains(&(i % 64)) && (6..9).contains(&(i / 64)) { Vec3::new(60.0, 50.0, 40.0) } else { Vec3::new(0.2, 0.3, 0.5) }).collect();
        let hdri = Scene { env: Some(EnvMap::new(Hdr { w: 64, h: 32, px }, 40.0, 1.3)), ..check_scene() };
        for (name, s) in [("sun and sky", sun), ("studio", studio), ("HDRI", hdri)] {
            let v = View::of(&o, w, h);
            let up = g.upload(&s).expect("sent");
            let (on_card, on_processor) = (g.pass(&s, &up, &v, &o, w, h, 1, 256).expect("drawn"), super::super::pass_on_processor(&s, &v, &o, w, h, 2, 256));
            let again = super::super::pass_on_processor(&s, &v, &o, w, h, 3, 256);
            let d = |a: &[Vec3], b: &[Vec3]| off(a, b, w, h, (256, 256));
            let (light, noise) = (d(&on_card.0, &on_processor.0), d(&again.0, &on_processor.0));
            println!("{name}: light off by {:.2}% (two runs of the processor: {:.2}%), albedo {:.2}%, normals {:.2}%", light * 100.0, noise * 100.0, d(&on_card.1, &on_processor.1) * 100.0, d(&on_card.2, &on_processor.2).abs() * 100.0);
            assert!(light < noise * 1.6 + 0.003, "{name}: {light} with {noise} of grain");
            assert!(d(&on_card.1, &on_processor.1) < 0.01, "{name}: albedo");
            let seen = |m: &[f32]| m.iter().sum::<f32>() / (w * h * 256) as f32;
            assert!((seen(&on_card.3) - seen(&on_processor.3)).abs() < 0.002, "{name}: sky");
        }
    }
}
