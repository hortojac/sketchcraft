//! HDRI lighting (#44): an equirectangular Radiance (.hdr, RGBE) picture the renders light the model with, in place of the
//! plain sky.
//!
//! - a small reader for the format (new run-length scanlines, and flat ones); `.exr` is not read (it needs a heavy
//!   dependency): convert it to .hdr first
//! - `EnvMap`: the picture as a light the path tracer can ask "what do you send from this direction" and "pick me a
//!   direction that carries most of the light" (importance sampling by brightness, weighted by the picture's stretch
//!   toward the poles)
//!
//! The picture maps the way Blender's world does (so a render here and one from Blender agree): +Z is up, the middle of
//! the picture looks toward +X, and the picture runs to the left as you turn counter-clockwise seen from above. `rotation`
//! turns the picture counter-clockwise about Z.

use anyhow::{bail, Context, Result};
use glam::Vec3;

/// The most bytes of a .hdr file taken (it is kept in the model as base64 text).
pub const MAX_FILE_BYTES: usize = 16 << 20;
/// The largest picture read, in pixels: a "4K" HDRI is 4096 x 2048.
pub const MAX_WIDTH: usize = 4096;
pub const MAX_HEIGHT: usize = 2048;
/// An equirectangular picture is twice as wide as it is tall; this much either way is allowed.
const ASPECT_SLACK: f32 = 0.1;
/// The path tracer keeps the picture no wider than this (a 2K map is 2M pixels, 24 MB).
pub const TRACE_WIDTH: usize = 2048;
/// Strength range of the light (1 as drawn).
pub const MAX_STRENGTH: f32 = 20.0;
/// What the generic refusal says: the real reason is in the message, never a file path.
const FORMAT_HINT: &str = "an HDRI must be a Radiance .hdr picture (RGBE), equirectangular (twice as wide as tall), up to 4096 x 2048";

/// A picture as linear colour, top row first.
pub struct Hdr {
    pub w: usize,
    pub h: usize,
    pub px: Vec<Vec3>,
}

/// The size of the picture in a .hdr file's header, checking the format on the way.
pub fn dimensions(bytes: &[u8]) -> Result<(usize, usize, usize)> {
    let mut pos = 0usize;
    let line = |pos: &mut usize| -> Result<&[u8]> {
        let rest = bytes.get(*pos..).filter(|r| !r.is_empty()).context("the picture ends in its header")?;
        // a header is short: never look further than a line's worth
        let end = rest.iter().take(1024).position(|&b| b == b'\n').context("a header line that never ends")?;
        *pos += end + 1;
        Ok(&rest[..end])
    };
    let magic = line(&mut pos)?;
    if !(magic.starts_with(b"#?RADIANCE") || magic.starts_with(b"#?RGBE")) {
        bail!("{FORMAT_HINT}");
    }
    let mut rgbe = false;
    for _ in 0..64 {
        let l = line(&mut pos)?;
        if l.is_empty() {
            let size = line(&mut pos)?;
            let text = std::str::from_utf8(size).map_err(|_| anyhow::anyhow!("{FORMAT_HINT}"))?;
            let p: Vec<&str> = text.split_whitespace().collect();
            // the usual orientation only: rows top to bottom, pixels left to right
            let (h, w) = match p.as_slice() {
                ["-Y", h, "+X", w] => (h.parse::<usize>(), w.parse::<usize>()),
                _ => bail!("{FORMAT_HINT}"),
            };
            let (h, w) = (h.map_err(|_| anyhow::anyhow!("{FORMAT_HINT}"))?, w.map_err(|_| anyhow::anyhow!("{FORMAT_HINT}"))?);
            if !rgbe {
                bail!("{FORMAT_HINT}");
            }
            return Ok((w, h, pos));
        }
        if l.starts_with(b"FORMAT=") {
            rgbe = l == b"FORMAT=32-bit_rle_rgbe";
        }
    }
    bail!("{FORMAT_HINT}")
}

