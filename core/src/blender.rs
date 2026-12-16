//! One-click render with Blender (#318): write the model as .glb with the camera and sun beside it, run Blender in the
//! background with `blender_render.py` (Cycles), and hand back the PNG.
//!
//! The render is a job that runs while the app goes on: `render_blender` starts it, `blender_status` reports how far it
//! got (Cycles' "Sample n/m" lines) and the picture when it's done, `blender_stop` ends it. One job at a time.
//!
//! These commands start a program on the person's computer, so they're the person's own (never a plugin's or an
//! agent's: see `policy`).

use anyhow::{anyhow, bail, Context, Result};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

/// The script Blender runs; it ships inside the app and is written next to the model each time.
pub const SCRIPT: &str = include_str!("blender_render.py");

/// The program a path means: the file itself; or, for a folder (or a Blender.app), the Blender inside it, looking in
/// the folder and one level down (`Blender\blender-4.2-windows-x64\blender.exe`, newest version first).
pub fn resolve(p: &Path) -> Option<PathBuf> {
    if is_program(p) {
        return Some(p.to_path_buf());
    }
    // a Blender.app picked in a file dialog means the program inside it
    if p.extension().is_some_and(|e| e == "app") {
        let inner = p.join("Contents/MacOS/Blender");
        return is_program(&inner).then_some(inner);
    }
    if !p.is_dir() {
        return None;
    }
    let inside = |d: &Path| -> Option<PathBuf> {
        ["blender.exe", "blender", "Blender.app/Contents/MacOS/Blender", "Contents/MacOS/Blender"].iter().map(|n| d.join(n)).find(|c| is_program(c))
    };
    if let Some(f) = inside(p) {
        return Some(f);
    }
    let mut subs: Vec<PathBuf> = std::fs::read_dir(p).ok()?.flatten().map(|e| e.path()).filter(|c| c.is_dir()).collect();
    // "blender-4.5.3-windows-x64" before "blender-4.2.0-windows-x64"
    subs.sort_by_key(|c| std::cmp::Reverse(version_key(&c.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())));
    subs.iter().find_map(|d| inside(d))
}

/// A file Blender could be: a plain file, or (Microsoft Store) the zero-size app-execution alias, which `is_file` can
/// refuse on Windows.
fn is_program(p: &Path) -> bool {
    p.is_file() || (cfg!(target_os = "windows") && std::fs::symlink_metadata(p).is_ok_and(|m| !m.is_dir()))
}

/// The libraries listed in Steam's `libraryfolders.vdf`: the `"path"` lines (backslashes are doubled in the file).
pub fn steam_libraries(vdf: &str) -> Vec<PathBuf> {
    let mut out = vec![];
    for line in vdf.lines() {
        let mut q = line.split('"').skip(1).step_by(2);
        if let (Some(k), Some(v)) = (q.next(), q.next()) {
            if k.eq_ignore_ascii_case("path") && !v.trim().is_empty() {
                out.push(PathBuf::from(v.replace("\\\\", "\\")));
            }
        }
    }
    out
}

/// Where Steam keeps Blender: `steamapps/common/Blender` in the Steam folder and in each library it lists.
pub fn steam_candidates(steam_root: &Path) -> Vec<PathBuf> {
    let mut libs = vec![steam_root.to_path_buf()];
    if let Ok(vdf) = std::fs::read_to_string(steam_root.join("steamapps/libraryfolders.vdf")) {
        libs.extend(steam_libraries(&vdf));
    }
    let mut out: Vec<PathBuf> = vec![];
    for l in libs {
        let c = l.join("steamapps/common/Blender");
        if !out.contains(&c) {
            out.push(c);
        }
    }
    out
}

/// The values in `reg query` output: lines like `    InstallDir    REG_SZ    D:\Blender` or
/// `    (Default)    REG_SZ    "D:\Blender\blender.exe" "%1"`. A quoted value is the text in the first quotes (a
/// command line); any other is the whole text. Only text values (`REG_SZ`, `REG_EXPAND_SZ`) count.
pub fn parse_reg_query(text: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    for line in text.lines() {
        let t = line.trim();
        for kind in ["REG_EXPAND_SZ", "REG_SZ"] {
            if let Some(i) = t.find(&format!("    {kind}    ")).or_else(|| t.find(&format!("\t{kind}\t"))) {
                let name = t[..i].trim().to_string();
                let v = t[i..].trim_start().strip_prefix(kind).unwrap_or("").trim();
                let v = match v.strip_prefix('"') {
                    Some(r) => r.split('"').next().unwrap_or(""),
                    None => v,
                };
                if !v.is_empty() {
                    out.push((name, v.to_string()));
                }
                break;
            }
        }
    }
    out
}

