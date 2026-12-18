//! Downloads for plugins (#360). A plugin's worker has no network of its own; when it calls `ctx.fetch(url)`, the
//! app asks the engine with `plugin_fetch`, naming the plugin. The engine reads that plugin's own plugin.json (built
//! in, or the installed copy: never what the worker says about itself), and downloads only when:
//! - the URL is https, with no user name or password in it and no port but 443;
//! - its host is one the plugin lists under `"network"` (a name, or `*.name` for the name and everything under it);
//! - the person hasn't turned network off for that plugin (File › Plugins);
//! - the reply is at most `MAX_BYTES`, and comes straight from that host (redirects aren't followed).
//! Replies are cached for a month, so a plugin that ran once works offline.
//!
//! `plugin_fetch` and `plugin_network` are the person's commands only (core/src/policy.rs): a plugin's own
//! `ctx.run` and an agent can't call them.

use anyhow::{bail, Result};
use serde_json::{json, Value};

/// The most one download may be (a city block of OpenStreetMap is a few MB).
pub const MAX_BYTES: usize = 32 << 20;
/// A host that doesn't answer the connection is dropped after this long; a download is given `TOTAL_SECS` in all (a busy
/// map server can take a minute for a city block); curl also drops a host that goes quiet for `STALL_SECS`.
const CONNECT_SECS: u64 = 15;
const TOTAL_SECS: u64 = 120;
#[cfg(not(any(target_family = "wasm", target_os = "android")))]
const STALL_SECS: u64 = 60;
/// The most hosts a plugin may list.
pub const MAX_HOSTS: usize = 10;
/// How long a cached reply is used.
const CACHE_DAYS: u64 = 30;

/// Names that don't lead to a public site (this machine, a home or office network, documentation names): a plugin may
/// not list them, as a name or under a `*.`. The last label, or `home.arpa`.
const LOCAL_TLDS: &[&str] = &["localhost", "local", "internal", "lan", "home", "test", "invalid", "example", "localdomain", "intranet", "corp", "private"];

/// Public suffixes of more than one label, and sites where anyone can host a page under a shared name. `*.co.uk` or
/// `*.github.io` would cover every site under them, not one owner's, so a wildcard needs a name BELOW these.
/// (Not the whole public suffix list: the common ones. A one-label suffix such as `com` is covered by "needs a dot".)
const SHARED_SUFFIXES: &[&str] = &[
    "co.uk", "org.uk", "ac.uk", "gov.uk", "me.uk", "ltd.uk", "plc.uk", "net.uk", "sch.uk", "com.au", "net.au", "org.au", "edu.au", "gov.au", "co.nz", "org.nz", "net.nz", "co.jp", "ne.jp", "or.jp", "ac.jp", "co.in",
    "co.za", "com.br", "com.cn", "com.mx", "com.ar", "com.tr", "com.tw", "com.hk", "com.sg", "com.my", "co.kr", "co.id", "co.il", "com.ua", "com.pl",
    "github.io", "githubusercontent.com", "github.dev", "gitlab.io", "bitbucket.io", "codeberg.page", "pages.dev", "workers.dev", "netlify.app", "vercel.app", "herokuapp.com", "blogspot.com", "wordpress.com", "appspot.com",
    "web.app", "firebaseapp.com", "azurewebsites.net", "cloudfront.net", "amazonaws.com", "onrender.com", "fly.dev", "glitch.me", "repl.co", "surge.sh", "ngrok.io", "ngrok-free.app", "trycloudflare.com", "duckdns.org",
    "no-ip.org", "myshopify.com", "wixsite.com", "weebly.com", "tumblr.com", "neocities.org", "readthedocs.io", "hf.space", "streamlit.app", "s3.amazonaws.com", "r2.dev", "deno.dev", "pythonanywhere.com", "000webhostapp.com",
];

/// A host as it may be listed in a plugin.json (what the person agrees to): `clean_host`, and not a local or
/// documentation name, and a `*.` only over a name that belongs to one owner (see `SHARED_SUFFIXES`).
fn listed_host(h: &str) -> Option<String> {
    let h = clean_host(h)?;
    let (wild, name) = match h.strip_prefix("*.") {
        Some(rest) => (true, rest),
        None => (false, h.as_str()),
    };
    let tld = name.rsplit('.').next().unwrap_or("");
    if LOCAL_TLDS.contains(&tld) || name == "home.arpa" || name.ends_with(".home.arpa") || tld == "arpa" {
        return None;
    }
    if wild {
        // labels in the longest shared suffix the name sits in (or ends with), else just the top-level one
        let labels = |n: &str| n.split('.').count();
        let suffix = SHARED_SUFFIXES.iter().filter(|s| name == **s || name.ends_with(&format!(".{s}"))).map(|s| labels(s)).max().unwrap_or(1);
        if labels(name) <= suffix {
            return None;
        }
    }
    Some(h)
}

