//! Open the model in RenderCraft (File > Open in RenderCraft), and get RenderCraft first if it isn't here.
//!
//! RenderCraft is this project's own renderer, a separate free app. SketchCraft writes a copy of the model as it is
//! now (unsaved changes too) with the current view as its first scene, always to the same file for the same document,
//! and starts RenderCraft on it with `--follow`. RenderCraft then watches that file: the next time, SketchCraft only
//! writes the copy again and the open window takes it in, with the lights and the film made there kept.
//!
//! Getting it: only after the person said yes. The latest release is looked up at GitHub's fixed address, the file
//! must come from that project's own releases, its SHA-256 must be the one GitHub worked out, and it must be signed by
//! RenderCraft's maker, or it isn't used.
//! It goes where the person's own apps go; nothing asks for an administrator.
//!
//! Safety: only the program `find` found is started, with fixed arguments and one absolute path, never through a shell.

use minisign_verify::{PublicKey, Signature};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const LATEST: &str = "https://api.github.com/repos/jasonsutter87/rendercraft/releases/latest";
/// Nothing is taken from anywhere else.
const FROM: &str = "https://github.com/jasonsutter87/rendercraft/releases/download/";
/// What RenderCraft's releases are signed with (minisign; its repository's packaging/update.pub). The other half isn't on
/// GitHub: whoever gets hold of the account can put up a release, but not one that is put on anyone's computer from here.
const KEY: &str = "RWTrx/QWYAyAyFJ624rpJO+8XoPMLJ971loTyTlT+69cSIQh4UocZ5dg";
/// Which of a release's files is for this computer.
const MINE: &str = if cfg!(target_os = "macos") { "-mac.dmg" } else if cfg!(windows) { "-windows.zip" } else { "-linux-x86_64.tar.gz" };
const BIGGEST: u64 = 300 << 20;
/// A RenderCraft that doesn't know `--follow` says so and is gone well within this.
const STAYS: Duration = Duration::from_millis(1500);

/// What the page acts on: it isn't here, or it's too old to follow a model.
pub const MISSING: &str = "rendercraft-missing";
pub const OLD: &str = "rendercraft-old";

fn env(k: &str) -> Option<PathBuf> {
    std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The program in an app bundle, or the program itself.
fn program(p: &Path) -> PathBuf {
    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("app")) { p.join("Contents/MacOS/rendercraft") } else { p.to_path_buf() }
}

/// Where RenderCraft is looked for, the place it is put by `install` among them.
fn places() -> Vec<PathBuf> {
    if cfg!(target_os = "macos") {
        return ["/Applications/RenderCraft.app".into()].into_iter().chain(env("HOME").map(|h| h.join("Applications/RenderCraft.app"))).collect();
    }
    if cfg!(windows) {
        let own = env("LOCALAPPDATA").map(|d| d.join(r"Programs\RenderCraft\RenderCraft.exe"));
        return own.into_iter().chain(env("ProgramFiles").map(|d| d.join(r"RenderCraft\RenderCraft.exe"))).collect();
    }
    let own = env("HOME").map(|h| h.join(".local/bin/rendercraft"));
    own.into_iter().chain(["/usr/local/bin/rendercraft".into(), "/usr/bin/rendercraft".into()]).collect()
}

/// RenderCraft's app or program: the person's own `SKETCHCRAFT_RENDERCRAFT` when set (one that isn't there means "not
/// found", never another copy), or the first of `places` that is there.
fn find_in(own: Option<PathBuf>, places: &[PathBuf]) -> Option<PathBuf> {
    let there = |p: &PathBuf| p.is_absolute() && program(p).is_file();
    match own {
        Some(o) => Some(o).filter(there),
        None => places.iter().find(|p| there(p)).cloned(),
    }
}

pub fn find() -> Option<PathBuf> {
    find_in(env("SKETCHCRAFT_RENDERCRAFT"), &places())
}