/// `reg query KEY [args]` as text (no shell, no window); empty when the key isn't there or this isn't Windows.
#[cfg(target_os = "windows")]
fn reg_query(args: &[&str]) -> String {
    use std::os::windows::process::CommandExt;
    Command::new("reg").arg("query").args(args).stdin(Stdio::null()).stderr(Stdio::null()).creation_flags(0x0800_0000).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}
#[cfg(not(target_os = "windows"))]
fn reg_query(_args: &[&str]) -> String {
    String::new()
}

/// What Windows' registry says: the program `.blend` files open with, and the Blender Foundation's install keys.
fn registry_candidates() -> Vec<PathBuf> {
    let mut out = vec![];
    // .blend → its ProgID → that ProgID's open command
    let assoc = parse_reg_query(&reg_query(&["HKCR\\.blend", "/ve"]));
    for (_, prog) in assoc.iter().take(1) {
        if prog.contains(['\\', '"']) {
            continue;
        }
        for (_, cmd) in parse_reg_query(&reg_query(&[&format!("HKCR\\{prog}\\shell\\open\\command"), "/ve"])) {
            out.push(PathBuf::from(cmd));
        }
    }
    for root in ["HKLM", "HKCU"] {
        for key in ["SOFTWARE\\BlenderFoundation", "SOFTWARE\\WOW6432Node\\BlenderFoundation"] {
            for (name, v) in parse_reg_query(&reg_query(&[&format!("{root}\\{key}"), "/s"])) {
                if name.eq_ignore_ascii_case("InstallDir") || name.eq_ignore_ascii_case("Install_Dir") || name == "(Default)" {
                    out.push(PathBuf::from(v));
                }
            }
        }
    }
    out
}

/// Where Blender usually is, newest first where there can be several. Each may be a program or a folder holding one.
fn candidates() -> Vec<PathBuf> {
    let mut out = vec![];
    if let Some(p) = std::env::var_os("SKETCHCRAFT_BLENDER") {
        out.push(PathBuf::from(p));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "macos") {
        out.push("/Applications/Blender.app/Contents/MacOS/Blender".into());
        if let Some(h) = &home {
            out.push(h.join("Applications/Blender.app/Contents/MacOS/Blender"));
        }
    } else if cfg!(target_os = "windows") {
        for root in [std::env::var_os("ProgramFiles"), std::env::var_os("ProgramFiles(x86)")].into_iter().flatten() {
            let base = Path::new(&root).join("Blender Foundation");
            if let Ok(rd) = std::fs::read_dir(&base) {
                let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.join("blender.exe").is_file()).collect();
                // "Blender 4.5" after "Blender 4.2": newest first
                dirs.sort_by_key(|p| std::cmp::Reverse(version_key(&p.to_string_lossy())));
                out.extend(dirs.into_iter().map(|d| d.join("blender.exe")));
            }
        }
        // Microsoft Store
        if let Some(l) = std::env::var_os("LOCALAPPDATA") {
            out.push(Path::new(&l).join("Microsoft/WindowsApps/blender.exe"));
        }
        // Steam: its own folder, from the registry or the default, and every library it lists
        let mut steams: Vec<PathBuf> = parse_reg_query(&reg_query(&["HKCU\\Software\\Valve\\Steam", "/v", "SteamPath"])).into_iter().map(|(_, v)| PathBuf::from(v)).collect();
        for root in [std::env::var_os("ProgramFiles(x86)"), std::env::var_os("ProgramFiles")].into_iter().flatten() {
            steams.push(Path::new(&root).join("Steam"));
        }
        for s in steams {
            out.extend(steam_candidates(&s));
        }
        out.extend(registry_candidates());
    } else {
        for d in ["/usr/bin/blender", "/usr/local/bin/blender", "/snap/bin/blender", "/var/lib/flatpak/exports/bin/org.blender.Blender"] {
            out.push(d.into());
        }
        if let Some(h) = &home {
            out.push(h.join(".local/share/flatpak/exports/bin/org.blender.Blender"));
            out.push(h.join(".local/bin/blender"));
            out.push(h.join("blender"));
        }
    }
    // on the PATH
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            out.push(dir.join(if cfg!(target_os = "windows") { "blender.exe" } else { "blender" }));
        }
    }
    out
}