/// A host as a plugin may list it: lowercase letters, digits, dots and dashes, at least one dot, optionally
/// `*.` in front. Anything else (a URL, a port, an IP range, a lone `*`) is dropped.
fn clean_host(h: &str) -> Option<String> {
    let h = h.trim().to_ascii_lowercase();
    let (wild, name) = match h.strip_prefix("*.") {
        Some(rest) => (true, rest.to_string()),
        None => (false, h.clone()),
    };
    let ok = !name.is_empty()
        && name.len() <= 253
        && name.contains('.')
        && name.split('.').all(|l| !l.is_empty() && l.len() <= 63 && !l.starts_with('-') && !l.ends_with('-') && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        // a top-level label of letters: not an IP address
        && name.rsplit('.').next().is_some_and(|tld| tld.chars().all(|c| c.is_ascii_alphabetic()));
    ok.then(|| if wild { format!("*.{name}") } else { name })
}

/// The hosts a plugin.json lists under "network" (cleaned, at most `MAX_HOSTS`).
pub fn hosts_of(manifest: &Value) -> Vec<String> {
    let mut out: Vec<String> = manifest.get("network").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).filter_map(listed_host).collect()).unwrap_or_default();
    out.sort();
    out.dedup();
    out.truncate(MAX_HOSTS);
    out
}

/// The host of an https URL, lowercased. Refuses anything else: another scheme, a user name or password, a port
/// other than 443, spaces or control characters, a URL over 8 KB.
pub fn host_of(url: &str) -> Result<String> {
    if url.len() > 8192 {
        bail!("that address is over 8 KB");
    }
    if url.chars().any(|c| c.is_whitespace() || c.is_control() || !c.is_ascii()) {
        bail!("that address has spaces or characters that need encoding");
    }
    // curl would read these as a list of addresses to fetch ([1-9], {a,b}), not as one address
    if url.contains(['[', ']', '{', '}', '\\']) {
        bail!("that address has brackets, braces or a backslash in it: write them percent-encoded");
    }
    let Some(rest) = url.get(..8).filter(|s| s.eq_ignore_ascii_case("https://")).map(|_| &url[8..]) else {
        bail!("plugins may only download over https");
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        bail!("an address with a user name or password in it isn't allowed");
    }
    let host = match authority.rsplit_once(':') {
        Some((h, "443")) => h,
        Some(_) => bail!("plugins may only download from the usual https port"),
        None => authority,
    };
    clean_host(host).filter(|h| !h.starts_with("*.")).ok_or_else(|| anyhow::anyhow!("that address has no proper host name"))
}

/// Is `host` one of `list` (exactly, or under a `*.` entry)?
pub fn host_allowed(host: &str, list: &[String]) -> bool {
    list.iter().any(|l| match l.strip_prefix("*.") {
        Some(base) => host == base || host.ends_with(&format!(".{base}")),
        None => host == l,
    })
}

/// Why `plugin` may not download `url`, or the host if it may.
pub fn check(plugin: &str, url: &str) -> Result<String> {
    let manifest = crate::plugins::manifest_of(plugin).ok_or_else(|| anyhow::anyhow!("there's no plugin {plugin:?}"))?;
    let hosts = hosts_of(&manifest);
    if hosts.is_empty() {
        bail!("this plugin doesn't say it downloads anything (no \"network\" in its plugin.json)");
    }
    if !crate::plugins::network_on(plugin) {
        bail!("network is turned off for this plugin (File › Plugins)");
    }
    let host = host_of(url)?;
    if !host_allowed(&host, &hosts) {
        bail!("this plugin may only download from {}, not {host}", hosts.join(", "));
    }
    Ok(host)
}