/// The copy RenderCraft reads: always the same one for a document, under the document's own name.
pub fn copy_path(data: &Path, doc: &Path) -> PathBuf {
    let whole = doc.canonicalize().unwrap_or_else(|_| doc.to_path_buf());
    let id: String = Sha256::digest(whole.to_string_lossy().as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect();
    let name = doc.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "model".into());
    data.join("rendercraft").join(id).join(format!("{name}.sketchcraft"))
}

/// Put the copy in place whole: RenderCraft never reads half a model.
pub fn write_copy(to: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = to.parent().ok_or("no folder")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("can't make {}: {e}", dir.display()))?;
    crate::photocraft::write_file_safely(to, bytes)
}

/// The RenderCraft windows started from here that may still be open, and the copy each reads.
#[derive(Default)]
pub struct Open(Mutex<Vec<(PathBuf, Child)>>);

#[derive(Debug, PartialEq, Eq)]
pub enum Did {
    Opened,
    /// its window was open already, and takes the new copy in by itself
    Updated,
}

impl Open {
    /// Show `copy` in RenderCraft `app`: in the window that has it already, or in a new one.
    pub fn show(&self, app: &Path, copy: &Path) -> Result<Did, String> {
        if !copy.is_absolute() {
            return Err("RenderCraft is started on a full path only".into());
        }
        let mut open = self.0.lock().unwrap_or_else(|e| e.into_inner());
        open.retain_mut(|(_, c)| matches!(c.try_wait(), Ok(None)));
        if open.iter().any(|(p, _)| p == copy) {
            return Ok(Did::Updated);
        }
        let mut c = Command::new(program(app));
        c.arg(copy).args(["--window", "--follow"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        if env("APPIMAGE").is_some() {
            // an AppImage's own libraries are for SketchCraft only
            c.env_remove("LD_LIBRARY_PATH");
        }
        let mut child = c.spawn().map_err(|e| e.to_string())?;
        let since = Instant::now();
        while since.elapsed() < STAYS {
            match child.try_wait() {
                Ok(Some(s)) if !s.success() => return Err(OLD.into()),
                Ok(Some(_)) => return Ok(Did::Opened),
                _ => std::thread::sleep(Duration::from_millis(50)),
            }
        }
        open.push((copy.to_path_buf(), child));
        Ok(Did::Opened)
    }
}

/// Is `body` the file that was signed as `name`? (That says which version it is, and for what kind of computer: another one
/// won't do, even one that was signed too.)
fn signed(key: &str, body: &[u8], signature: &str, name: &str) -> Result<(), String> {
    let key = PublicKey::from_base64(key).map_err(|_| "this copy has no key to check RenderCraft with")?;
    let s = Signature::decode(signature).map_err(|_| "the download isn't signed as it should be, so it wasn't used")?;
    key.verify(body, &s, false).map_err(|_| "the download isn't signed by RenderCraft's maker, so it wasn't used")?;
    if s.trusted_comment() != name {
        return Err("what was signed is another file, so it wasn't used".into());
    }
    Ok(())
}

/// Download the file at `url` and its signature into `work`, and check both what GitHub and what its maker say it is.
fn fetch(url: &str, digest: &str, work: &Path) -> Result<PathBuf, String> {
    let (file, sig) = (work.join(format!("new{MINE}")), work.join("new.minisig"));
    download(&format!("{url}.minisig"), &sig, 30).map_err(|e| format!("{e} (its signature)"))?;
    download(url, &file, 900)?;
    let body = std::fs::read(&file).map_err(|e| e.to_string())?;
    let got: String = Sha256::digest(&body).iter().map(|b| format!("{b:02x}")).collect();
    if got != digest {
        return Err("what was downloaded isn't what was released, so it wasn't used".into());
    }
    let signature = std::fs::read(&sig).map_err(|e| e.to_string())?;
    signed(KEY, &body, &String::from_utf8_lossy(&signature), url.rsplit('/').next().unwrap_or_default())?;
    Ok(file)
}

/// The first RenderCraft SketchCraft works with. An older one is never fetched, signed or not: whoever got hold of the
/// account could put an old release back up, with whatever was wrong in it.
const OLDEST: [u64; 3] = [0, 2, 0];

fn version(v: &str) -> Option<[u64; 3]> {
    let n: Vec<u64> = v.split('.').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    n.try_into().ok()
}

/// The version we last put at `app`, remembered in a marker beside it, so a later run won't install an older one. A
/// RenderCraft installed before this marker existed falls back to OLDEST.
fn mark(app: &Path) -> PathBuf {
    app.with_extension("version")
}
fn installed_floor(app: &Path) -> [u64; 3] {
    std::fs::read_to_string(mark(app)).ok().and_then(|s| version(s.trim())).unwrap_or(OLDEST)
}

/// The file for this computer in GitHub's answer: its address and its SHA-256.
fn pick(answer: &serde_json::Value, floor: [u64; 3]) -> Option<(String, String)> {
    let file = answer["assets"].as_array()?.iter().find(|a| a["name"].as_str().is_some_and(|n| n.ends_with(MINE)))?;
    let (url, digest) = (file["browser_download_url"].as_str()?, file["digest"].as_str()?.strip_prefix("sha256:")?);
    // (the signature says which version the file is; the release has to be of that version too, and never older than
    // OLDEST or than the one already installed: a real old release put back up as "latest" is still refused)
    let tag = answer["tag_name"].as_str()?.strip_prefix('v')?;
    if version(tag)? < floor.max(OLDEST) || url.rsplit('/').next() != Some(&format!("RenderCraft-{tag}{MINE}")) {
        return None;
    }
    (url.starts_with(FROM) && !url.contains("..") && digest.len() == 64).then(|| (url.into(), digest.to_lowercase()))
}

fn quiet(what: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut c = Command::new(what);
    c.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashes up
        c.creation_flags(0x0800_0000);
    }
    c
}

fn run(what: &str, c: &mut Command) -> Result<(), String> {
    let out = c.output().map_err(|e| format!("{what} didn't start: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    Err(format!("{what} failed: {}", String::from_utf8_lossy(&out.stderr).trim().chars().take(300).collect::<String>()))
}

/// `url` to the file `to`. -q first: no ~/.curlrc. https only, to wherever GitHub keeps its files too (the SHA-256 says
/// whether it's the right one), and the address after "--" so it is never an option.
fn download(url: &str, to: &Path, seconds: u32) -> Result<(), String> {
    let mut c = quiet("curl");
    c.args(["-q", "-sS", "-g", "--fail", "--location", "--max-redirs", "4", "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "15"]);
    c.args(["--speed-limit", "1024", "--speed-time", "60", "-A", "SketchCraft", "--max-time", &seconds.to_string(), "--max-filesize", &BIGGEST.to_string()]);
    run("the download", c.arg("-o").arg(to).args(["--", url]))
}

fn remove(at: &Path) {
    let _ = if at.is_dir() { std::fs::remove_dir_all(at) } else { std::fs::remove_file(at) };
}

/// Take RenderCraft out of what was downloaded, to `to` (an app on a Mac, else the program).
fn unpack(file: &Path, work: &Path, to: &Path) -> Result<(), String> {
    if cfg!(target_os = "macos") {
        let disk = work.join("disk");
        std::fs::create_dir_all(&disk).map_err(|e| e.to_string())?;
        run("opening the download", quiet("/usr/bin/hdiutil").args(["attach", "-quiet", "-nobrowse", "-readonly", "-mountpoint"]).arg(&disk).arg(file))?;
        let copied = run("copying RenderCraft", quiet("/usr/bin/ditto").arg(disk.join("RenderCraft.app")).arg(to));
        let _ = run("closing the download", quiet("/usr/bin/hdiutil").args(["detach", "-quiet", "-force"]).arg(&disk));
        copied?;
        return run("checking RenderCraft", quiet("/usr/bin/codesign").args(["--verify", "--strict"]).arg(to));
    }
    // (Windows has had tar since 2018, and it opens .zip there)
    let tar = if cfg!(windows) { env("SystemRoot").ok_or("no Windows folder")?.join("System32").join("tar.exe") } else { "tar".into() };
    run("opening the download", quiet(tar).arg("-xf").arg(file).arg("-C").arg(work))?;
    let inside = work.join(if cfg!(windows) { "RenderCraft/RenderCraft.exe" } else { "rendercraft/rendercraft" });
    std::fs::copy(inside, to).map(|_| ()).map_err(|e| format!("copying RenderCraft failed: {e}"))
}

/// Put the RenderCraft in `file` at `app`. One that's there already goes only once the new one is ready, and comes back
/// if the new one can't take its place.
fn put(file: &Path, work: &Path, app: &Path) -> Result<(), String> {
    let (dir, name) = (app.parent().ok_or("no folder")?, app.file_name().ok_or("no name")?.to_string_lossy().into_owned());
    std::fs::create_dir_all(dir).map_err(|e| format!("can't make {}: {e}", dir.display()))?;
    let (new, old) = (dir.join(format!(".new-{name}")), dir.join(format!(".old-{name}")));
    remove(&new);
    remove(&old);
    if let Err(e) = unpack(file, work, &new) {
        remove(&new);
        return Err(e);
    }
    let had = app.exists();
    if had {
        std::fs::rename(app, &old).map_err(|e| format!("the old RenderCraft couldn't be moved aside: {e}"))?;
    }
    if let Err(e) = std::fs::rename(&new, app) {
        remove(&new);
        if had && std::fs::rename(&old, app).is_err() {
            return Err(format!("RenderCraft couldn't be put in {}: {e}. The one you had is now {}", dir.display(), old.display()));
        }
        return Err(format!("RenderCraft couldn't be put in {}: {e}", dir.display()));
    }
    remove(&old);
    Ok(())
}

/// Where a new RenderCraft goes: where there is one, or the first place this person may write to.
fn home_for() -> Result<PathBuf, String> {
    if let Some(p) = find() {
        return Ok(p);
    }
    let may = |p: &PathBuf| {
        let Some(dir) = p.parent() else { return false };
        let probe = dir.join(format!(".sketchcraft-{}", std::process::id()));
        let ok = std::fs::create_dir_all(dir).is_ok() && std::fs::write(&probe, b"").is_ok();
        remove(&probe);
        ok
    };
    places().into_iter().find(may).ok_or_else(|| "there's no folder to put RenderCraft in".into())
}

/// A new folder that only this person can get into. The temporary folder can be everyone's (Linux): one that somebody made
/// there beforehand, where they could change the download after it was checked, won't do.
fn private_folder() -> Result<PathBuf, String> {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let at = std::env::temp_dir().join(format!("sketchcraft-rendercraft-{}-{since:x}", std::process::id()));
    #[allow(unused_mut)]
    let mut how = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut how, 0o700);
    // (it fails when there is something of that name)
    how.create(&at).map_err(|e| format!("can't make {}: {e}", at.display()))?;
    Ok(at)
}

/// Download the latest RenderCraft, check it and put it in place.
pub fn install() -> Result<PathBuf, String> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.try_lock().map_err(|_| "it's being downloaded already")?;
    let app = home_for()?;
    let work = private_folder()?;
    let done = (|| {
        let about = work.join("latest.json");
        download(LATEST, &about, 30)?;
        let about = std::fs::read(&about).map_err(|e| e.to_string())?;
        let value: serde_json::Value = serde_json::from_slice(&about).map_err(|e| e.to_string())?;
        let (url, digest) = pick(&value, installed_floor(&app)).ok_or("there is no RenderCraft for this computer yet, or only one older than what you have")?;
        let file = fetch(&url, &digest, &work)?;
        put(&file, &work, &app)?;
        if let Some(tag) = value["tag_name"].as_str().and_then(|t| t.strip_prefix('v')) {
            let _ = std::fs::write(mark(&app), tag);
        }
        Ok(())
    })();
    remove(&work);
    done.map(|()| app)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sketchcraft-rc-{name}-{}", std::process::id()));
        remove(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_folder_for_a_download_is_new_and_private() {
        let (a, b) = (private_folder().unwrap(), private_folder().unwrap());
        assert_ne!(a, b);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&a).unwrap().permissions().mode() & 0o777, 0o700);
        }
        remove(&a);
        remove(&b);
    }

    #[test]
    fn only_its_own_release_will_do() {
        let answer = |url: &str, digest: &str| serde_json::json!({"tag_name": "v9.0.0", "assets": [{"name": "SHA256SUMS", "browser_download_url": "x"}, {"name": format!("RenderCraft-9.0.0{MINE}"), "browser_download_url": url, "digest": digest}]});
        let (ours, sum) = (format!("{FROM}v9.0.0/RenderCraft-9.0.0{MINE}"), format!("sha256:{}", "AB".repeat(32)));
        assert_eq!(pick(&answer(&ours, &sum), OLDEST), Some((ours.clone(), "ab".repeat(32))));
        assert!(pick(&answer("https://example.com/RenderCraft.dmg", &sum), OLDEST).is_none());
        assert!(pick(&answer(&format!("{FROM}../../../../someone/else.dmg"), &sum), OLDEST).is_none());
        assert!(pick(&answer(&ours, "sha256:12"), OLDEST).is_none() && pick(&answer(&ours, ""), OLDEST).is_none());
        assert!(pick(&serde_json::json!({"message": "rate limit"}), OLDEST).is_none());
        // the tag and the file name have to be the same version
        let mut old = answer(&format!("{FROM}v9.9.9/RenderCraft-9.0.0{MINE}"), &sum);
        old["tag_name"] = "v9.9.9".into();
        assert!(pick(&old, OLDEST).is_none());
        // below the hard floor
        let mut old = answer(&format!("{FROM}v0.1.0/RenderCraft-0.1.0{MINE}"), &sum);
        old["tag_name"] = "v0.1.0".into();
        assert!(pick(&old, OLDEST).is_none());
    }

    #[test]
    fn a_release_older_than_the_one_installed_is_refused() {
        let good = |v: &str| serde_json::json!({"tag_name": format!("v{v}"), "assets": [{"name": format!("RenderCraft-{v}{MINE}"), "browser_download_url": format!("{FROM}v{v}/RenderCraft-{v}{MINE}"), "digest": format!("sha256:{}", "ab".repeat(32))}]});
        // 0.3.0 is installed: a newer release installs, an older (but still signed) one does not, whatever the floor
        let floor = [0, 3, 0];
        assert!(pick(&good("0.4.0"), floor).is_some());
        assert!(pick(&good("0.3.0"), floor).is_some());
        assert!(pick(&good("0.2.5"), floor).is_none());
        // the floor remembered beside the app is read back
        let d = temp("floor");
        let app = d.join("RenderCraft.app");
        std::fs::write(mark(&app), "0.3.0").unwrap();
        assert_eq!(installed_floor(&app), [0, 3, 0]);
        assert_eq!(installed_floor(&d.join("none.app")), OLDEST);
        remove(&d);
    }

    #[test]
    fn this_copy_can_check_rendercraft() {
        PublicKey::from_base64(KEY).unwrap();
    }

    /// (signed with a key that was made for this and thrown away)
    #[test]
    fn only_what_was_signed_will_do() {
        let key = include_str!("testdata/key.pub").trim().lines().last().unwrap();
        let (ours, theirs) = (include_str!("testdata/ours.minisig"), include_str!("testdata/theirs.minisig"));
        let (body, name) = (b"the new version", "RenderCraft-9.0.0-mac.dmg");
        signed(key, body, ours, name).unwrap();
        let no = |r: Result<(), String>, why: &str| assert!(r.as_ref().is_err_and(|e| e.contains(why)), "{r:?}");
        no(signed(key, b"another version", ours, name), "isn't signed by");
        no(signed(key, body, theirs, name), "isn't signed by");
        no(signed(KEY, body, ours, name), "isn't signed by");
        no(signed(key, body, ours, "RenderCraft-9.1.0-mac.dmg"), "another file");
        no(signed(key, body, &ours.replace("9.0.0", "9.1.0"), "RenderCraft-9.1.0-mac.dmg"), "isn't signed by");
        no(signed(key, body, "", name), "isn't signed as");
    }

    #[test]
    fn found_where_it_is_and_a_wrong_override_is_not_found() {
        let d = temp("find");
        let app = d.join(if cfg!(target_os = "macos") { "RenderCraft.app" } else { "rendercraft" });
        assert_eq!(find_in(None, std::slice::from_ref(&app)), None);
        let exe = program(&app);
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, b"x").unwrap();
        assert_eq!(find_in(None, &[d.join("no"), app.clone()]), Some(app.clone()));
        assert_eq!(find_in(Some(d.join("no")), std::slice::from_ref(&app)), None);
        assert_eq!(find_in(Some(app.clone()), &[]), Some(app));
        remove(&d);
    }

