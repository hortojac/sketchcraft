//! Sending a community model (#298) to a stand-in for GitHub on this computer: signing in, the person's copy, what goes
//! into it, and the pull request.
use serde_json::{json, Value};
use sketchcraft::community_send::{Code, Hub, SignIn, SIGNED_OUT};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
struct Fake {
    asked: Vec<String>,
    /// looks at the sign-in before the person has typed the code
    pending: usize,
    /// looks at the new copy before it is there
    forking: usize,
    refs: BTreeMap<String, String>,
    tree: Value,
    /// something else that is changed in the person's copy
    extra: bool,
    pulls: Vec<Value>,
    key_gone: bool,
    refuse_pull: bool,
    /// what their copy says its branch is (main)
    branch: Option<&'static str>,
    /// signing out while GitHub is asked who it is
    meanwhile: Option<Arc<Hub>>,
    messages: Vec<String>,
}

fn answer(f: &mut Fake, line: &str, auth: &str, body: &str) -> (u16, Value) {
    f.asked.push(line.to_string());
    let b: Value = serde_json::from_str(body).unwrap_or_default();
    if line.starts_with("POST /login/") {
        assert!(auth.is_empty(), "no key goes to the sign-in pages");
        assert!(body.contains("client_id=Iv1.test"), "{body}");
        if line.contains("device/code") {
            assert!(body.contains("scope=public_repo"));
            return (200, json!({"device_code": "dev123", "user_code": "ABCD-1234", "interval": 5, "expires_in": 900}));
        }
        assert!(body.contains("device_code=dev123") && body.contains("grant_type=urn"), "{body}");
        if f.pending > 0 {
            f.pending -= 1;
            return (200, json!({"error": if f.pending == 0 { "slow_down" } else { "authorization_pending" }}));
        }
        return (200, json!({"access_token": "gho_key", "scope": "public_repo"}));
    }
    if f.key_gone || auth != "Bearer gho_key" {
        return (401, json!({"message": "Bad credentials"}));
    }
    let up = "/repos/jasonsutter87/sketchcraft";
    let (method, path) = line.split_once(' ').unwrap();
    match (method, path) {
        ("GET", "/user") => {
            if let Some(h) = f.meanwhile.take() {
                h.sign_out();
            }
            (200, json!({"login": "Pat-B"}))
        }
        ("GET", p) if p.starts_with(&format!("{up}/pulls?")) => (200, json!(f.pulls)),
        ("POST", p) if p == format!("{up}/forks") => (202, json!({"name": "sketchcraft-1", "owner": {"login": "pat-b"}, "default_branch": f.branch.unwrap_or("main")})),
        ("GET", "/repos/Pat-B/sketchcraft-1/git/ref/heads/main") if f.forking > 0 => {
            f.forking -= 1;
            (409, json!({"message": "Git Repository is empty."}))
        }
        ("GET", "/repos/Pat-B/sketchcraft-1/git/ref/heads/main") => (200, json!({"object": {"sha": "aaa"}})),
        ("GET", "/repos/Pat-B/sketchcraft-1/git/commits/aaa") => (200, json!({"tree": {"sha": "ttt"}})),
        ("POST", "/repos/Pat-B/sketchcraft-1/git/trees") => {
            assert_eq!(b["base_tree"], "ttt");
            f.tree = b["tree"].clone();
            (201, json!({"sha": "ttt2"}))
        }
        ("POST", "/repos/Pat-B/sketchcraft-1/git/commits") => {
            f.messages.push(b["message"].as_str().unwrap().into());
            assert!(b["parents"] == json!(["aaa"]) && b["tree"] == "ttt2");
            (201, json!({"sha": "ccc"}))
        }
        ("POST", "/repos/Pat-B/sketchcraft-1/git/refs") => {
            let name = b["ref"].as_str().unwrap().to_string();
            if f.refs.contains_key(&name) {
                return (422, json!({"message": "Reference already exists"}));
            }
            f.refs.insert(name, "ccc".into());
            (201, json!({}))
        }
        ("PATCH", p) if p.starts_with("/repos/Pat-B/sketchcraft-1/git/refs/heads/community/") => (200, json!({})),
        ("GET", p) if p.starts_with(&format!("{up}/compare/develop...Pat-B:community/")) => {
            let mut files: Vec<Value> = f.tree.as_array().unwrap().iter().map(|e| json!({"filename": e["path"]})).collect();
            files.extend(f.extra.then(|| json!({"filename": "README.md"})));
            (200, json!({"files": files}))
        }
        ("POST", p) if p == format!("{up}/pulls") => {
            if f.refuse_pull {
                return (422, json!({"message": "Validation Failed", "errors": [{"message": "no"}]}));
            }
            let branch = b["head"].as_str().unwrap().strip_prefix("Pat-B:").unwrap();
            let pull = json!({"number": 900, "html_url": "https://evil.example/x", "head": {"ref": branch}, "user": {"login": "Pat-B"}, "asked": b});
            f.pulls.push(pull.clone());
            (201, pull)
        }
        _ => (404, json!({"message": format!("Not Found: {line}")})),
    }
}