fn version_key(s: &str) -> Vec<u32> {
    s.split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse().ok()).collect()
}

/// The Blender to use: the one given (a program, or a folder with one in it; it must exist), else the first found in
/// the usual places.
pub fn find(given: Option<&str>) -> Option<PathBuf> {
    if let Some(g) = given.map(|g| g.trim().trim_matches('"')).filter(|g| !g.is_empty()) {
        return resolve(Path::new(g));
    }
    candidates().iter().find_map(|c| resolve(c))
}

/// The words for a Blender that wasn't found: where it was looked for, and how to point SketchCraft at it.
pub fn not_found_message(given: Option<&str>) -> String {
    match given.map(str::trim).filter(|g| !g.is_empty()) {
        Some(g) => format!("There's no Blender at {}. Pick blender.exe (or the Blender program), or the folder it's in.", clean_error(g, 300)),
        None => "Blender isn't installed where SketchCraft looks. Get it free from blender.org/download, or use Locate Blender… in the Render window to point SketchCraft at it.".into(),
    }
}

/// An error as one short plain line: control characters and runs of spaces gone, cut at `max` characters.
pub fn clean_error(s: &str, max: usize) -> String {
    let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let one: String = one.chars().filter(|c| !c.is_control()).collect();
    if one.chars().count() > max {
        format!("{}…", one.chars().take(max).collect::<String>().trim_end())
    } else {
        one
    }
}

/// How far a render got.
#[derive(Default, Clone, Debug)]
pub struct Progress {
    pub sample: u32,
    pub samples: u32,
    /// a video render: frames finished, and frames in all
    pub frame: u32,
    pub frames: u32,
    /// what Blender is doing (its last "SKETCHCRAFT:" line)
    pub stage: String,
    /// the last lines it printed (for an error)
    pub tail: Vec<String>,
}

/// A render in progress (or finished, until the next one starts).
pub struct Job {
    child: Child,
    pub dir: PathBuf,
    pub png: PathBuf,
    pub blend: PathBuf,
    /// a video render: the .mp4 Blender writes in the folder, and the person's file it is moved to once it is whole
    pub video: Option<(PathBuf, PathBuf)>,
    pub progress: Arc<Mutex<Progress>>,
    pub started: crate::clock::Instant,
    /// set once the process has ended: whether it went well
    pub ended: Option<Result<(), String>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// What `render_blender` hands the script (scene.json).
pub struct Setup<'a> {
    pub blender: &'a Path,
    pub model: &'a crate::model::Model,
    pub eye: [f64; 3],
    pub target: [f64; 3],
    pub fov: f64,
    pub sun: [f64; 3],
    pub width: u32,
    pub height: u32,
    pub samples: u32,
    pub extra: serde_json::Value,
    /// render the animation to this .mp4 instead of one picture
    pub animation: Option<Animation>,
}

/// The animation a video render covers (frames numbered as the Animate tab does: frame k is at k / fps seconds).
pub struct Animation {
    pub start: u32,
    pub end: u32,
    pub fps: f64,
    /// the frame (at `fps`) the clip in the .glb starts on: its first key is at the animation's range start
    pub shift: f64,
    pub path: PathBuf,
    /// the keyed camera at every frame from `start` to `end` (empty: one camera throughout)
    pub cameras: Vec<crate::render::CameraSpec>,
}