    #[test]
    fn one_copy_for_each_document() {
        let d = temp("copy");
        let (a, b) = (copy_path(&d, &d.join("one/House.sketchcraft")), copy_path(&d, &d.join("two/House.sketchcraft")));
        assert!(a != b && a == copy_path(&d, &d.join("one/House.sketchcraft")));
        assert!(a.ends_with("House.sketchcraft"));
        write_copy(&a, b"first").unwrap();
        write_copy(&a, b"second").unwrap();
        assert_eq!(std::fs::read(&a).unwrap(), b"second");
        assert_eq!(std::fs::read_dir(a.parent().unwrap()).unwrap().count(), 1);
        remove(&d);
    }

    /// Stand-ins for RenderCraft: one that stays open, and one that doesn't know `--follow`.
    #[cfg(unix)]
    #[test]
    fn a_window_that_is_open_is_used_again_and_an_old_one_is_told_apart() {
        use std::os::unix::fs::PermissionsExt;
        let d = temp("show");
        let script = |name: &str, text: &str| {
            let p = d.join(name);
            std::fs::write(&p, format!("#!/bin/sh\n{text}\n")).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p
        };
        let (good, old) = (script("good", &format!("echo \"$@\" >> '{}'\nexec sleep 30", d.join("log").display())), script("old", "exit 1"));
        let (one, two) = (d.join("one.sketchcraft"), d.join("two.sketchcraft"));
        let open = Open::default();
        assert_eq!(open.show(&old, &one), Err(OLD.into()));
        assert_eq!(open.show(&good, &one), Ok(Did::Opened));
        assert_eq!(open.show(&good, &one), Ok(Did::Updated));
        assert_eq!(open.show(&good, &two), Ok(Did::Opened));
        let log = std::fs::read_to_string(d.join("log")).unwrap();
        assert_eq!(log.lines().count(), 2);
        assert!(log.starts_with(&format!("{} --window --follow", one.display())));
        // a window that was closed is opened again
        for (_, c) in open.0.lock().unwrap().iter_mut() {
            c.kill().unwrap();
            c.wait().unwrap();
        }
        assert_eq!(open.show(&good, &one), Ok(Did::Opened));
        for (_, c) in open.0.lock().unwrap().iter_mut() {
            c.kill().unwrap();
            c.wait().unwrap();
        }
        assert!(open.show(Path::new("/nowhere/rendercraft"), &one).is_err() && open.show(&good, Path::new("one.sketchcraft")).is_err());
        remove(&d);
    }

    /// The real thing, over the network: `SKETCHCRAFT_TRY_RENDERCRAFT` is a folder (empty) to put the latest release in.
    #[test]
    fn the_latest_release_goes_in_place() {
        let Some(d) = env("SKETCHCRAFT_TRY_RENDERCRAFT") else { return };
        let app = d.join(if cfg!(target_os = "macos") { "RenderCraft.app" } else if cfg!(windows) { "RenderCraft.exe" } else { "rendercraft" });
        let work = temp("real");
        let about = work.join("a.json");
        download(LATEST, &about, 30).unwrap();
        let (url, digest) = pick(&serde_json::from_slice(&std::fs::read(&about).unwrap()).unwrap(), OLDEST).unwrap();
        assert!(fetch(&url, &"0".repeat(64), &work).unwrap_err().contains("isn't what was released"));
        let file = fetch(&url, &digest, &work).unwrap();
        for _ in 0..2 {
            put(&file, &work, &app).unwrap();
            remove(&work.join("disk"));
        }
        assert!(program(&app).is_file());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        remove(&work);
    }
}
