//! Render the animation as a video (#412): every frame of the range, posed at its time and drawn with the photoreal path
//! tracer through the keyed camera (or from one fixed camera when it has no keys), then joined into an H.264 .mp4 with ffmpeg.
//!
//! It is a job that runs while the app goes on: `anim_render` starts it, `anim_render_status` reports how many frames
//! are done (and the latest one, small, as a preview), `anim_render_stop` ends it. One job at a time. Nothing in it
//! touches the model: each frame is a posed copy (`anim::posed`), which is dropped when the frame is drawn.
//!
//! Frames go to a private temp folder as they finish. The .mp4 is made there and only moved to the person's file once
//! it is whole, so a stopped or failed render never leaves a half video behind. When ffmpeg isn't installed the frames
//! stay in the folder, and `anim_render_frames` saves them as PNGs.
//!
//! It starts a program (ffmpeg) and writes files, so it is the person's own command, like `anim_export`.

use crate::model::Model;
use crate::pt::PtOpts;
use anyhow::{anyhow, bail, Result};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// The most frames one video may have (a minute at 60 fps).
pub const MAX_FRAMES: usize = 3600;
/// The longest side of the preview picture.
const PREVIEW_SIDE: u32 = 640;

/// What `anim_render` needs.
pub struct Params {
    pub model: Model,
    /// where the .mp4 goes
    pub path: String,
    /// the frames to draw, numbered as the Animate tab does (frame k is at `k / fps` seconds)
    pub start: usize,
    pub end: usize,
    pub fps: f64,
    pub opts: PtOpts,
    /// stay with `opts.camera` even when the camera has keys
    pub fixed_camera: bool,
}

#[derive(Default, Clone, Debug)]
pub struct State {
    pub done: usize,
    pub total: usize,
    pub stage: String,
    pub finished: bool,
    pub stopped: bool,
    pub error: Option<String>,
    pub ffmpeg_missing: bool,
    pub saved: Option<String>,
    pub seconds_of_video: f64,
    /// the newest finished frame: its number in this render (1 for the first), as a small PNG
    pub preview: Option<(usize, Vec<u8>)>,
}

pub struct VideoJob {
    pub state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    dir: Arc<crate::safety::TempDir>,
    pub started: crate::clock::Instant,
    pub path: String,
}

impl Drop for VideoJob {
    fn drop(&mut self) {
        // a render replaced (or the app closing) ends the work; the folder goes when the last holder lets go of it
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// The frame range as a count, or why it can't be drawn.
pub fn frame_count(start: usize, end: usize) -> Result<usize> {
    if end < start {
        bail!("the last frame ({end}) comes before the first ({start})");
    }
    // the range can come from a file, so it may be as wide as a number goes
    let n = (end - start).saturating_add(1);
    if n > MAX_FRAMES {
        bail!("that's {n} frames; the most is {MAX_FRAMES} (shorten the range or lower the frame rate)");
    }
    Ok(n)
}

/// The model as frame `k` (at `k / fps` seconds, as the Animate tab counts frames) shows it, turned so flat figures face the camera, ready to draw.
pub fn frame_model(m: &Model, fps: f64, k: usize, eye: glam::DVec3) -> Model {
    let posed = crate::anim::posed(m, k as f64 / fps);
    let turned = posed.facing(eye);
    turned.unwrap_or(posed)
}

fn preview_png(img: &image::RgbImage) -> Vec<u8> {
    let (w, h) = (img.width(), img.height());
    let scale = (PREVIEW_SIDE as f64 / w.max(h) as f64).min(1.0);
    let small;
    let img = if scale < 1.0 {
        small = image::imageops::resize(img, ((w as f64 * scale).round() as u32).max(1), ((h as f64 * scale).round() as u32).max(1), image::imageops::FilterType::Triangle);
        &small
    } else {
        img
    };
    let mut buf = std::io::Cursor::new(Vec::new());
    let _ = img.write_to(&mut buf, image::ImageFormat::Png);
    buf.into_inner()
}

/// Start drawing the frames in the background.
pub fn start(p: Params) -> Result<VideoJob> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = p;
        bail!("rendering a video needs the desktop app");
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if !p.model.anim.has_keys() {
            bail!("{}", crate::anim::NOTHING_KEYED);
        }
        let ext = std::path::Path::new(&p.path).extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).unwrap_or_default();
        if ext != "mp4" {
            bail!("a video goes to an .mp4");
        }
        let total = frame_count(p.start, p.end)?;
        let dir = Arc::new(crate::safety::TempDir::new("sketchcraft-video").map_err(|e| anyhow!("couldn't make a folder for the frames: {e}"))?);
        let state = Arc::new(Mutex::new(State { total, stage: "drawing frames".into(), ..Default::default() }));
        let stop = Arc::new(AtomicBool::new(false));
        let job = VideoJob { state: state.clone(), stop: stop.clone(), dir: dir.clone(), started: crate::clock::Instant::now(), path: p.path.clone() };
        std::thread::Builder::new().name("anim-render".into()).spawn(move || {
            let result = work(&p, total, &dir, &state, &stop);
            // a render that was stopped leaves nothing behind. One that finished, or failed for want of ffmpeg, keeps its frames,
            // which can be saved as pictures (leftovers are swept after a day)
            if matches!(result, Ok(None)) {
                std::fs::remove_dir_all(dir.path()).ok();
            }
            let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
            match result {
                Ok(Some(saved)) => s.saved = Some(saved),
                Ok(None) => s.stopped = true,
                Err(e) => s.error = Some(e.to_string()),
            }
            s.finished = true;
            s.stage = if s.stopped { "stopped".into() } else if s.error.is_some() { "failed".into() } else { "done".into() };
        })?;
        Ok(job)
    }
}