/// Read a .hdr file: its pixels as linear colour.
/// `dimensions`, and they are ones this build takes: nothing is made room for before this has been asked.
pub fn size(bytes: &[u8]) -> Result<(usize, usize, usize)> {
    let (w, h, pos) = dimensions(bytes)?;
    if w == 0 || h == 0 || w > MAX_WIDTH || h > MAX_HEIGHT {
        bail!("that HDRI is {w} x {h} pixels; {FORMAT_HINT}");
    }
    Ok((w, h, pos))
}

pub fn parse(bytes: &[u8]) -> Result<Hdr> {
    if bytes.len() > MAX_FILE_BYTES {
        bail!("that HDRI file is over {} MB", MAX_FILE_BYTES >> 20);
    }
    let (w, h, mut pos) = size(bytes)?;
    let ratio = w as f32 / (2 * h) as f32;
    if (ratio - 1.0).abs() > ASPECT_SLACK {
        bail!("that HDRI is {w} x {h} pixels; {FORMAT_HINT}");
    }
    let mut px = Vec::with_capacity(w * h);
    let mut scan = vec![[0u8; 4]; w];
    for _ in 0..h {
        read_scanline(bytes, &mut pos, &mut scan)?;
        px.extend(scan.iter().map(|&e| rgbe_to_linear(e)));
    }
    Ok(Hdr { w, h, px })
}

fn rgbe_to_linear(e: [u8; 4]) -> Vec3 {
    if e[3] == 0 {
        return Vec3::ZERO;
    }
    let f = 2f32.powi(e[3] as i32 - 136);
    Vec3::new(e[0] as f32, e[1] as f32, e[2] as f32) * f
}

fn read_scanline(bytes: &[u8], pos: &mut usize, out: &mut [[u8; 4]]) -> Result<()> {
    let w = out.len();
    let eof = || anyhow::anyhow!("the HDRI picture ends early");
    let head = bytes.get(*pos..*pos + 4).ok_or_else(eof)?;
    // new run-length scanline: 2, 2, width high byte, width low byte, then each of the four channels run-length coded
    if (8..32768).contains(&w) && head[0] == 2 && head[1] == 2 && head[2] & 0x80 == 0 {
        if ((head[2] as usize) << 8 | head[3] as usize) != w {
            bail!("a scanline of the HDRI has the wrong width");
        }
        *pos += 4;
        for ch in 0..4 {
            let mut x = 0;
            while x < w {
                let n = *bytes.get(*pos).ok_or_else(eof)? as usize;
                *pos += 1;
                if n > 128 {
                    let run = n - 128;
                    let v = *bytes.get(*pos).ok_or_else(eof)?;
                    *pos += 1;
                    if x + run > w {
                        bail!("a scanline of the HDRI runs past its width");
                    }
                    out[x..x + run].iter_mut().for_each(|p| p[ch] = v);
                    x += run;
                } else {
                    if n == 0 || x + n > w {
                        bail!("a scanline of the HDRI runs past its width");
                    }
                    let src = bytes.get(*pos..*pos + n).ok_or_else(eof)?;
                    out[x..x + n].iter_mut().zip(src).for_each(|(p, &v)| p[ch] = v);
                    *pos += n;
                    x += n;
                }
            }
        }
        return Ok(());
    }
    // flat scanline: four bytes a pixel
    let flat = bytes.get(*pos..*pos + 4 * w).ok_or_else(eof)?;
    for (p, c) in out.iter_mut().zip(flat.chunks_exact(4)) {
        *p = [c[0], c[1], c[2], c[3]];
    }
    *pos += 4 * w;
    Ok(())
}

/// The bytes of a .hdr file sent as a data: URL or as plain base64, held to `MAX_FILE_BYTES` before they are decoded.
pub fn decode_data(data: &str) -> Result<Vec<u8>> {
    use base64::Engine as _;
    let b64 = data.split_once(";base64,").map_or(data, |(_, b)| b).trim();
    if b64.len() / 4 * 3 > MAX_FILE_BYTES + 3 {
        bail!("that HDRI file is over {} MB", MAX_FILE_BYTES >> 20);
    }
    base64::engine::general_purpose::STANDARD.decode(b64).map_err(|_| anyhow::anyhow!("an HDRI is sent as base64 text"))
}