/// Write the model, the scene and the script to a new folder, and start Blender on them.
pub fn start(s: Setup) -> Result<Job> {
    // a new folder only this user can open, with a name nobody can guess (the script put in it is run by Blender); it
    // is removed again if the start fails, and by the Job when the render is over
    let tmp = crate::safety::TempDir::new("sketchcraft-blender").with_context(|| "couldn't make a folder for the render")?;
    let dir = tmp.path().to_path_buf();
    let glb = dir.join("model.glb");
    let png = dir.join("render.png");
    let blend = dir.join("scene.blend");
    let script = dir.join("render.py");
    crate::export::write_glb(s.model, &glb.to_string_lossy())?;
    std::fs::write(&script, SCRIPT)?;
    let mut cfg = serde_json::json!({
        "glb": glb, "png": png, "blend": blend,
        "eye": s.eye, "target": s.target, "fov": s.fov, "sun": s.sun,
        "width": s.width, "height": s.height, "samples": s.samples,
    });
    // an HDRI lights the world (and shows behind the model); the .hdr file goes beside the model for Blender to read
    if let Some(h) = &s.model.hdri {
        let file = dir.join("environment.hdr");
        // Blender goes by what a file holds, not its name: hand it nothing that isn't an HDRI
        let bytes = crate::hdri::decode_data(&h.data)?;
        crate::hdri::parse(&bytes).context("the HDRI in this model can't be used (choose another, or remove it)")?;
        std::fs::write(&file, bytes)?;
        cfg["hdri"] = serde_json::json!({"path": file, "rotation": h.rotation, "strength": h.strength});
    }
    if let (Some(o), Some(extra)) = (cfg.as_object_mut(), s.extra.as_object()) {
        for (k, v) in extra {
            o.insert(k.clone(), v.clone());
        }
    }
    let video = s.animation.as_ref().map(|a| (dir.join("video.mp4"), a.path.clone()));
    if let (Some(a), Some(o)) = (&s.animation, cfg.as_object_mut()) {
        o.insert("animation".into(), serde_json::json!({"start": a.start, "end": a.end, "fps": a.fps, "shift": a.shift, "mp4": dir.join("video.mp4"), "preview": dir.join("preview.png"),
            "cameras": a.cameras.iter().map(|c| serde_json::json!({"eye": c.eye, "target": c.target, "fov": c.fov})).collect::<Vec<_>>()}));
    }
    let scene = dir.join("scene.json");
    std::fs::write(&scene, serde_json::to_vec_pretty(&cfg)?)?;
    let mut child = Command::new(s.blender)
        .arg("-b")
        .arg("--factory-startup")
        .arg("--python")
        .arg(&script)
        .arg("--")
        .arg(&scene)
        .current_dir(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("couldn't start Blender ({})", s.blender.display()))?;
    let frames = s.animation.as_ref().map_or(0, |a| a.end.saturating_sub(a.start).saturating_add(1));
    let progress = Arc::new(Mutex::new(Progress { samples: s.samples, frames, stage: "starting Blender".into(), ..Default::default() }));
    for out in [child.stdout.take().map(|o| Box::new(o) as Box<dyn std::io::Read + Send>), child.stderr.take().map(|o| Box::new(o) as Box<dyn std::io::Read + Send>)].into_iter().flatten() {
        let p = progress.clone();
        std::thread::spawn(move || {
            for_each_line(BufReader::new(out), MAX_LINE, |line| {
                let mut g = p.lock().unwrap_or_else(|e| e.into_inner());
                read_line(&mut g, line);
            });
        });
    }
    // the Job owns the folder from here (its Drop removes it)
    tmp.keep();
    Ok(Job { child, dir, png, blend, video, progress, started: crate::clock::Instant::now(), ended: None })
}

/// The most of one line of Blender's output that is kept (the rest of a longer line is read and dropped).
pub const MAX_LINE: usize = 8 * 1024;

/// Call `f` with each line of `r` (lossy UTF-8), keeping at most `cap` bytes of any one line: what is past that is
/// read and thrown away as it comes, so output with no line breaks takes no more memory than output with them.
pub fn for_each_line(mut r: impl std::io::BufRead, cap: usize, mut f: impl FnMut(&str)) {
    use std::io::Read;
    let mut buf: Vec<u8> = Vec::new();
    loop {
        buf.clear();
        let got = match (&mut r).take(cap as u64).read_until(b'\n', &mut buf) {
            Ok(n) => n,
            Err(_) => return,
        };
        if got == 0 {
            return;
        }
        if buf.last() == Some(&b'\n') {
            buf.pop();
            if buf.last() == Some(&b'\r') {
                buf.pop();
            }
        } else if buf.len() >= cap {
            // too long: drop the rest of this line
            loop {
                let (used, done) = match r.fill_buf() {
                    Ok([]) | Err(_) => (0, true),
                    Ok(chunk) => match chunk.iter().position(|&b| b == b'\n') {
                        Some(i) => (i + 1, true),
                        None => (chunk.len(), false),
                    },
                };
                r.consume(used);
                if done {
                    break;
                }
            }
        }
        f(&String::from_utf8_lossy(&buf));
    }
}