fn github(f: Fake) -> (Hub, Arc<Mutex<Fake>>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", server.local_addr().unwrap());
    let fake = Arc::new(Mutex::new(f));
    let theirs = fake.clone();
    std::thread::spawn(move || {
        for mut s in server.incoming().flatten() {
            let mut r = BufReader::new(s.try_clone().unwrap());
            let (mut first, mut auth, mut length) = (String::new(), String::new(), 0);
            r.read_line(&mut first).unwrap();
            loop {
                let mut h = String::new();
                r.read_line(&mut h).unwrap();
                let Some((k, v)) = h.trim().split_once(": ") else { break };
                match k.to_ascii_lowercase().as_str() {
                    "authorization" => auth = v.into(),
                    "content-length" => length = v.parse().unwrap(),
                    "expect" => s.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").unwrap(),
                    _ => {}
                }
            }
            let mut body = vec![0; length];
            r.read_exact(&mut body).unwrap();
            let line = first.trim().trim_end_matches(" HTTP/1.1").to_string();
            // (a failed check in there shows as a 500)
            let theirs = theirs.clone();
            let (n, v) = std::panic::catch_unwind(move || answer(&mut theirs.lock().unwrap_or_else(|e| e.into_inner()), &line, &auth, &String::from_utf8_lossy(&body))).unwrap_or((500, json!({"message": "the stand-in didn't expect that"})));
            let t = v.to_string();
            let _ = write!(s, "HTTP/1.1 {n} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{t}", t.len());
        }
    });
    (Hub::at("Iv1.test", &base, &base, Duration::from_millis(5)), fake)
}

fn submission() -> Value {
    let mut e = sketchcraft::Engine::default();
    for c in [json!({"cmd": "begin_group", "name": "Seat"}), json!({"cmd": "rect", "from": [0, 0, 0], "to": [2, 1, 0]}), json!({"cmd": "end_group"})] {
        assert_eq!(e.exec(serde_json::from_value(c).unwrap())["ok"], true);
    }
    sketchcraft::community::submission(&e.model, &[], "Garden \"bench\"", "Oak\nand steel", "Pat", sketchcraft::community::CONSENT).unwrap()
}

fn signed_in(f: Fake) -> (Hub, Arc<Mutex<Fake>>) {
    let (hub, fake) = github(f);
    hub.begin().unwrap();
    assert_eq!(hub.check(), Ok(SignIn::In("Pat-B".into())));
    (hub, fake)
}

#[test]
fn signing_in_waits_for_the_person() {
    let (hub, _) = github(Fake { pending: 2, ..Default::default() });
    assert_eq!(hub.check(), Err(SIGNED_OUT.into()));
    assert_eq!(hub.begin(), Ok(Code { code: "ABCD-1234".into(), every: 5, lasts: 900 }));
    assert_eq!(hub.check(), Ok(SignIn::Waiting(0)));
    assert_eq!(hub.check(), Ok(SignIn::Waiting(5)));
    assert_eq!(hub.login(), None);
    assert_eq!(hub.check(), Ok(SignIn::In("Pat-B".into())));
    assert_eq!(hub.login().as_deref(), Some("Pat-B"));
    hub.sign_out();
    assert_eq!(hub.send(&submission()), Err(SIGNED_OUT.into()));
}

#[test]
fn without_a_client_id_nothing_is_offered() {
    let hub = Hub::at("", "http://127.0.0.1:1", "http://127.0.0.1:1", Duration::ZERO);
    assert!(!hub.ready() && hub.begin().is_err());
}