/// A picture made ready to light a render.
pub struct EnvMap {
    w: usize,
    h: usize,
    px: Vec<Vec3>,
    /// radians the picture is turned counter-clockwise about Z
    rotation: f32,
    strength: f32,
    /// cumulative brightness by row, then by pixel within each row (both end at their total): what `sample` picks from
    marginal: Vec<f32>,
    conditional: Vec<f32>,
}

fn luminance(c: Vec3) -> f32 {
    0.2126 * c.x + 0.7152 * c.y + 0.0722 * c.z
}

impl EnvMap {
    /// From a picture: reduced to `TRACE_WIDTH` wide if it is wider, with its brightness table built.
    pub fn new(hdr: Hdr, rotation_degrees: f32, strength: f32) -> EnvMap {
        let (mut w, mut h, mut px) = (hdr.w, hdr.h, hdr.px);
        while w > TRACE_WIDTH && w % 2 == 0 && h % 2 == 0 {
            // average each 2 x 2 block
            let (nw, nh) = (w / 2, h / 2);
            let mut small = Vec::with_capacity(nw * nh);
            for y in 0..nh {
                for x in 0..nw {
                    let i = 2 * y * w + 2 * x;
                    small.push((px[i] + px[i + 1] + px[i + w] + px[i + w + 1]) * 0.25);
                }
            }
            (w, h, px) = (nw, nh, small);
        }
        let mut marginal = Vec::with_capacity(h + 1);
        let mut conditional = Vec::with_capacity(h * (w + 1));
        marginal.push(0.0);
        let mut mean = 0.0;
        for c in &px {
            mean += luminance(*c);
        }
        // a little weight everywhere, so a dark spot can still be asked for (and no direction has no chance)
        let floor = (mean / px.len().max(1) as f32).max(1e-6) * 1e-3;
        for y in 0..h {
            let sin = ((y as f32 + 0.5) / h as f32 * std::f32::consts::PI).sin();
            let mut row = 0.0;
            conditional.push(0.0);
            for x in 0..w {
                row += (luminance(px[y * w + x]).max(0.0) + floor) * sin;
                conditional.push(row);
            }
            marginal.push(marginal[y] + row);
        }
        EnvMap { w, h, px, rotation: rotation_degrees.to_radians(), strength, marginal, conditional }
    }

    /// (width, height, rotation, strength), and the pixels with the brightness table (by row, then by pixel in each row), for
    /// the graphics card's copy of `eval`, `sample` and `pdf`.
    #[cfg_attr(any(target_arch = "wasm32", target_os = "android"), allow(dead_code))]
    pub(crate) fn shape(&self) -> (usize, usize, f32, f32) {
        (self.w, self.h, self.rotation, self.strength)
    }
    #[cfg_attr(any(target_arch = "wasm32", target_os = "android"), allow(dead_code))]
    pub(crate) fn tables(&self) -> (&[Vec3], Vec<f32>) {
        (&self.px, [&self.marginal[..], &self.conditional].concat())
    }

    /// The picture's coordinates (u across, 0..1; v down from straight up, 0..1) of a direction.
    fn uv(&self, d: Vec3) -> (f32, f32) {
        let u = 0.5 - (d.y.atan2(d.x) - self.rotation) / std::f32::consts::TAU;
        let v = d.z.clamp(-1.0, 1.0).acos() / std::f32::consts::PI;
        (u - u.floor(), v)
    }

    /// The light from direction `d` (unit): the picture's pixel there, the very value `sample` and `pdf` work with, so that
    /// sampling the light and sampling a bounce can be weighed against each other.
    pub fn eval(&self, d: Vec3) -> Vec3 {
        let (u, v) = self.uv(d);
        let x = ((u * self.w as f32) as usize).min(self.w - 1);
        let y = ((v * self.h as f32) as usize).min(self.h - 1);
        self.px[y * self.w + x] * self.strength
    }