/// Download `url` for `plugin` (see the module notes). The reply: `text` when it is UTF-8, else `base64`; its
/// `bytes`; whether it came from the cache.
pub fn fetch(plugin: &str, url: &str) -> Result<Value> {
    check(plugin, url)?;
    let dir = crate::safety::cache_dir("plugin-net");
    prune_once(&dir);
    let file = dir.join(crate::safety::sha256_hex(url.as_bytes()));
    let fresh = |f: &std::path::Path| std::fs::metadata(f).ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|age| age.as_secs() < CACHE_DAYS * 86_400);
    let (body, cached) = match std::fs::read(&file) {
        Ok(b) if fresh(&file) && b.len() <= MAX_BYTES => (b, true),
        _ => (download(plugin, url)?, false),
    };
    if !cached {
        std::fs::create_dir_all(&dir).ok();
        std::fs::write(&file, &body).ok();
        note_written(&dir, body.len() as u64);
    }
    let n = body.len();
    Ok(match String::from_utf8(body) {
        Ok(text) => json!({"text": text, "bytes": n, "cached": cached}),
        Err(e) => {
            use base64::Engine as _;
            json!({"base64": base64::engine::general_purpose::STANDARD.encode(e.into_bytes()), "bytes": n, "cached": cached})
        }
    })
}

/// Cached files older than this are removed, and the oldest go first when the folder is over `CACHE_MAX_BYTES`.
const CACHE_MAX_BYTES: u64 = 500 << 20;

/// Clean a download cache folder (plugin replies, map tiles): files older than `CACHE_DAYS` go, then the oldest
/// until the folder is under `max_bytes`. Only plain files directly in it are touched.
pub fn prune_cache(dir: &std::path::Path, max_age: std::time::Duration, max_bytes: u64) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, u64, std::path::PathBuf)> = Vec::new();
    for e in rd.flatten() {
        let Some(m) = crate::safety::plain_file(&e.path()) else { continue };
        files.push((m.modified().unwrap_or(std::time::UNIX_EPOCH), m.len(), e.path()));
    }
    let now = std::time::SystemTime::now();
    files.retain(|(t, _, p)| {
        let old = now.duration_since(*t).is_ok_and(|age| age > max_age);
        !(old && std::fs::remove_file(p).is_ok())
    });
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort();
    for (_, len, p) in files {
        if total <= max_bytes {
            break;
        }
        if std::fs::remove_file(&p).is_ok() {
            total -= len;
        }
    }
}

/// Bytes written into a cache folder since it was last pruned, per folder (this run of the program).
fn written_since_prune() -> &'static std::sync::Mutex<Vec<(std::path::PathBuf, u64)>> {
    static STATE: std::sync::OnceLock<std::sync::Mutex<Vec<(std::path::PathBuf, u64)>>> = std::sync::OnceLock::new();
    STATE.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

/// A folder is pruned again after this many more bytes were written to it (a tenth of the cap), so one long session
/// can't grow it far past the cap.
const PRUNE_EVERY_BYTES: u64 = CACHE_MAX_BYTES / 10;

/// `prune_cache` with the usual limits, the first time a folder is used in a run of the program (a download shouldn't
/// walk the folder every time). After that `note_written` prunes again as the folder grows.
pub fn prune_once(dir: &std::path::Path) {
    let mut st = written_since_prune().lock().unwrap_or_else(|e| e.into_inner());
    if st.iter().any(|(d, _)| d == dir) {
        return;
    }
    st.push((dir.to_path_buf(), 0));
    drop(st);
    prune_cache(dir, std::time::Duration::from_secs(CACHE_DAYS * 86_400), CACHE_MAX_BYTES);
}

/// Record `n` bytes just written into the cache folder `dir`; prune it when enough has been written since the last time.
pub fn note_written(dir: &std::path::Path, n: u64) {
    note_written_with(dir, n, PRUNE_EVERY_BYTES, std::time::Duration::from_secs(CACHE_DAYS * 86_400), CACHE_MAX_BYTES);
}

fn note_written_with(dir: &std::path::Path, n: u64, every: u64, max_age: std::time::Duration, max_bytes: u64) {
    let due = {
        let mut st = written_since_prune().lock().unwrap_or_else(|e| e.into_inner());
        let at = match st.iter().position(|(d, _)| d == dir) {
            Some(i) => i,
            None => {
                st.push((dir.to_path_buf(), 0));
                st.len() - 1
            }
        };
        st[at].1 = st[at].1.saturating_add(n);
        if st[at].1 >= every {
            st[at].1 = 0;
            true
        } else {
            false
        }
    };
    if due {
        prune_cache(dir, max_age, max_bytes);
    }
}