#[test]
fn a_model_becomes_a_pull_request_from_their_copy() {
    let sub = submission();
    let (hub, fake) = signed_in(Fake { forking: 2, ..Default::default() });
    assert_eq!(hub.send(&sub).unwrap(), "https://github.com/jasonsutter87/sketchcraft/pull/900");
    let folder = sub["folder"].as_str().unwrap();
    {
        let f = fake.lock().unwrap();
        let sent: BTreeMap<&str, &Value> = f.tree.as_array().unwrap().iter().map(|e| (e["path"].as_str().unwrap(), &e["content"])).collect();
        for n in ["model.sketchcraft", "submission.json"] {
            assert_eq!(sent[format!("warehouse/community/{folder}/{n}").as_str()], &sub["files"][n]);
        }
        let asked = &f.pulls[0]["asked"];
        assert!(asked["base"] == "develop" && asked["title"] == format!("Community model: {folder}"));
        let body = asked["body"].as_str().unwrap();
        assert!(body.contains("by Pat") && body.contains(sketchcraft::community::CONSENT), "{body}");
    }
    // the same one again: the same pull request, and nothing new is made
    let before = fake.lock().unwrap().asked.len();
    assert_eq!(hub.send(&sub).unwrap(), "https://github.com/jasonsutter87/sketchcraft/pull/900");
    assert!(fake.lock().unwrap().asked[before..].iter().all(|l| l.starts_with("GET ")));
    assert_eq!(hub.sent().as_deref(), Some("https://github.com/jasonsutter87/sketchcraft/pull/900"));
}

#[test]
fn other_changes_in_their_copy_are_never_sent() {
    let (hub, fake) = signed_in(Fake { extra: true, ..Default::default() });
    let why = hub.send(&submission()).unwrap_err();
    assert!(why.contains("other changes"), "{why}");
    assert!(fake.lock().unwrap().pulls.is_empty());
}

#[test]
fn a_try_that_stopped_halfway_can_be_finished() {
    let (hub, fake) = signed_in(Fake { refuse_pull: true, ..Default::default() });
    let why = hub.send(&submission()).unwrap_err();
    assert!(why.contains("opening the pull request") && why.contains("no"), "{why}");
    fake.lock().unwrap().refuse_pull = false;
    hub.send(&submission()).unwrap();
}

#[test]
fn a_key_taken_back_on_github_signs_out() {
    let (hub, fake) = signed_in(Fake::default());
    fake.lock().unwrap().key_gone = true;
    assert_eq!(hub.send(&submission()), Err(SIGNED_OUT.into()));
    assert_eq!(hub.login(), None);
}

/// The real GitHub, over the network: `SKETCHCRAFT_TRY_GITHUB=1` asks for a code and looks once whether it was typed.
#[test]
fn github_knows_the_app() {
    if std::env::var_os("SKETCHCRAFT_TRY_GITHUB").is_none() {
        return;
    }
    let hub = Hub::default();
    let c = hub.begin().unwrap();
    assert!(c.code.len() == 9 && c.every >= 5, "{c:?}");
    std::thread::sleep(Duration::from_secs(c.every + 1));
    assert_eq!(hub.check(), Ok(SignIn::Waiting(0)));
}

#[test]
fn a_branch_name_cannot_lead_to_another_address() {
    for bad in ["../../../../../../../user/emails", "a/../b", "/x", "a//b"] {
        let (hub, fake) = signed_in(Fake { branch: Some(bad), ..Default::default() });
        assert!(hub.send(&submission()).is_err(), "{bad}");
        assert!(fake.lock().unwrap().asked.iter().all(|l| !l.contains("emails") && !l.contains("/git/ref")), "{bad}");
    }
}

#[test]
fn signing_out_while_it_signs_in_leaves_nobody_signed_in() {
    let (hub, fake) = github(Fake::default());
    let hub = Arc::new(hub);
    hub.begin().unwrap();
    fake.lock().unwrap().meanwhile = Some(hub.clone());
    assert_eq!(hub.check(), Err(SIGNED_OUT.into()));
    assert_eq!(hub.login(), None);
}

#[test]
fn the_persons_words_do_nothing_on_github() {
    let mut e = sketchcraft::Engine::new();
    e.exec_json(&json!({"cmd": "rect", "from": [0, 0, 0], "to": [1, 1, 0]}).to_string());
    e.exec_json(&json!({"cmd": "rect", "from": [0, 0, 1], "to": [1, 1, 1]}).to_string());
    let sub = e.exec_json(&json!({"cmd": "community_pack", "ids": [], "title": "Chair, fixes #12", "description": "by @someone ``` <img src=x> closes #3", "by": "Pat", "consent": sketchcraft::community::CONSENT}).to_string());
    assert_eq!(sub["ok"], true, "{sub}");
    let (hub, fake) = signed_in(Fake::default());
    hub.send(&sub).unwrap();
    let f = fake.lock().unwrap();
    assert!(!f.messages[0].contains('#') && !f.pulls[0]["asked"]["title"].as_str().unwrap().contains('#'), "{:?}", f.messages);
    let body = f.pulls[0]["asked"]["body"].as_str().unwrap();
    let block = body.split("```").nth(1).unwrap();
    assert!(body.matches("```").count() == 2 && block.contains("fixes #12") && block.contains("@someone") && block.contains("closes #3"), "{body}");
}