    /// The light as the camera sees it: smoothly between pixels (a low-resolution picture shows no blocks behind the model).
    pub fn eval_smooth(&self, d: Vec3) -> Vec3 {
        let (u, v) = self.uv(d);
        let (fx, fy) = (u * self.w as f32 - 0.5, (v * self.h as f32 - 0.5).clamp(0.0, (self.h - 1) as f32));
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let at = |x: f32, y: f32| self.px[(y as usize).min(self.h - 1) * self.w + (x.rem_euclid(self.w as f32) as usize).min(self.w - 1)];
        let top = at(x0, y0).lerp(at(x0 + 1.0, y0), tx);
        let bottom = at(x0, y0 + 1.0).lerp(at(x0 + 1.0, y0 + 1.0), tx);
        top.lerp(bottom, ty) * self.strength
    }

    /// A direction chosen in proportion to the light it carries, with the light from it and the chance (per steradian)
    /// it was chosen with.
    pub fn sample(&self, u1: f32, u2: f32) -> (Vec3, Vec3, f32) {
        // the entry `t` (0..1) of the way through the table falls in, and how far through that entry it is
        let pick = |cdf: &[f32], t: f32| -> (usize, f32) {
            let target = t * cdf[cdf.len() - 1];
            let i = cdf.partition_point(|&c| c <= target).clamp(1, cdf.len() - 1) - 1;
            (i, ((target - cdf[i]) / (cdf[i + 1] - cdf[i]).max(1e-20)).clamp(0.0, 1.0))
        };
        let (y, fy) = pick(&self.marginal, u1);
        let row = &self.conditional[y * (self.w + 1)..(y + 1) * (self.w + 1)];
        let (x, fx) = pick(row, u2);
        let (u, v) = ((x as f32 + fx) / self.w as f32, (y as f32 + fy) / self.h as f32);
        let phi = self.rotation + (0.5 - u) * std::f32::consts::TAU;
        let theta = v * std::f32::consts::PI;
        let d = Vec3::new(theta.sin() * phi.cos(), theta.sin() * phi.sin(), theta.cos());
        (d, self.eval(d), self.pdf(d))
    }

