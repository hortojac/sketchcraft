//! Sending a community model (#298): signs the person in to GitHub and opens the pull request in their name.
//!
//! Not an engine command: only the desktop app's own window calls it, never a plugin, a script or an agent.
//!
//! Sign-in is GitHub's device flow: the person types a short code on github.com, so SketchCraft never sees a password.
//! The key GitHub gives can write to all the person's public repositories (GitHub has nothing narrower that can open a
//! pull request from a fork), so it stays in this process's memory: never in a file, never given to the page, never on
//! a command line, and gone when the app closes. It is sent to GitHub's API only, and redirects aren't followed.
//! See docs/dev/community-models.md.

use serde_json::{json, Value};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

/// SketchCraft's app on GitHub (an "OAuth app" with device flow on). It is public, not a secret. Empty: the app doesn't
/// offer to submit.
pub const CLIENT_ID: &str = "Ov23liDaQ49jICNynGvY";
const OWNER: &str = "jasonsutter87";
const REPO: &str = "sketchcraft";
/// Where pull requests go.
const BASE: &str = "develop";
/// Where the person types the code.
pub const DEVICE_PAGE: &str = "https://github.com/login/device";
/// The page shows this one in the person's language.
pub const SIGNED_OUT: &str = "signed-out";
const BIGGEST: usize = 32 << 20;

#[derive(Default)]
struct State {
    device: Option<String>,
    key: Option<String>,
    login: Option<String>,
    sent: Option<String>,
}

pub struct Hub {
    client: String,
    web: String,
    api: String,
    /// how long to wait between looks at a new fork
    pause: Duration,
    state: Mutex<State>,
}

/// What to show while the person signs in.
#[derive(Debug, PartialEq, Eq)]
pub struct Code {
    pub code: String,
    /// seconds between looks, as GitHub asks
    pub every: u64,
    /// seconds until the code is no good
    pub lasts: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SignIn {
    /// not yet; look again after this many more seconds than before
    Waiting(u64),
    In(String),
}

impl Default for Hub {
    fn default() -> Self {
        Hub::at(CLIENT_ID, "https://github.com", "https://api.github.com", Duration::from_secs(3))
    }
}

/// Only what GitHub's codes, keys and names are made of: these go into addresses and curl's settings.
fn token(v: &Value) -> Option<String> {
    let s = v.as_str()?;
    (!s.is_empty() && s.len() <= 512 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b)) && s != "." && s != "..").then(|| s.to_string())
}