#[cfg(target_family = "wasm")]
pub(crate) fn download(_plugin: &str, _url: &str) -> Result<Vec<u8>> {
    bail!("plugins can download in the desktop app, not in the browser")
}

/// What curl is run with to download `url` for `plugin`. -q first: no ~/.curlrc. https only, redirects not followed (a
/// redirect could leave the listed host), -g so brackets and braces are never expanded into many requests, a size and
/// time cap, the status code written after the body, and the URL after "--" so it can never be read as an option.
#[cfg(not(any(target_family = "wasm", target_os = "android")))]
fn curl_args(plugin: &str, url: &str) -> Vec<String> {
    let agent = agent_of(plugin);
    // A busy map server can take a minute to answer a city block: two minutes in all, then give up. A host that
    // doesn't answer the connection at all is dropped after 15 seconds, and one that answers and then goes quiet
    // (or sends a trickle) after a minute: nothing waits on a stuck server for the whole two minutes.
    let mut a: Vec<String> = ["-q", "-sS", "-g", "--fail", "--proto", "=https", "--max-redirs", "0", "--connect-timeout"].map(String::from).into();
    a.extend([CONNECT_SECS.to_string(), "--speed-limit".into(), "1024".into(), "--speed-time".into(), STALL_SECS.to_string(), "--max-time".into(), TOTAL_SECS.to_string(), "--max-filesize".into()]);
    a.push(MAX_BYTES.to_string());
    a.extend(["-w", "%{http_code}", "-A"].map(String::from));
    a.extend([agent, "--".to_string(), url.to_string()]);
    a
}

#[cfg(not(any(target_family = "wasm", target_os = "android")))]
pub(crate) fn download(plugin: &str, url: &str) -> Result<Vec<u8>> {
    let mut c = std::process::Command::new("curl");
    c.args(curl_args(plugin, url));
    run_capped(c)
}

#[cfg(target_family = "wasm")]
pub fn run_capped(_c: std::process::Command) -> Result<Vec<u8>> {
    bail!("downloads need the desktop app, not the browser")
}

/// Run a curl whose arguments end with `-w %{http_code}` and return the whole body (never a cut copy): an error for a
/// failed run, a status that isn't 2xx, an empty body or one past the limit. Plugin downloads and map tiles share it.
#[cfg(not(any(target_family = "wasm", target_os = "android")))]
pub fn run_capped(c: std::process::Command) -> Result<Vec<u8>> {
    // keep up to the limit and a little over (the status code follows the body): output past the limit is an error,
    // never a silently shortened copy
    let out = crate::helper::run_keeping(c, std::time::Duration::from_secs(130), MAX_BYTES + 16).map_err(|e| anyhow::anyhow!("downloading needs curl ({})", crate::helper::why(&e)))?;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr);
        bail!("couldn't download that: {}", why.trim().chars().take(300).collect::<String>());
    }
    body_of(out.stdout)
}

/// The body out of curl's output (body, then the three-digit status): an error for a status that isn't 2xx (a redirect
/// isn't followed), an empty body, or a body past the limit.
#[cfg(not(any(target_family = "wasm", target_os = "android")))]
pub(crate) fn body_of(mut out: Vec<u8>) -> Result<Vec<u8>> {
    let status: String = out.split_off(out.len().saturating_sub(3)).iter().map(|&b| b as char).collect();
    accept(status.parse().unwrap_or(0), out)
}

/// The rule every download answers to, whichever way it was fetched: a status that isn't 2xx (a redirect isn't followed),
/// a body past the limit, or an empty body is an error; otherwise the whole body.
#[cfg(not(target_family = "wasm"))]
fn accept(status: u16, body: Vec<u8>) -> Result<Vec<u8>> {
    if !(200..300).contains(&status) {
        bail!("couldn't download that: the site answered {status}");
    }
    if body.len() > MAX_BYTES {
        bail!("that download is over {} MB", MAX_BYTES >> 20);
    }
    if body.is_empty() {
        bail!("couldn't download that: the site sent nothing");
    }
    Ok(body)
}

/// The one client every in-process download uses (built on first use).
#[cfg(target_os = "android")]
fn client() -> &'static ureq::Agent {
    use std::time::Duration;
    use ureq::tls::{RootCerts, TlsConfig};
    static CLIENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .https_only(true)
            .max_redirects(0)
            .proxy(None)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(CONNECT_SECS)))
            .tls_config(TlsConfig::builder().root_certs(RootCerts::WebPki).build())
            .build()
            .into()
    })
}