/// Take what a line of Blender's output says about progress.
pub fn read_line(p: &mut Progress, line: &str) {
    if let Some(rest) = line.strip_prefix("SKETCHCRAFT:") {
        p.stage = rest.trim().chars().take(200).collect();
    }
    // a video render: "SKETCHCRAFT: frame 12 of 97" (a frame is finished)
    if let Some(rest) = line.strip_prefix("SKETCHCRAFT: frame ") {
        if let Some((a, b)) = rest.split_once(" of ") {
            if let (Ok(a), Ok(b)) = (a.trim().parse(), b.trim().parse()) {
                p.frame = a;
                p.frames = b;
            }
        }
    }
    // Cycles: "... | Sample 12/64"
    if let Some(i) = line.rfind("Sample ") {
        let t = &line[i + 7..];
        let num: String = t.chars().take_while(|c| c.is_ascii_digit() || *c == '/').collect();
        if let Some((a, b)) = num.split_once('/') {
            if let (Ok(a), Ok(b)) = (a.parse(), b.parse()) {
                p.sample = a;
                p.samples = b;
                p.stage = "rendering".into();
            }
        }
    }
    p.tail.push(line.chars().take(300).collect());
    if p.tail.len() > 12 {
        p.tail.remove(0);
    }
}

impl Job {
    /// Whether Blender is still going; once it has ended, whether it went well.
    pub fn poll(&mut self) -> Option<&Result<(), String>> {
        if self.ended.is_none() {
            match self.child.try_wait() {
                Ok(Some(status)) => {
                    let made = match &self.video {
                        Some((tmp, _)) => tmp.is_file(),
                        None => self.png.is_file(),
                    };
                    let ok = status.success() && made;
                    // the video moves to the person's file only now it is whole, so a stopped render leaves nothing there
                    let moved = match (&self.video, ok) {
                        (Some((tmp, to)), true) => std::fs::read(tmp).map_err(|e| e.to_string()).and_then(|b| {
                            if let Some(d) = to.parent().filter(|d| !d.as_os_str().is_empty()) {
                                std::fs::create_dir_all(d).ok();
                            }
                            crate::safety::write_output_atomic(to, b).map_err(|e| format!("couldn't save the video: {e}"))
                        }),
                        _ => Ok(()),
                    };
                    self.ended = Some(if let Err(e) = moved {
                        Err(e)
                    } else if ok {
                        Ok(())
                    } else {
                        let tail = self.progress.lock().map(|p| p.tail.join("\n")).unwrap_or_default();
                        Err(format!("Blender stopped without a {} ({status}). Its last words:\n{tail}", if self.video.is_some() { "video" } else { "picture" }))
                    });
                }
                Ok(None) => {}
                Err(e) => self.ended = Some(Err(format!("couldn't follow Blender: {e}"))),
            }
            self.clean_up_video();
        }
        self.ended.as_ref()
    }