    /// The chance per steradian that `sample` picks direction `d`.
    pub fn pdf(&self, d: Vec3) -> f32 {
        let (u, v) = self.uv(d);
        let x = ((u * self.w as f32) as usize).min(self.w - 1);
        let y = ((v * self.h as f32) as usize).min(self.h - 1);
        let row_total = self.marginal[y + 1] - self.marginal[y];
        let row = &self.conditional[y * (self.w + 1)..(y + 1) * (self.w + 1)];
        let pixel = row[x + 1] - row[x];
        let all = self.marginal[self.h];
        let sin = (v * std::f32::consts::PI).sin().max(1e-4);
        if all <= 0.0 || row_total <= 0.0 {
            return 0.0;
        }
        // chance of the pixel, then per unit of picture area, then per steradian (the picture is 2 pi by pi radians)
        let chance = pixel / all;
        chance * (self.w * self.h) as f32 / (2.0 * std::f32::consts::PI * std::f32::consts::PI * sin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A .hdr file of `w` x `h`, flat scanlines, every pixel `px`.
    fn flat_file(w: usize, h: usize, px: impl Fn(usize, usize) -> [u8; 4]) -> Vec<u8> {
        let mut f = format!("#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y {h} +X {w}\n").into_bytes();
        for y in 0..h {
            for x in 0..w {
                f.extend_from_slice(&px(x, y));
            }
        }
        f
    }

    #[test]
    fn reads_flat_and_run_length_files() {
        let hdr = parse(&flat_file(16, 8, |_, _| [128, 64, 32, 129])).unwrap();
        assert_eq!((hdr.w, hdr.h), (16, 8));
        // mantissa / 256 * 2^(exponent - 128): 128 at exponent 129 is 1.0
        assert!((hdr.px[0].x - 1.0).abs() < 1e-5 && (hdr.px[0].y - 0.5).abs() < 1e-5);
        // the same picture run-length coded: each scanline is 2,2,w, then four runs
        let mut f = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 8 +X 16\n".to_vec();
        for _ in 0..8 {
            f.extend_from_slice(&[2, 2, 0, 16]);
            for v in [128u8, 64, 32, 129] {
                f.extend_from_slice(&[128 + 16, v]);
            }
        }
        let rle = parse(&f).unwrap();
        assert_eq!(rle.px, hdr.px);
    }

    #[test]
    fn refuses_what_is_not_a_usable_hdri() {
        assert!(parse(b"GIF89a").is_err());
        assert!(parse(&flat_file(16, 16, |_, _| [1, 1, 1, 128])).is_err(), "not twice as wide as tall");
        assert!(parse(&flat_file(8192, 4096, |_, _| [1, 1, 1, 128])).is_err(), "too big");
        // a header that promises more picture than the file holds
        let mut cut = flat_file(16, 8, |_, _| [1, 1, 1, 128]);
        cut.truncate(cut.len() - 10);
        assert!(parse(&cut).is_err());
        // a run that goes past the scanline
        let mut f = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 8 +X 16\n".to_vec();
        f.extend_from_slice(&[2, 2, 0, 16, 128 + 100, 1]);
        assert!(parse(&f).is_err());
        assert!(decode_data("data:application/octet-stream;base64,!!!").is_err());
    }

    /// A picture dark everywhere but a bright patch near the top of the sky, straight ahead (+X).
    fn sun_patch() -> EnvMap {
        let hdr = parse(&flat_file(64, 32, |x, y| if (30..34).contains(&x) && (6..9).contains(&y) { [255, 255, 255, 140] } else { [80, 80, 80, 120] })).unwrap();
        EnvMap::new(hdr, 0.0, 1.0)
    }

    #[test]
    fn sampling_finds_the_bright_patch_and_pdf_matches() {
        let env = sun_patch();
        let (mut hits, n) = (0, 2000);
        for i in 0..n {
            let (d, l, pdf) = env.sample((i as f32 + 0.5) / n as f32, ((i * 7919) % n) as f32 / n as f32 + 0.0003);
            assert!((d.length() - 1.0).abs() < 1e-3 && pdf > 0.0 && l.x > 0.0);
            assert!((pdf - env.pdf(d)).abs() < 1e-3 * pdf.max(1.0), "the pdf it reports is the pdf it has");
            if l.x > 10.0 {
                hits += 1;
            }
        }
        assert!(hits > n / 2, "most samples go to the bright patch: {hits} of {n}");
        // looking toward +X at about 48 degrees above the horizon is the patch; the opposite way is dim
        let up = 0.83f32;
        let ahead = Vec3::new(up.cos(), 0.0, up.sin());
        assert!(env.eval(ahead).x > 10.0 && env.eval(-ahead).x < 1.0);
    }

    #[test]
    fn pdf_integrates_to_one_over_the_sphere() {
        let env = sun_patch();
        let (n, mut total) = (200, 0.0f64);
        for i in 0..n {
            for j in 0..2 * n {
                let theta = (i as f32 + 0.5) / n as f32 * std::f32::consts::PI;
                let phi = (j as f32 + 0.5) / (2 * n) as f32 * std::f32::consts::TAU;
                let d = Vec3::new(theta.sin() * phi.cos(), theta.sin() * phi.sin(), theta.cos());
                total += (env.pdf(d) * theta.sin()) as f64;
            }
        }
        let area = (std::f32::consts::PI / n as f32 * std::f32::consts::TAU / (2 * n) as f32) as f64;
        assert!((total * area - 1.0).abs() < 0.03, "{}", total * area);
    }

    #[test]
    fn rotation_turns_the_picture_counter_clockwise() {
        let hdr = parse(&flat_file(64, 32, |x, y| if (30..34).contains(&x) && (14..18).contains(&y) { [255, 255, 255, 140] } else { [10, 10, 10, 120] })).unwrap();
        let env = EnvMap::new(hdr, 90.0, 1.0);
        // the patch started at +X; turned a quarter turn counter-clockwise it is at +Y
        assert!(env.eval(Vec3::Y).x > env.eval(Vec3::X).x * 10.0);
    }
}