/// Android has no curl, so downloads run in this process. The same rules as the curl path: https only (checked before
/// any connection), no redirect followed, 15 s to connect, `total_secs` in all, the body read up to the limit and no
/// further, environment proxies ignored. Not the same: there is no low-speed cutoff (ureq has none), so a trickling
/// host is held to the overall time, and the TLS roots are the bundled Mozilla set (webpki-roots), because rustls
/// can't reach Android's own store without more native glue; a certificate Mozilla doesn't trust is refused.
#[cfg(target_os = "android")]
pub(crate) fn download_in_process(agent: &str, url: &str, total_secs: u64) -> Result<Vec<u8>> {
    use std::time::Duration;
    if !url.starts_with("https://") {
        bail!("couldn't download that: only https addresses are fetched");
    }
    // what differs per download (who it says it is, how long it may take) is set on the request; the rest is the one
    // client's, kept for the run so a connection (and its TLS session) is reused for the next file from the same host
    let request = client().get(url).config().user_agent(agent).timeout_global(Some(Duration::from_secs(total_secs))).build();
    // generic wording: the cause (a host name, a certificate) is not passed on to the person
    let mut res = request.call().map_err(|_| anyhow::anyhow!("couldn't download that: the site couldn't be reached"))?;
    let status = res.status().as_u16();
    if !(200..300).contains(&status) {
        return accept(status, Vec::new());
    }
    // read one byte past the limit: a body over it is an error, never a cut copy
    let body = res.body_mut().with_config().limit(MAX_BYTES as u64 + 1).read_to_vec().map_err(|_| anyhow::anyhow!("couldn't download that: the reply was cut off or over {} MB", MAX_BYTES >> 20))?;
    accept(status, body)
}

/// The name a plugin's download says it is: only letters, digits and hyphens, at most 40 characters.
fn agent_of(plugin: &str) -> String {
    format!("SketchCraft plugin ({})", plugin.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(40).collect::<String>())
}

#[cfg(target_os = "android")]
pub(crate) fn download(plugin: &str, url: &str) -> Result<Vec<u8>> {
    download_in_process(&agent_of(plugin), url, TOTAL_SECS)
}

// ---- Signed official downloads (#816) ----
//
// The plugin library and the Warehouse are served from the project's own site, and every file the app takes from there
// is already checked against a size and a SHA-256 in the index. That trusts the index, which trusts the site: a site or
// CDN compromise could serve a different index, and a different plugin or model with it. So every official download also
// carries a minisign signature at `<url>.minisig`, made with the project's key (the same one the app updater trusts), and
// the app refuses a file the project did not sign. The browser build does no downloads, so none of this is built for it.

/// The project's minisign public key, compiled in: the raw key line of app/src-tauri/tauri.conf.json's updater `pubkey`.
#[cfg(not(target_family = "wasm"))]
const PROJECT_KEY: &str = "RWQccND4PJ6jf6OMImxcpF9608i163I/ylAjum+4yPAkiF6IfiIhl2nR";

/// While the site is being rolled over to serving signatures, a download with no `.minisig` is allowed (a signature that
/// IS there must still verify, and the size and SHA-256 checks still run). Flip to `true` once every official file is
/// signed, to refuse an unsigned one outright.
#[cfg(not(target_family = "wasm"))]
const REQUIRE_SIGNATURE: bool = false;

/// Check that `signature` (a minisign `.minisig`) signs `body` with `key`. The signature covers the bytes only; a file
/// served under the wrong name is caught by the SHA-256 the signed index lists for it, so the trusted comment is not read.
#[cfg(not(target_family = "wasm"))]
fn verify_signature(key: &str, body: &[u8], signature: &str) -> Result<()> {
    use minisign_verify::{PublicKey, Signature};
    let key = PublicKey::from_base64(key).map_err(|_| anyhow::anyhow!("this copy has no key to check downloads with"))?;
    let sig = Signature::decode(signature).map_err(|_| anyhow::anyhow!("that download's signature can't be read, so it wasn't used"))?;
    key.verify(body, &sig, false).map_err(|_| anyhow::anyhow!("that download isn't signed by the project, so it wasn't used"))
}