    pub fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if self.ended.is_none() {
            self.ended = Some(Err("stopped".into()));
        }
        self.clean_up_video();
    }

    /// A video render that has ended (the video is in the person's file by now, or it failed) has no use for its folder.
    fn clean_up_video(&self) {
        if self.video.is_some() && self.ended.is_some() {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// The newest finished frame of a video render as a data URL, once it is past `have` frames.
    pub fn preview(&self, have: u32) -> Option<String> {
        use base64::Engine as _;
        let frame = self.progress.lock().ok()?.frame;
        if frame <= have {
            return None;
        }
        let bytes = std::fs::read(self.dir.join("preview.png")).ok()?;
        Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
    }

    /// The finished picture as a data URL.
    pub fn image(&self) -> Result<String> {
        use base64::Engine as _;
        let bytes = std::fs::read(&self.png).map_err(|e| anyhow!("couldn't read the render: {e}"))?;
        Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
    }
}

/// Blender's version line ("Blender 4.5.3 LTS"), or why it can't be run (the real reason, as one line).
pub fn version(blender: &Path) -> Result<String> {
    version_within(blender, VERSION_LIMIT)
}

/// How long the `--version` check may take (a real Blender answers at once; a program that ignores it is stopped).
const VERSION_LIMIT: std::time::Duration = std::time::Duration::from_secs(10);

/// `version`, with the time it may take. The program runs under the helper runner: no keyboard, output kept to a small
/// bound, and it and its children are killed at the limit (and with the app).
pub fn version_within(blender: &Path, limit: std::time::Duration) -> Result<String> {
    let mut cmd = Command::new(blender);
    cmd.arg("--version");
    let out = crate::helper::run(cmd, limit).map_err(|e| anyhow!("{}", clean_error(&format!("couldn't run {}: {e}", blender.display()), 300)))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let first = text.lines().find(|l| l.trim_start().starts_with("Blender")).unwrap_or("").trim().to_string();
    if first.is_empty() {
        let said = String::from_utf8_lossy(&out.stderr);
        let said = said.lines().chain(text.lines()).map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
        let why = if said.is_empty() { format!("it ended with {}", out.status) } else { format!("it said: {said}") };
        bail!("{}", clean_error(&format!("{} doesn't look like Blender ({why})", blender.display()), 300));
    }
    Ok(first)
}

#[cfg(test)]
mod find_tests {
    use super::*;

    fn tree(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sk-blender-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn touch(p: &Path) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b"x").unwrap();
    }

    #[test]
    fn a_file_is_itself() {
        let d = tree("file");
        touch(&d.join("blender.exe"));
        assert_eq!(find(Some(d.join("blender.exe").to_str().unwrap())), Some(d.join("blender.exe")));
        // quotes pasted around the path are fine
        assert_eq!(find(Some(&format!("\"{}\"", d.join("blender.exe").display()))), Some(d.join("blender.exe")));
        assert_eq!(find(Some(d.join("nope.exe").to_str().unwrap())), None);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_folder_means_the_blender_in_it() {
        let d = tree("folder");
        touch(&d.join("Blender/blender.exe"));
        assert_eq!(find(Some(d.join("Blender").to_str().unwrap())), Some(d.join("Blender/blender.exe")));
        // an empty folder has none
        std::fs::create_dir_all(d.join("Empty")).unwrap();
        assert_eq!(find(Some(d.join("Empty").to_str().unwrap())), None);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_folder_looks_one_level_down_newest_first() {
        let d = tree("down");
        touch(&d.join("Blender/blender-4.2.0-windows-x64/blender.exe"));
        touch(&d.join("Blender/blender-4.10.1-windows-x64/blender.exe"));
        assert_eq!(resolve(&d.join("Blender")), Some(d.join("Blender/blender-4.10.1-windows-x64/blender.exe")));
        // but not two levels
        touch(&d.join("Deep/a/b/blender.exe"));
        assert_eq!(resolve(&d.join("Deep")), None);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn app_bundles_and_folders_holding_one() {
        let d = tree("app");
        touch(&d.join("Blender.app/Contents/MacOS/Blender"));
        assert_eq!(resolve(&d.join("Blender.app")), Some(d.join("Blender.app/Contents/MacOS/Blender")));
        // the folder with the .app in it (Applications, say)
        assert_eq!(resolve(&d), Some(d.join("Blender.app/Contents/MacOS/Blender")));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn steam_libraries_from_the_vdf() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t\t\"label\"\t\t\"\"\n\t\t\"apps\"\n\t\t{\n\t\t\t\"365670\"\t\t\"1234\"\n\t\t}\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\SteamLibrary\"\n\t}\n}";
        assert_eq!(steam_libraries(vdf), vec![PathBuf::from(r"C:\Program Files (x86)\Steam"), PathBuf::from(r"D:\SteamLibrary")]);
        assert!(steam_libraries("").is_empty());
    }

    #[test]
    fn steam_candidates_include_other_libraries() {
        let d = tree("steam");
        let lib = d.join("Games/SteamLibrary");
        touch(&lib.join("steamapps/common/Blender/blender.exe"));
        let steam = d.join("Steam");
        std::fs::create_dir_all(steam.join("steamapps")).unwrap();
        let esc = |p: &Path| p.display().to_string().replace('\\', "\\\\");
        let vdf = format!("\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}", esc(&steam), esc(&lib));
        std::fs::write(steam.join("steamapps/libraryfolders.vdf"), vdf).unwrap();
        let c = steam_candidates(&steam);
        assert_eq!(c.len(), 2, "no duplicate for the default library: {c:?}");
        assert_eq!(c.iter().find_map(|p| resolve(p)), Some(lib.join("steamapps/common/Blender/blender.exe")));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn the_store_alias_counts_as_a_program() {
        let d = tree("store");
        touch(&d.join("Microsoft/WindowsApps/blender.exe"));
        assert_eq!(resolve(&d.join("Microsoft/WindowsApps/blender.exe")), Some(d.join("Microsoft/WindowsApps/blender.exe")));
        // the WindowsApps folder itself holds it too
        assert_eq!(resolve(&d.join("Microsoft/WindowsApps")), Some(d.join("Microsoft/WindowsApps/blender.exe")));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn reg_query_output() {
        let text = "\r\nHKEY_CLASSES_ROOT\\blendfile\\shell\\open\\command\r\n    (Default)    REG_SZ    \"D:\\Tools\\Blender\\blender-launcher.exe\" \"%1\"\r\n\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\BlenderFoundation\r\n    InstallDir    REG_SZ    D:\\Blender Foundation\\Blender 4.2\\\r\n    Version    REG_DWORD    0x4\r\n    Path    REG_EXPAND_SZ    %ProgramFiles%\\Blender\r\n";
        let v = parse_reg_query(text);
        assert_eq!(v[0], ("(Default)".to_string(), r"D:\Tools\Blender\blender-launcher.exe".to_string()));
        assert_eq!(v[1], ("InstallDir".to_string(), "D:\\Blender Foundation\\Blender 4.2\\".to_string()));
        assert_eq!(v.len(), 3, "the DWORD isn't a path: {v:?}");
        assert!(parse_reg_query("ERROR: The system was unable to find the specified registry key or value.").is_empty());
    }

    #[test]
    fn errors_are_one_clean_line() {
        assert_eq!(clean_error("  a\r\n\tb   c\u{0}\n", 50), "a b c");
        assert_eq!(clean_error(&"x".repeat(400), 10), format!("{}…", "x".repeat(10)));
    }

    #[test]
    fn not_found_words() {
        assert!(not_found_message(None).contains("Locate Blender"));
        assert!(not_found_message(Some("D:\\nope")).contains("D:\\nope"));
    }

    /// Run a fake program a test just wrote. On Linux, a process another test forks at that moment can still hold
    /// the file open for writing until it starts its own program, and running ours then fails with "Text file busy"
    /// (ETXTBSY, #583): wait a little and run it again.
    #[cfg(unix)]
    fn ran<T>(run: impl Fn() -> Result<T>) -> Result<T> {
        const BUSY: &str = "os error 26";
        for _ in 0..40 {
            match run() {
                Err(e) if e.to_string().contains(BUSY) => std::thread::sleep(std::time::Duration::from_millis(50)),
                r => return r,
            }
        }
        run()
    }

    #[test]
    fn version_says_why_not() {
        let d = tree("ver");
        let e = version(&d.join("missing.exe")).unwrap_err().to_string();
        assert!(e.contains("missing.exe") && !e.contains('\n'), "{e}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let f = d.join("fake");
            std::fs::write(&f, "#!/bin/sh\necho 'not a real program' >&2\n").unwrap();
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
            let e = ran(|| version(&f)).unwrap_err().to_string();
            assert!(e.contains("doesn't look like Blender") && e.contains("not a real program"), "{e}");
            std::fs::write(&f, "#!/bin/sh\necho 'Blender 4.2.1 LTS'\n").unwrap();
            assert_eq!(ran(|| version(&f)).unwrap(), "Blender 4.2.1 LTS");
        }
        let _ = std::fs::remove_dir_all(d);
    }

    #[cfg(unix)]
    #[test]
    fn version_stops_a_program_that_never_ends_or_never_stops_talking() {
        use std::os::unix::fs::PermissionsExt;
        let d = tree("verlimit");
        let make = |name: &str, body: &str| {
            let f = d.join(name);
            std::fs::write(&f, body).unwrap();
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
            f
        };
        let sleeper = make("sleeper", "#!/bin/sh\nsleep 30\n");
        let t = std::time::Instant::now();
        let e = ran(|| version_within(&sleeper, std::time::Duration::from_millis(400))).unwrap_err().to_string();
        assert!(t.elapsed() < std::time::Duration::from_secs(5) && e.contains("stopped"), "{e}");
        let talker = make("talker", "#!/bin/sh\nwhile :; do echo yes yes yes yes yes yes yes yes; done\n");
        let t = std::time::Instant::now();
        let e = ran(|| version_within(&talker, std::time::Duration::from_millis(600))).unwrap_err().to_string();
        assert!(t.elapsed() < std::time::Duration::from_secs(5), "{e}");
        let _ = std::fs::remove_dir_all(d);
    }
}