/// The keyed camera at frame `k`, unless the video keeps to one.
#[cfg(not(target_arch = "wasm32"))]
fn camera_of(p: &Params, k: usize) -> Option<crate::render::CameraSpec> {
    if p.fixed_camera { None } else { crate::anim::camera_at(&p.model, k as f64 / p.fps) }
}

/// Draw, then join. `Ok(Some(path))` when the video is saved, `Ok(None)` when it was stopped.
#[cfg(not(target_arch = "wasm32"))]
fn work(p: &Params, total: usize, dir: &crate::safety::TempDir, state: &Mutex<State>, stop: &AtomicBool) -> Result<Option<String>> {
    for i in 0..total {
        if stop.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let opts = match camera_of(p, p.start + i) {
            Some(camera) => PtOpts { camera, ..p.opts.clone() },
            None => p.opts.clone(),
        };
        let m = frame_model(&p.model, p.fps, p.start + i, glam::DVec3::from(opts.camera.eye));
        let img = crate::pt::render(&m, &opts);
        crate::safety::save_image(&img, dir.path().join(format!("frame_{i:05}.png")))?;
        let png = preview_png(&img);
        let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
        s.done = i + 1;
        s.preview = Some((i + 1, png));
    }
    if stop.load(Ordering::SeqCst) {
        return Ok(None);
    }
    state.lock().unwrap_or_else(|e| e.into_inner()).stage = "joining frames".into();
    let out = dir.path().join("video.mp4");
    let mut c = std::process::Command::new("ffmpeg");
    c.args(["-y", "-loglevel", "error", "-framerate"]).arg(format!("{:.4}", p.fps)).arg("-i").arg(dir.path().join("frame_%05d.png"));
    c.args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2", "-movflags", "+faststart"]).arg(&out);
    match crate::helper::run(c, crate::helper::VIDEO) {
        Ok(o) if o.status.success() && out.is_file() => {}
        Ok(o) => bail!("ffmpeg couldn't make the video: {}", String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("")),
        Err(e) if e.kind() == std::io::ErrorKind::TimedOut => bail!("ffmpeg {e}"),
        Err(_) => {
            state.lock().unwrap_or_else(|e| e.into_inner()).ffmpeg_missing = true;
            bail!("making a video needs ffmpeg, and it isn't installed (on a Mac: brew install ffmpeg). The frames are kept: save them as pictures instead");
        }
    }
    if stop.load(Ordering::SeqCst) {
        return Ok(None);
    }
    if let Some(d) = std::path::Path::new(&p.path).parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(d).ok();
    }
    // the whole file lands at once: the name never holds half a video
    crate::safety::write_output_atomic(&p.path, std::fs::read(&out)?)?;
    state.lock().unwrap_or_else(|e| e.into_inner()).seconds_of_video = total as f64 / p.fps;
    Ok(Some(p.path.clone()))
}

impl VideoJob {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    /// The program is ending: stop drawing and remove the frames now. Nothing can save them as pictures once the
    /// app is gone, and an app that quits without dropping what it holds would leave them for the day-old sweep (#580).
    pub fn discard(&self) {
        self.stop();
        std::fs::remove_dir_all(self.dir.path()).ok();
    }

    pub fn snapshot(&self) -> State {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Copy the frames drawn so far to `folder` as PNGs (`frame_00001.png` ...). Returns how many.
    pub fn save_frames(&self, folder: &str) -> Result<usize> {
        let done = self.snapshot().done;
        if done == 0 {
            bail!("no frames have been drawn");
        }
        std::fs::create_dir_all(folder).map_err(|e| anyhow!("couldn't make the folder {folder}: {e}"))?;
        for i in 0..done {
            let bytes = std::fs::read(self.dir.path().join(format!("frame_{i:05}.png")))?;
            crate::safety::write_output_atomic(PathBuf::from(folder).join(format!("frame_{:05}.png", i + 1)), bytes)?;
        }
        Ok(done)
    }
}

#[cfg(test)]
mod frame_count_tests {
    use super::*;

    /// A frame range as wide as a number goes is refused, never counted as 0 or wrapped. Hardening for 0.3.17.
    #[test]
    fn a_huge_range_is_too_many_frames() {
        assert!(frame_count(0, usize::MAX).unwrap_err().to_string().contains("frames"));
        assert!(frame_count(0, usize::MAX - 1).is_err());
        assert!(frame_count(1, usize::MAX).is_err());
        assert_eq!(frame_count(5, 9).unwrap(), 5);
        assert!(frame_count(9, 5).is_err());
    }
}