/// Download an official file (the plugin library or the Warehouse) and check the project signed it. The signature is a
/// `<url>.minisig` beside the file; a missing one is allowed only while `REQUIRE_SIGNATURE` is false.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn download_official(scope: &str, url: &str) -> Result<Vec<u8>> {
    let bytes = download(scope, url)?;
    match download(scope, &format!("{url}.minisig")) {
        Ok(sig) => verify_signature(PROJECT_KEY, &bytes, &String::from_utf8_lossy(&sig))?,
        Err(e) if REQUIRE_SIGNATURE => return Err(e.context("that download has no signature to check it by, so it wasn't used")),
        Err(_) => {} // soft rollout: the site may not serve signatures yet; the caller still checks size and SHA-256
    }
    Ok(bytes)
}

#[cfg(target_family = "wasm")]
pub(crate) fn download_official(_scope: &str, _url: &str) -> Result<Vec<u8>> {
    bail!("downloads need the desktop app, not the browser")
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;

    #[test]
    fn only_a_project_signed_download_passes() {
        // a key and signature made for a test and thrown away (shared with the RenderCraft check, over `the new version`)
        let key = include_str!("testdata/key.pub").trim().lines().last().unwrap();
        let sig = include_str!("testdata/ours.minisig");
        let body = b"the new version";
        verify_signature(key, body, sig).expect("the file as signed verifies");
        assert!(verify_signature(key, b"a tampered file", sig).is_err(), "changed bytes are caught");
        assert!(verify_signature(PROJECT_KEY, body, sig).is_err(), "another key does not verify it");
        assert!(verify_signature(key, body, "not a signature").is_err(), "a signature we can't read is refused");
        assert!(verify_signature("not a key", body, sig).is_err(), "a key we can't read is refused");
    }

    #[test]
    fn every_way_of_downloading_answers_to_the_same_checker() {
        assert_eq!(accept(200, b"x".to_vec()).unwrap(), b"x");
        assert_eq!(accept(204, b"x".to_vec()).unwrap(), b"x");
        for status in [0, 199, 301, 302, 404, 500] {
            assert!(accept(status, b"x".to_vec()).is_err(), "{status}");
        }
        assert!(accept(200, Vec::new()).is_err());
        assert!(accept(200, vec![0; MAX_BYTES + 1]).is_err());
        assert_eq!(accept(200, vec![0; MAX_BYTES]).unwrap().len(), MAX_BYTES);
    }

    #[test]
    fn the_user_agent_names_the_plugin_with_only_safe_characters() {
        assert_eq!(agent_of("map-region"), "SketchCraft plugin (map-region)");
        assert_eq!(agent_of("a b\r\n;c"), "SketchCraft plugin (abc)");
        assert_eq!(agent_of(&"x".repeat(80)), format!("SketchCraft plugin ({})", "x".repeat(40)));
    }

    #[test]
    fn curl_uses_the_shared_time_limits() {
        let a = curl_args("p", "https://a.example/x");
        let after = |flag: &str| a.iter().position(|x| x == flag).and_then(|i| a.get(i + 1)).cloned();
        assert_eq!(after("--connect-timeout"), Some(CONNECT_SECS.to_string()));
        assert_eq!(after("--max-time"), Some(TOTAL_SECS.to_string()));
        assert_eq!(after("--speed-time"), Some(STALL_SECS.to_string()));
    }

    #[test]
    fn curl_is_told_not_to_expand_the_address() {
        let a = curl_args("p", "https://a.example/x");
        assert!(a.iter().any(|x| x == "-g"), "{a:?}");
        // the address is last, after "--"
        assert_eq!(&a[a.len() - 2..], ["--", "https://a.example/x"]);
    }

    #[test]
    fn curl_gives_up_on_a_host_that_never_answers_or_goes_quiet() {
        let a = curl_args("p", "https://a.example/x");
        let after = |flag: &str| a.iter().position(|x| x == flag).and_then(|i| a.get(i + 1)).cloned();
        assert_eq!(after("--connect-timeout").as_deref(), Some("15"));
        assert_eq!(after("--speed-time").as_deref(), Some("60"));
        assert_eq!(after("--speed-limit").as_deref(), Some("1024"));
        assert_eq!(after("--max-time").as_deref(), Some("120"));
    }

    #[test]
    fn a_wildcard_must_sit_over_a_name_one_owner_has() {
        for bad in ["*.co.uk", "*.github.io", "*.com.au", "*.pages.dev", "*.s3.amazonaws.com", "*.amazonaws.com", "*.com", "*.CO.UK"] {
            assert_eq!(listed_host(bad), None, "{bad}");
        }
        for good in ["*.example.co.uk", "*.someone.github.io", "*.openstreetmap.org", "*.mybucket.s3.amazonaws.com", "github.io", "foo.github.io", "overpass-api.de"] {
            assert_eq!(listed_host(good).as_deref(), Some(good), "{good}");
        }
    }

    #[test]
    fn names_that_are_not_on_the_public_internet_are_not_listed() {
        for bad in ["localhost", "a.localhost", "foo.test", "x.internal", "router.lan", "printer.local", "bad.invalid", "foo.example", "*.internal", "*.corp.example", "router.home.arpa", "*.home.arpa", "x.home"] {
            assert_eq!(listed_host(bad), None, "{bad}");
        }
        // the ordinary example domains are still fine
        assert_eq!(listed_host("good.example.com").as_deref(), Some("good.example.com"));
        assert_eq!(listed_host("example.org").as_deref(), Some("example.org"));
    }

    #[test]
    fn the_cache_loses_old_files_and_then_the_oldest_over_the_cap() {
        let dir = std::env::temp_dir().join(format!("sc-prune-{}", crate::par::process_id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let day = std::time::Duration::from_secs(86_400);
        let make = |name: &str, bytes: usize, age_days: u64| {
            let p = dir.join(name);
            std::fs::write(&p, vec![0u8; bytes]).unwrap();
            let f = std::fs::File::options().write(true).open(&p).unwrap();
            f.set_modified(std::time::SystemTime::now() - day * age_days as u32).unwrap();
            p
        };
        let ancient = make("ancient", 10, 40);
        let a = make("a", 100, 5);
        let b = make("b", 100, 3);
        let c = make("c", 100, 1);
        prune_cache(&dir, day * 30, 250);
        assert!(!ancient.exists(), "older than 30 days goes");
        assert!(!a.exists(), "the oldest goes when over the cap");
        assert!(b.exists() && c.exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_cache_is_pruned_again_as_it_grows() {
        let dir = std::env::temp_dir().join(format!("sc-prune-grow-{}", crate::par::process_id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let day = std::time::Duration::from_secs(86_400);
        let put = |name: &str, bytes: usize, age_secs: u64| {
            let p = dir.join(name);
            std::fs::write(&p, vec![0u8; bytes]).unwrap();
            let f = std::fs::File::options().write(true).open(&p).unwrap();
            f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(age_secs)).unwrap();
            p
        };
        prune_once(&dir); // the first use of the folder in this run
        let a = put("a", 100, 300);
        let b = put("b", 100, 200);
        let c = put("c", 100, 100);
        // below the threshold: nothing happens, however far over the cap the folder is
        note_written_with(&dir, 100, 250, day * 30, 150);
        assert!(a.exists() && b.exists() && c.exists());
        // past it: the oldest go until the folder is under the cap
        note_written_with(&dir, 200, 250, day * 30, 150);
        assert!(!a.exists() && !b.exists() && c.exists());
        // and the count starts again
        let d = put("d", 100, 50);
        note_written_with(&dir, 10, 250, day * 30, 150);
        assert!(c.exists() && d.exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_failed_or_empty_answer_is_not_a_body() {
        for status in ["404", "500", "302"] {
            let mut o = b"<html>not found</html>".to_vec();
            o.extend(status.as_bytes());
            assert!(body_of(o).is_err(), "{status}");
        }
        assert!(body_of(b"200".to_vec()).is_err(), "an empty 200");
    }

    #[test]
    fn a_body_comes_out_whole_with_its_status_taken_off() {
        let mut o = vec![b'x'; 2 << 20];
        o.extend(b"200");
        assert_eq!(body_of(o).unwrap().len(), 2 << 20);
    }

    #[test]
    fn redirects_empty_answers_and_oversize_bodies_are_errors() {
        assert!(body_of(b"302".to_vec()).is_err());
        assert!(body_of(b"<a href=x>moved</a>301".to_vec()).is_err());
        assert!(body_of(b"200".to_vec()).is_err());
        let mut big = vec![b'x'; MAX_BYTES + 1];
        big.extend(b"200");
        assert!(body_of(big).is_err());
    }
}