/// A branch's name in an address.
fn in_path(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"_-./".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// What is sent (it is all going to be public), in a new file.
fn body_file(text: &str) -> Result<Temp, String> {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let at = std::env::temp_dir().join(format!("sketchcraft-send-{}-{now:x}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let mut how = std::fs::OpenOptions::new();
    // create_new: never through something that was put there
    how.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut how, 0o600);
    let mut f = how.open(&at).map_err(|e| e.to_string())?;
    let t = Temp(at);
    f.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    Ok(t)
}

impl Hub {
    /// `web` and `api`: GitHub, or a stand-in on this computer (tests).
    pub fn at(client: &str, web: &str, api: &str, pause: Duration) -> Self {
        Hub { client: client.into(), web: web.into(), api: api.into(), pause, state: Mutex::default() }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn ready(&self) -> bool {
        !self.client.is_empty()
    }

    /// Who is signed in.
    pub fn login(&self) -> Option<String> {
        self.state().login.clone()
    }

    pub fn sign_out(&self) {
        *self.state() = State::default();
    }

    /// The last pull request opened from here.
    pub fn sent(&self) -> Option<String> {
        self.state().sent.clone()
    }

    /// One request: GitHub's status and answer. `settings` goes to curl over stdin, so nothing in it can be seen in the
    /// list of running programs.
    fn curl(&self, url: &str, method: &str, settings: &str, body: Option<&Value>) -> Result<(u16, Value), String> {
        // http only to a stand-in on this computer
        let proto = if url.starts_with("http://127.0.0.1:") { "=http" } else { "=https" };
        let mut c = Command::new("curl");
        // -q first: no ~/.curlrc
        c.args(["-q", "-sS", "-g", "--proto", proto, "--connect-timeout", "15", "--max-time", "120", "--max-filesize", &BIGGEST.to_string(), "-A", "SketchCraft", "-X", method, "-w", "\n%{http_code}", "-K", "-"]);
        let file = body.map(|b| body_file(&b.to_string())).transpose()?;
        if let Some(f) = &file {
            c.args(["-H", "Content-Type: application/json", "--data-binary"]).arg(format!("@{}", f.0.display()));
        }
        c.args(["--", url]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // CREATE_NO_WINDOW: no console flashes up
            c.creation_flags(0x0800_0000);
        }
        let mut child = c.spawn().map_err(|e| format!("curl didn't start: {e}"))?;
        // (dropped at once, which is how curl knows that was all)
        child.stdin.take().ok_or("curl has no input")?.write_all(settings.as_bytes()).map_err(|e| e.to_string())?;
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(format!("GitHub couldn't be reached: {}", String::from_utf8_lossy(&out.stderr).trim().chars().take(200).collect::<String>()));
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let (answer, status) = text.rsplit_once('\n').ok_or("GitHub gave no answer")?;
        Ok((status.trim().parse().map_err(|_| "GitHub gave no answer")?, serde_json::from_str(answer).unwrap_or(Value::Null)))
    }

    fn ask_web(&self, path: &str, fields: &[(&str, &str)]) -> Result<Value, String> {
        let mut settings = String::from("header = \"Accept: application/json\"\n");
        for (k, v) in fields {
            settings += &format!("data-urlencode = \"{k}={v}\"\n");
        }
        self.curl(&format!("{}{path}", self.web), "POST", &settings, None).map(|r| r.1)
    }

    fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Result<(u16, Value), String> {
        let key = self.state().key.clone().ok_or(SIGNED_OUT)?;
        let settings = format!("header = \"Authorization: Bearer {key}\"\nheader = \"Accept: application/vnd.github+json\"\nheader = \"X-GitHub-Api-Version: 2022-11-28\"\n");
        let r = self.curl(&format!("{}{path}", self.api), method, &settings, body)?;
        if r.0 == 401 {
            // taken back on GitHub, or run out
            self.sign_out();
            return Err(SIGNED_OUT.into());
        }
        Ok(r)
    }

    /// A request that has to work.
    fn api(&self, what: &str, method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
        match self.call(method, path, body)? {
            (200..=299, v) => Ok(v),
            (n, v) => Err(refused(what, n, &v)),
        }
    }

    /// Ask GitHub for a code for the person to type on its page.
    pub fn begin(&self) -> Result<Code, String> {
        if !self.ready() {
            return Err("submitting isn't set up in this version".into());
        }
        self.sign_out();
        let r = self.ask_web("/login/device/code", &[("client_id", &self.client), ("scope", "public_repo")])?;
        let (Some(device), Some(code)) = (token(&r["device_code"]), token(&r["user_code"])) else {
            return Err(refused("signing in", 0, &r));
        };
        self.state().device = Some(device);
        Ok(Code { code, every: r["interval"].as_u64().unwrap_or(5).clamp(1, 60), lasts: r["expires_in"].as_u64().unwrap_or(900).clamp(60, 3600) })
    }

    /// Has the person typed it yet?
    pub fn check(&self) -> Result<SignIn, String> {
        let device = self.state().device.clone().ok_or(SIGNED_OUT)?;
        let r = self.ask_web("/login/oauth/access_token", &[("client_id", &self.client), ("device_code", &device), ("grant_type", "urn:ietf:params:oauth:grant-type:device_code")])?;
        if let Some(key) = token(&r["access_token"]) {
            {
                let mut s = self.state();
                if s.device.as_deref() != Some(&device) {
                    // the person closed the window, or started again, while this was asked
                    return Err(SIGNED_OUT.into());
                }
                (s.device, s.key) = (None, Some(key.clone()));
            }
            let who = self.api("signing in", "GET", "/user", None).and_then(|u| token(&u["login"]).ok_or_else(|| "GitHub didn't say who you are".into()));
            return match who {
                Ok(login) => {
                    let mut s = self.state();
                    if s.key.as_deref() != Some(&key) {
                        // signed out while GitHub was asked who it is
                        return Err(SIGNED_OUT.into());
                    }
                    s.login = Some(login.clone());
                    Ok(SignIn::In(login))
                }
                Err(e) => {
                    self.sign_out();
                    Err(e)
                }
            };
        }
        match r["error"].as_str() {
            Some("authorization_pending") => Ok(SignIn::Waiting(0)),
            Some("slow_down") => Ok(SignIn::Waiting(5)),
            Some("expired_token") => Err("the code ran out; start again for a new one".into()),
            Some("access_denied") => Err("it was cancelled on GitHub".into()),
            _ => Err(refused("signing in", 0, &r)),
        }
    }

    /// The person's copy of SketchCraft's repository, made if there is none: its name, branch to start from and that
    /// branch's commit. It starts from their copy's own branch, however old: GitHub doesn't let an app like this bring
    /// in newer workflow files.
    fn copy(&self, login: &str) -> Result<(String, String), String> {
        let (repo, branch) = if login.eq_ignore_ascii_case(OWNER) {
            (format!("{OWNER}/{REPO}"), BASE.to_string())
        } else {
            let f = self.api("making your copy of SketchCraft on GitHub", "POST", &format!("/repos/{OWNER}/{REPO}/forks"), Some(&json!({"default_branch_only": true})))?;
            let name = token(&f["name"]).ok_or("GitHub didn't say where your copy is")?;
            if !f["owner"]["login"].as_str().is_some_and(|o| o.eq_ignore_ascii_case(login)) {
                return Err("GitHub made the copy somewhere else".into());
            }
            let branch = f["default_branch"].as_str().unwrap_or("main");
            // (not a branch's name, and it would lead to another address)
            if branch.split('/').any(|p| p.is_empty() || p == "." || p == "..") {
                return Err("GitHub didn't say where your copy is".into());
            }
            (format!("{login}/{name}"), branch.to_string())
        };
        // a new copy takes GitHub a moment
        for _ in 0..40 {
            let (n, r) = self.call("GET", &format!("/repos/{repo}/git/ref/heads/{}", in_path(&branch)), None)?;
            match (n, token(&r["object"]["sha"])) {
                (200, Some(sha)) => return Ok((repo, sha)),
                (200 | 404 | 409, _) => std::thread::sleep(self.pause),
                _ => return Err(refused("reading your copy of SketchCraft", n, &r)),
            }
        }
        Err("GitHub is still making your copy of SketchCraft; try again in a few minutes".into())
    }

    fn pull_of(&self, login: &str, branch: &str) -> Result<Option<String>, String> {
        let r = self.api("looking for your submission", "GET", &format!("/repos/{OWNER}/{REPO}/pulls?state=all&head={login}:{branch}"), None)?;
        // (a head GitHub doesn't know can be answered with every pull request)
        let mine = r.as_array().into_iter().flatten().find(|p| p["head"]["ref"] == branch && p["user"]["login"].as_str().is_some_and(|l| l.eq_ignore_ascii_case(login)));
        Ok(mine.and_then(pull_url))
    }

    /// Open the pull request for a submission (`community::submission`'s answer): its address. Sending the same one
    /// again gives the pull request it already has.
    pub fn send(&self, sub: &Value) -> Result<String, String> {
        let login = self.login().ok_or(SIGNED_OUT)?;
        let folder = token(&sub["folder"]).ok_or("there is nothing to send")?;
        let files = ["model.sketchcraft", "submission.json"].map(|n| (format!("warehouse/community/{folder}/{n}"), &sub["files"][n]));
        let about: Value = files[1].1.as_str().and_then(|t| serde_json::from_str(t).ok()).ok_or("there is nothing to send")?;
        let branch = format!("community/{folder}");
        let url = match self.pull_of(&login, &branch)? {
            Some(u) => u,
            None => self.open(&login, &branch, &files, &about)?,
        };
        self.state().sent = Some(url.clone());
        Ok(url)
    }

    fn open(&self, login: &str, branch: &str, files: &[(String, &Value); 2], about: &Value) -> Result<String, String> {
        let sending = "sending the model";
        // the title as it is in the folder's name, in plain letters: GitHub acts on words like "fixes #12" in a commit
        let title = format!("Community model: {}", branch.trim_start_matches("community/"));
        // and the person's own words go in a block that GitHub shows as they are
        let word = |k: &str| about[k].as_str().unwrap_or_default().replace(['`', '\r'], "'");
        let (repo, from) = self.copy(login)?;
        let sha = |v: &Value| token(&v["sha"]).ok_or("GitHub's answer was cut short");
        let commit = self.api(sending, "GET", &format!("/repos/{repo}/git/commits/{from}"), None)?;
        let entries: Vec<Value> = files.iter().map(|(path, text)| json!({"path": path, "mode": "100644", "type": "blob", "content": text})).collect();
        let tree = self.api(sending, "POST", &format!("/repos/{repo}/git/trees"), Some(&json!({"base_tree": sha(&commit["tree"])?, "tree": entries})))?;
        let made = self.api(sending, "POST", &format!("/repos/{repo}/git/commits"), Some(&json!({"message": title, "tree": sha(&tree)?, "parents": [from]})))?;
        let made = sha(&made)?;
        let (n, r) = self.call("POST", &format!("/repos/{repo}/git/refs"), Some(&json!({"ref": format!("refs/heads/{branch}"), "sha": made})))?;
        match n {
            200..=299 => {}
            // left by a try that didn't get to the end (the branch's name has the model's fingerprint in it)
            422 => drop(self.api(sending, "PATCH", &format!("/repos/{repo}/git/refs/heads/{branch}"), Some(&json!({"sha": made, "force": true})))?),
            _ => return Err(refused(sending, n, &r)),
        }
        // nothing but the model may go along (their copy can have changes of their own in it)
        let diff = self.api(sending, "GET", &format!("/repos/{OWNER}/{REPO}/compare/{BASE}...{login}:{branch}"), None)?;
        let changed: Vec<&str> = diff["files"].as_array().into_iter().flatten().filter_map(|f| f["filename"].as_str()).collect();
        if changed.len() != files.len() || !files.iter().all(|(p, _)| changed.contains(&p.as_str())) {
            return Err(format!("your copy of SketchCraft on GitHub ({repo}) has other changes in it, which would be sent along. Press Sync fork there, or delete that copy if you don't need it, and try again"));
        }
        let size = about["size"].as_array().into_iter().flatten().filter_map(Value::as_f64).map(|s| format!("{s:.2}")).collect::<Vec<_>>().join(" × ");
        let text = format!(
            "```text\n{}\nby {}\n\n{}\n```\n\n{size} m, {} faces.\n\n> {}\n\nSent from SketchCraft (File › Share a model). Refs #298",
            word("title"),
            word("by"),
            word("description"),
            about["faces"],
            about["consent"].as_str().unwrap_or_default()
        );
        let pull = json!({"title": title, "body": text, "head": format!("{login}:{branch}"), "base": BASE, "maintainer_can_modify": true});
        let r = self.api("opening the pull request", "POST", &format!("/repos/{OWNER}/{REPO}/pulls"), Some(&pull))?;
        pull_url(&r).ok_or_else(|| "GitHub didn't say where the pull request is".into())
    }
}

/// A pull request's page, only when it is one of ours: the app opens it in the browser.
fn pull_url(p: &Value) -> Option<String> {
    p["number"].as_u64().map(|n| format!("https://github.com/{OWNER}/{REPO}/pull/{n}"))
}

fn refused(what: &str, status: u16, answer: &Value) -> String {
    let said = ["error_description", "message", "error"].iter().find_map(|k| answer[k].as_str()).unwrap_or("no reason given");
    let first = answer["errors"][0]["message"].as_str().map(|m| format!(" ({m})")).unwrap_or_default();
    let said: String = format!("{said}{first}").chars().filter(|c| !c.is_control()).take(300).collect();
    if status == 0 { format!("{what} didn't work: {said}") } else { format!("{what} didn't work: {said} [{status}]") }
}
