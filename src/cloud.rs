#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn password_requires_an_active_assigned_store() {
        let mut profile = json!([{"id":"a","company_id":"b","role":"inventor",
            "companies":{"id":"b","name":"Test","status":"active"}}]);
        let login = |rows: &serde_json::Value| {
            password(" A@Example.Org ", " secret ", |path, body, token| {
                Ok(match path {
                    "/auth/v1/token?grant_type=password" => {
                        assert_eq!(
                            body,
                            Some(json!({"email":"a@example.org","password":"secret"}))
                        );
                        json!({"access_token":"temporary","user":{"id":"a"}})
                    }
                    "/rest/v1/rpc/get_app_access_status" => json!({"maintenance_mode":false}),
                    _ => {
                        assert_eq!(token, Some("temporary"));
                        rows.clone()
                    }
                })
            })
        };
        assert_eq!(login(&profile).unwrap().company, "Test");
        profile[0]["companies"]["status"] = json!("suspended");
        assert!(login(&profile).is_err());
        assert!(login(&json!([])).is_err());
    }
}

use serde_json::{Value, json};
use zeroize::Zeroizing;

type Result<T> = std::result::Result<T, &'static str>;
const DENIED: &str = "Cloud access denied. Check your account and company status.";
const FAILED: &str = "Cloud unavailable. Check your connection or use local books.";

#[cfg(feature = "rune")]
pub mod actions;

pub struct Report {
    pub title: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

#[derive(Clone, Default, PartialEq)]
pub struct Lookup {
    pub table: &'static str,
    pub offset: usize,
    pub party: String,
    pub search: String,
    pub from: String,
    pub to: String,
    pub kind: String,
}

pub enum Retry {
    Page { stale: bool },
    #[cfg(feature = "rune")]
    Debt(Vec<String>),
}

#[cfg_attr(test, derive(Default))]
pub struct Account {
    pub query: Lookup,
    pub retry: Option<Retry>,
    pub row_ids: Vec<String>,
    pub report: Option<Report>,
    #[cfg(feature = "rune")]
    pub outcome: Option<String>,
    #[cfg(feature = "rune")]
    pub submission: Option<actions::Submission>,
    state: String,
    pub review: Option<Review>,
    pub page: Vec<String>,
    pub archive: Vec<String>,
    pub listing: Option<(&'static str, usize, bool)>,
    pub company: String,
    pub role: String,
    pub id: String,
    user: String,
    token: Zeroizing<String>,
}

type Request<'a> = dyn Fn(&str, Option<Value>, Option<&str>) -> Result<Value> + 'a;

pub fn password(
    email: &str,
    password: &str,
    request: impl Fn(&str, Option<Value>, Option<&str>) -> Result<Value>,
) -> Result<Account> {
    let email = email.trim().to_lowercase();
    let password = password.trim();
    if !email.contains('@') || password.is_empty() {
        return Err("Enter your registered email and password.");
    }
    let session = request(
        "/auth/v1/token?grant_type=password",
        Some(json!({"email":email,"password":password})),
        None,
    )?;
    access(session, false, &request)
}

fn access(session: Value, google: bool, request: &Request) -> Result<Account> {
    let user = &session["user"];
    if google
        && !user["identities"].as_array().is_some_and(|ids| {
            ids.iter()
                .any(|i| i["provider"] == "google" && i["user_id"] == user["id"])
        })
    {
        return Err(DENIED);
    }
    let id = user["id"].as_str().filter(|s| safe(s)).ok_or(DENIED)?;
    let token = session["access_token"]
        .as_str()
        .filter(|s| safe(s))
        .ok_or(DENIED)?;
    let status = request(
        "/rest/v1/rpc/get_app_access_status",
        Some(json!({})),
        Some(token),
    )?;
    if status["maintenance_mode"] != false {
        return Err(DENIED);
    }
    let path =
        format!("/rest/v1/user_profiles?id=eq.{id}&select=*,companies(id,name,status,state_code)");
    let profiles = request(&path, None, Some(token))?;
    let [profile] = profiles.as_array().ok_or(DENIED)?.as_slice() else {
        return Err(DENIED);
    };
    let company = &profile["companies"];
    let company_id = profile["company_id"]
        .as_str()
        .filter(|s| safe(s))
        .ok_or(DENIED)?;
    let role = profile["role"].as_str().ok_or(DENIED)?;
    if profile["id"] != id
        || company["id"] != company_id
        || company["status"] != "active"
        || !matches!(role, "admin" | "inventor")
        || profile.get("is_active").is_some_and(|v| v != true)
        || profile.get("status").is_some_and(|v| v != "active")
    {
        return Err(DENIED);
    }
    Ok(Account {
        query: Lookup::default(),
        retry: None,
        row_ids: vec![],
        #[cfg(feature = "rune")]
        submission: None,
        #[cfg(feature = "rune")]
        outcome: None,
        state: company["state_code"].as_str().unwrap_or_default().into(),
        review: None,
        page: vec![],
        archive: vec![],
        listing: None,
        report: None,
        company: company["name"].as_str().ok_or(DENIED)?.into(),
        role: role.into(),
        id: company_id.into(),
        user: id.into(),
        token: Zeroizing::new(token.into()),
    })
}

fn safe(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn origin() -> Result<String> {
    #[cfg(test)]
    if std::env::var_os("SHOPPI_DISPOSABLE").is_some() {
        return Ok("http://127.0.0.1:54321".into());
    }
    let project =
        std::env::var("SHOPPI_SUPABASE_PROJECT").map_err(|_| "Cloud sign-in is not configured.")?;
    if !project.is_empty()
        && project
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    {
        return Ok(format!("https://{project}.supabase.co"));
    }
    Err(FAILED)
}

#[cfg(test)]
thread_local! {
    static REQUESTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static FAIL_READ: std::cell::Cell<&'static str> = const { std::cell::Cell::new("") };
}

pub fn request(path: &str, body: Option<Value>, token: Option<&str>) -> Result<Value> {
    #[cfg(test)]
    REQUESTS.with(|count| count.set(count.get() + 1));
    #[cfg(test)]
    if body.is_none() && FAIL_READ.with(|slot| {
        if !slot.get().is_empty() && path.starts_with(&format!("/rest/v1/{}?", slot.get())) {
            slot.set("");
            true
        } else {
            false
        }
    }) {
        return Err(FAILED);
    }
    send(&origin()?, path, body, token)
}

fn send(origin: &str, path: &str, body: Option<Value>, token: Option<&str>) -> Result<Value> {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let key = std::env::var("SHOPPI_SUPABASE_KEY").map_err(|_| FAILED)?;
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    let anon = key
        .split('.')
        .nth(1)
        .and_then(|value| URL_SAFE_NO_PAD.decode(value).ok())
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .is_some_and(|claims| claims["role"] == "anon");
    if !safe(&key) || !(key.starts_with("sb_publishable_") || anon) {
        return Err(FAILED);
    }
    // Disable curlrc and redirects. Pass the body and bearer through stdin only.
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new(r"C:\Windows\System32\curl.exe");
        cmd.creation_flags(0x08000000);
        cmd
    };
    #[cfg(not(windows))]
    let mut command = Command::new("/usr/bin/curl");
    let mut config = Zeroizing::new(format!("header = \"apikey: {key}\"\n"));
    if let Some(token) = token {
        if !safe(token) {
            return Err(DENIED);
        }
        config.push_str(&format!("header = \"Authorization: Bearer {token}\"\n"));
    }
    if let Some(body) = body {
        config.push_str(&format!("data-raw = {}\n", json!(body.to_string())));
    }
    let mut child = command
        .args([
            "-q",
            "-gs",
            "--write-out",
            "%{http_code}",
            "--max-time",
            "15",
            "--max-filesize",
            "8388608",
            "-H",
            "Content-Type: application/json",
            "-K",
            "-",
            "--url",
            &format!("{origin}{path}"),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| FAILED)?;
    let written = child
        .stdin
        .take()
        .ok_or(FAILED)?
        .write_all(config.as_bytes());
    let response = child.wait_with_output().map_err(|_| FAILED)?;
    written.map_err(|_| FAILED)?;
    if !response.status.success() {
        return Err(FAILED);
    }
    let (data, code) = response.stdout.split_last_chunk::<3>().ok_or(FAILED)?;
    #[cfg(test)]
    if origin == "http://127.0.0.1:54321" && code[0] != b'2' && path.starts_with("/rest/") {
        if let Ok(error) = serde_json::from_slice::<Value>(data) {
            eprintln!(
                "Disposable REST error {} {}",
                error["code"], error["message"]
            );
        }
    }
    match code {
        b"408" | b"429" => Err(FAILED),
        [b'4', _, _] => Err(DENIED),
        [b'2', _, _] => serde_json::from_slice(data).map_err(|_| FAILED),
        _ => Err(FAILED),
    }
}

#[cfg(all(test, feature = "rune", feature = "encrypted"))]
#[test]
fn disposable_supabase() {
    if std::env::var_os("SHOPPI_DISPOSABLE").is_none() {
        return;
    }
    let login = |email: &str| {
        password(email, "synthetic-only-987", |p, b, t| {
            send("http://127.0.0.1:54321", p, b, t)
        })
    };
    let admin = login(" ADMIN@example.org ").unwrap();
    assert_eq!(admin.role, "admin");
    use crate::store::{Role, StaffChange, Store};
    let local = Store::local(50).unwrap();
    let owner = ("owner", "synthetic year");
    #[cfg(feature = "rune")]
    if let Ok(phase) = std::env::var("SHOPPI_PHASE")
        && phase.starts_with("year-") {
        let year = login("year@example.org").unwrap();
        let reviewed = year.review(10, owner.0.into(), owner.1).unwrap();
        let activate = phase == "year-activate";
        assert_eq!(reviewed.review.as_ref().unwrap().verified, activate);
        let account = reviewed.stage(owner.1, &std::sync::atomic::AtomicBool::new(false)).unwrap();
        if activate {
            let local = Store::local(10).unwrap();
            assert!(local.unlock(owner).is_err());
            assert_eq!(account.archive.len(), 1096);
            assert!(account.archive.iter().any(|text| text.contains("Tracked ×") && text.contains("GST ₹")));
            let rows = request("/rest/v1/stock_items?select=id,current_stock&name=eq.Tracked",
                               None, Some(&account.token)).unwrap();
            assert_eq!(rows[0]["current_stock"].as_f64(), Some(107.));
            let product = rows[0]["id"].as_str().unwrap();
            let fields = ["INV/20251231/004", "2025-12-31", product, "1", "", "10"];
            let account = account
                .prepare(actions::Action::Sale, fields.map(String::from).to_vec())
                .unwrap()
                .submit(&actions::Handoff::default())
                .unwrap()
                .acknowledge()
                .unwrap();
            assert!(account.submission.is_none());
            // Use the site's posting RPC directly for the next bill.
            request("/rest/v1/rpc/create_sales_invoice_v2", Some(json!({
                "header":{"invoice_no":"INV/20251231/005","invoice_date":"2025-12-31",
                          "grand_total":10,"amount_paid":10,"taxable_subtotal":10,"cgst_total":0,"sgst_total":0},
                "lines":[{"item_id":product,"quantity":1}],
                "ref":"00000000-0000-4000-8000-000000000090","invoice":"00000000-0000-4000-8000-000000000091"
            })), Some(&account.token)).unwrap();
        }
        return;
    }
    let rotated = ("owner", "synthetic replacement");
    if std::env::var("SHOPPI_PHASE").as_deref() == Ok("resume") {
        let reviewed = admin.review(50, owner.0.into(), owner.1).unwrap();
        let review = reviewed.review.as_ref().unwrap();
        assert!(!review.verified && !review.rejected && review.attempt != review.transfer);
        let prior = std::fs::read(&review.backup).unwrap();
        local.change_password(owner, rotated.1).unwrap();
        let fresh = login("admin@example.org").unwrap().review(50, rotated.0.into(), rotated.1).unwrap();
        let replacement = fresh.review.as_ref().unwrap();
        assert!(replacement.fresh && replacement.backup != review.backup);
        assert_eq!(replacement.attempt, review.attempt);
        assert_eq!(replacement.transfer, review.transfer);
        let path = replacement.backup.clone();
        fresh.stage(rotated.1, &false.into()).unwrap();
        assert_eq!(prior, std::fs::read(&review.backup).unwrap());
        assert_eq!(Store::read_backup(&review.backup, 50, owner).unwrap().len(), 1);
        assert_eq!(Store::read_backup(&path, 50, rotated).unwrap().len(), 1);
        return;
    }
    if std::env::var("SHOPPI_PHASE").as_deref() == Ok("activate") {
        let owner = rotated;
        let reviewed = admin.review(50, owner.0.into(), owner.1).unwrap();
        assert!(reviewed.review.as_ref().unwrap().verified);
        assert!(!reviewed.review.as_ref().unwrap().fresh);
        let session = local.unlock(owner).unwrap();
        let mut snapshot = session.portable(50, &reviewed.id, owner).unwrap();
        snapshot.transfer = reviewed.review.as_ref().unwrap().attempt.clone();
        session.fence(50, &snapshot).unwrap();
        // Lose the acknowledgement after commit and restart before resolution.
        reviewed.rpc(snapshot.call("activate")).unwrap();
        drop(session);
        assert!(local.unlock(owner).is_err());
        let resolved = login("admin@example.org").unwrap().review(50, owner.0.into(), owner.1).unwrap();
        assert!(resolved.page[0].contains("read only"));
        assert!(local.unlock(owner).is_err());
        assert_eq!(local.archive_invoices(owner).unwrap()[0].1, 23600);
        assert_eq!(resolved.rpc(snapshot.call("activate")).unwrap()["state"], "active");
        return;
    }
    local.setup(owner).unwrap();
    let local = local.unlock(owner).unwrap();
    for (name, role) in [("manager", Role::Admin), ("clerk", Role::Inventor)] {
        local
            .manage(50, StaffChange::Create((name, "synthetic password"), role))
            .unwrap();
    }
    local
        .post(
            50,
            &crate::store::Sale {
                submission: crate::store::uuid().unwrap(),
                buyer: crate::store::uuid().unwrap(),
                lines: vec![crate::store::Line {
                    product: crate::store::uuid().unwrap(),
                    units: 2,
                    amount: 23600,
                }],
                collected: 3600,
                note: "Synthetic".repeat(8000),
            },
        )
        .unwrap();
    let snapshot = local.portable(50, &admin.id, owner).unwrap();
    assert!(snapshot.count() > 1);
    let rpc = |body: Value, account: &Account| {
        send(
            "http://127.0.0.1:54321",
            "/rest/v1/rpc/pc_transfer",
            Some(body),
            Some(&account.token),
        )
    };
    let review = rpc(snapshot.call("review"), &admin).unwrap();
    assert_eq!(review["users"]["owner"]["id"], admin.user);
    assert_eq!(review["users"]["manager"]["role"], "admin");
    assert_eq!(review["users"]["clerk"]["role"], "inventor");
    let south = login("south@example.org").unwrap();
    let populated = local.portable(50, &south.id, owner).unwrap();
    assert!(rpc(populated.call("review"), &south).is_err());
    assert!(
        rpc(
            snapshot.call("review"),
            &login("staff@example.org").unwrap()
        )
        .is_err()
    );
    let mut bad = snapshot.call("review");
    bad["manifest"]["version"] = json!(2);
    assert!(rpc(bad, &admin).is_err());
    let mut bad = snapshot.call("review");
    bad["manifest"]["staff"] = json!({});
    assert!(rpc(bad, &admin).is_err());
    let mut full = snapshot.call("review");
    full["manifest"]["bytes"] = json!(20000001);
    assert!(rpc(full, &admin).is_err());
    let mut wrong = snapshot.call("review");
    wrong["manifest"]["destination"] = json!("00000000-0000-4000-8000-000000000002");
    assert!(rpc(wrong, &admin).is_err());
    let mut begin = snapshot.call("begin");
    begin["manifest"]["users"] = review["users"].clone();
    assert_eq!(rpc(begin.clone(), &admin).unwrap()["next"], 0);
    let mut part = snapshot.call("part");
    part["part_no"] = json!(0);
    part["data64"] = json!("YWJj");
    assert!(rpc(part.clone(), &admin).is_err());
    part["data64"] = json!(snapshot.part(0).unwrap());
    assert_eq!(rpc(part.clone(), &admin).unwrap()["next"], 1);
    assert_eq!(rpc(part, &admin).unwrap()["next"], 1);
    assert_eq!(rpc(begin.clone(), &admin).unwrap()["next"], 1);
    drop(local);
    let reviewed = admin.review(50, owner.0.into(), owner.1).unwrap();
    assert_eq!(
        reviewed.review.as_ref().unwrap().transfer,
        snapshot.transfer
    );
    let cancelled = std::sync::atomic::AtomicBool::new(true);
    assert!(reviewed.stage(owner.1, &cancelled).is_err());
    drop(Store::local(50).unwrap().unlock(owner).unwrap());
    let admin = login("admin@example.org")
        .unwrap()
        .review(50, owner.0.into(), owner.1)
        .unwrap();
    let admin = admin
        .stage(owner.1, &std::sync::atomic::AtomicBool::new(false))
        .unwrap();
    assert_eq!(rpc(begin, &admin).unwrap()["complete"], true);
    let backup = Store::local_root()
        .unwrap()
        .join("Shoppi")
        .join(format!("before-upgrade-{}.shoppi", snapshot.transfer));
    assert_eq!(Store::read_backup(&backup, 50, owner).unwrap().len(), 1);
    assert_eq!(login("staff@example.org").unwrap().role, "inventor");
    #[cfg(feature = "rune")]
    actions::rehearse(login("staff@example.org").unwrap(), south, admin);
    for denied in ["suspended", "unknown", "unassigned", "missing", "inactive"] {
        assert!(login(&format!("{denied}@example.org")).is_err());
    }
}

#[test]
fn callback_requires_matching_host_path_and_single_code() {
    let verify = |s: &str| callback(s, "127.0.0.1:1234", "/auth/nonce");
    assert_eq!(
        verify("GET /auth/nonce?code=abc HTTP/1.1\r\nHost: 127.0.0.1:1234\r\n\r\n"),
        Some("abc".into())
    );
    for query in [
        "other?code=abc",
        "nonce?code=",
        "nonce?error=denied",
        "nonce?code=x&code=y",
    ] {
        assert_eq!(
            verify(&format!(
                "GET /auth/{query} HTTP/1.1\r\nHost: 127.0.0.1:1234\r\n\r\n"
            )),
            None
        );
    }
    assert_eq!(
        verify("GET /auth/nonce?code=abc HTTP/1.1\r\nHost: attacker\r\n\r\n"),
        None
    );
    assert!(
        access(
            json!({"user":{"id":"a","identities":[]},"access_token":"abc"}),
            true,
            &|_, _, _| panic!()
        )
        .is_err()
    );
}

fn callback(message: &str, host: &str, path: &str) -> Option<String> {
    let mut lines = message.split_once("\r\n\r\n")?.0.lines();
    let code = lines
        .next()?
        .strip_prefix("GET ")?
        .strip_prefix(path)?
        .strip_prefix("?code=")?
        .strip_suffix(" HTTP/1.1")?;
    let mut hosts = lines
        .filter_map(|h| h.split_once(':'))
        .filter(|(k, _)| k.eq_ignore_ascii_case("host"));
    (hosts.next()?.1.trim() == host && hosts.next().is_none() && safe(code))
        .then(|| code.to_owned())
}

fn browser(url: &str) -> Result<()> {
    #[cfg(windows)]
    let mut command = {
        let mut cmd = std::process::Command::new(r"C:\Windows\System32\rundll32.exe");
        cmd.arg("url.dll,FileProtocolHandler");
        cmd
    };
    #[cfg(not(windows))]
    let mut command = std::process::Command::new("/usr/bin/xdg-open");
    let mut child = command.arg(url).spawn().map_err(|_| FAILED)?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

pub fn site(path: &str) -> Result<()> {
    let host = std::env::var("SHOPPI_WEB_HOST").map_err(|_| "Shoppi website is not configured.")?;
    if !host
        .split('.')
        .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
    {
        return Err(FAILED);
    }
    browser(&format!("https://{host}{path}"))
}

pub fn google(cancel: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Result<Account> {
    let origin = origin()?;
    if request("/auth/v1/settings", None, None)?["external"]["google"] != true {
        return Err("Google sign-in is unavailable.");
    }
    authorize_google(&origin, &cancel, browser, &request)
}

fn authorize_google(
    origin: &str,
    cancel: &std::sync::atomic::AtomicBool,
    browser: impl FnOnce(&str) -> Result<()>,
    request: &Request,
) -> Result<Account> {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
    use sha2::{Digest, Sha256};
    use std::{
        io::{Read, Write},
        net::TcpListener,
        time::{Duration, Instant},
    };

    let mut bytes = [0; 64];
    getrandom::getrandom(&mut bytes).map_err(|_| FAILED)?;
    let verifier = Zeroizing::new(B64.encode(&bytes[..32]));
    let challenge = B64.encode(Sha256::digest(verifier.as_bytes()));
    let nonce = B64.encode(&bytes[32..]);
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|_| FAILED)?;
    listener.set_nonblocking(true).map_err(|_| FAILED)?;
    let port = listener.local_addr().map_err(|_| FAILED)?.port();
    let redirect = format!("http%3A%2F%2F127.0.0.1%3A{port}%2Fauth%2F{nonce}");
    let cancelled = || cancel.load(std::sync::atomic::Ordering::Acquire);
    if cancelled() {
        return Err(DENIED);
    }
    browser(&format!(
        "{origin}/auth/v1/authorize?provider=google&prompt=select_account&code_challenge_method=s256&code_challenge={challenge}&redirect_to={redirect}"
    ))?;
    let start = Instant::now();
    while !cancelled() && start.elapsed().as_secs() < 180 {
        let mut stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            _ => return Err(FAILED),
        };
        stream
            .set_read_timeout(Some(Duration::from_secs(1)))
            .map_err(|_| FAILED)?;
        let mut buf = [0; 8192];
        let mut len = 0;
        let until = Instant::now() + Duration::from_secs(2);
        while Instant::now() < until && !cancelled() {
            match stream.read(&mut buf[len..]) {
                Ok(0) | Err(_) => break,
                Ok(n) => len += n,
            }
            if buf[..len].windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
        let code = callback(
            std::str::from_utf8(&buf[..len]).unwrap_or_default(),
            &format!("127.0.0.1:{port}"),
            &format!("/auth/{nonce}"),
        );
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Type: text/plain\r\n\r\nReturn to Shoppi to check sign-in.");
        if let Some(code) = code
            && !cancelled()
        {
            let session = request(
                "/auth/v1/token?grant_type=pkce",
                Some(json!({"auth_code":code,"code_verifier":verifier.as_str()})),
                None,
            )?;
            return access(session, true, request);
        }
    }
    Err("Google sign-in cancelled or timed out.")
}

#[cfg_attr(test, derive(Default))]
pub struct Review {
    pub verified: bool,
    pub rejected: bool,
    pub fresh: bool,
    backup: std::path::PathBuf,
    attempt: String,
    replacing: Option<String>,
    pub local: u64,
    pub owner: String,
    pub transfer: String,
    pub summary: Vec<String>,
    mapping: Value,
}

#[cfg(all(test, feature = "rune"))]
impl Review {
    pub(crate) fn confirmation(rejected: bool, verified: bool, fresh: bool) -> Self {
        Self { rejected, verified, fresh, ..Default::default() }
    }
}

impl Account {
    fn rpc(&self, body: Value) -> Result<Value> {
        request("/rest/v1/rpc/pc_transfer", Some(body), Some(&self.token))
    }

    pub fn refresh(&mut self) -> Result<()> {
        let user = request("/auth/v1/user", None, Some(&self.token))?;
        let current = access(
            json!({"access_token":self.token.as_str(),"user":user}),
            false,
            &request,
        )?;
        if current.user != self.user || current.id != self.id || current.role != self.role {
            return Err(DENIED);
        }
        self.state = current.state;
        self.company = current.company;
        self.clear_listing();
        self.retry = None;
        Ok(())
    }

    fn clear_listing(&mut self) {
        self.listing = None;
        self.row_ids.clear();
        self.report = None;
        self.page.clear();
        self.archive.clear();
    }

    pub fn retry_read(mut self) -> Result<Self> {
        match self.retry.take() {
            Some(Retry::Page { stale }) => {
                let query = self.query.clone();
                self.load_or_retry(query, stale)
            }
            #[cfg(feature = "rune")]
            Some(Retry::Debt(fields)) => self.prepare(actions::Action::Payment, fields),
            None => Err(DENIED),
        }
    }

    pub fn browse(self, table: &'static str, offset: usize) -> Result<Self> {
        self.lookup(Lookup { table, offset, ..Default::default() })
    }

    pub fn lookup(self, query: Lookup) -> Result<Self> {
        let stale = self.listing.is_some() && self.query == query;
        self.load_or_retry(query, stale)
    }

    fn load_or_retry(mut self, query: Lookup, stale: bool) -> Result<Self> {
        self.query = query;
        match self.load_page() {
            Ok(()) => Ok(self),
            Err(FAILED) => {
                self.clear_listing();
                self.retry = Some(Retry::Page { stale });
                self.page.push(if stale {
                    "Refresh failed. Previous results are stale and hidden."
                } else {
                    "Records unavailable. Retry this lookup."
                }.into());
                Ok(self)
            }
            Err(error) => Err(error),
        }
    }

    fn load_page(&mut self) -> Result<()> {
        self.refresh()?;
        let Lookup { table, offset, .. } = self.query;
        let fields = match table {
            "categories" => "name,slug",
            "purchase_order_items" => {
                "purchase_order_id,item_name,quantity_ordered,quantity_received"
            }
            "stock_items" => "name,sku,current_stock,status",
            "parties" => "name,party_type,current_balance",
            "invoices" => "invoice_no,invoice_date,grand_total,balance_due",
            "purchase_orders" => "po_number,supplier_name,total_cost,status",
            "vouchers" => "voucher_date,voucher_number,party_name,total_amount",
            "user_profiles" if self.role == "admin" => "username,role,email",
            _ => return Err(DENIED),
        };
        let fields = format!("id,{fields}");
        let mut path = format!(
            "/rest/v1/{table}?company_id=eq.{}&select=company_id,{fields}&order=id&limit=51&offset={offset}",
            self.id
        );
        let q = &self.query;
        if !q.party.is_empty() {
            if table != "vouchers" || !safe(&q.party) { return Err(DENIED); }
            path.push_str(&format!("&party_id=eq.{}", q.party));
        }
        let encode = |text: &str| text.bytes().map(|b| format!("%{b:02X}")).collect::<String>();
        if !q.search.is_empty() {
            let field = match table {
                "invoices" => "invoice_no",
                "parties" => "name",
                "purchase_orders" => "po_number",
                "vouchers" => "voucher_number",
                _ => return Err(DENIED),
            };
            path.push_str(&format!("&{field}=ilike.*{}*", encode(&q.search)));
        }
        if table == "vouchers" || table == "invoices" {
            let field = if table == "invoices" { "invoice_date" } else { "voucher_date" };
            for (op, value) in [("gte", &q.from), ("lte", &q.to)] {
                if !value.is_empty() {
                    path.push_str(&format!("&{field}={op}.{}", encode(value)));
                }
            }
        }
        if table == "vouchers" && !q.kind.is_empty() {
            path.push_str(&format!("&voucher_type=eq.{}", encode(&q.kind)));
        }
        let rows = request(&path, None, Some(&self.token))?;
        if !q.party.is_empty() {
            self.page.push(format!("Customer ledger · {}", q.party));
        }
        self.page.push(fields.replace(',', " · ").replace('_', " "));
        let rows = rows.as_array().ok_or(FAILED)?;
        self.listing = Some((table, offset, rows.len() > 50));
        if rows.is_empty() {
            self.page.push("No records".into());
        }
        let mut report = Report {
            title: format!("{} · Page {}", table.replace('_', " "), offset / 50 + 1),
            columns: fields
                .split(',')
                .skip(1)
                .map(|s| s.replace('_', " "))
                .collect(),
            rows: vec![],
        };
        for row in rows.iter().take(50) {
            if row["company_id"] != self.id {
                return Err(DENIED);
            }
            let amounts: &[&str] = match table {
                "parties" => &["current_balance"],
                "vouchers" => &["total_amount"],
                "invoices" => &["grand_total", "balance_due"],
                "purchase_orders" => &["total_cost"],
                _ => &[],
            };
            if amounts.iter().any(|column| !row[*column].is_number()) {
                return Err(FAILED);
            }
            self.row_ids
                .push(row["id"].as_str().filter(|s| safe(s)).ok_or(FAILED)?.into());
            let values: Vec<_> = fields
                .split(',')
                .map(|key| match &row[key] {
                    Value::String(s) => s.clone(),
                    Value::Null => "—".into(),
                    v => v.to_string(),
                })
                .collect();
            self.page.push(values.join(" · "));
            report.rows.push(values.into_iter().skip(1).collect());
        }
        self.report = Some(report);
        Ok(())
    }

    pub fn review(mut self, local: u64, owner: String, password: &str) -> Result<Self> {
        if self.role != "admin" {
            return Err(DENIED);
        }
        self.refresh()?;
        let login = (owner.as_str(), password);
        let store = crate::store::Store::local(local).map_err(|_| DENIED)?;
        if let Some(transfer) = store.pending_transfer(login, &self.id).map_err(|_| DENIED)? {
            return self.resolve_transfer(local, login, &transfer);
        }
        let session = crate::store::Store::local(local)
            .and_then(|s| s.unlock(login))
            .map_err(|_| DENIED)?;
        let snapshot = session
            .portable(local, &self.id, login)
            .map_err(|_| "Check owner credentials, staff and unfinished imports.")?;
        let root = crate::store::Store::local_root()
            .map_err(|_| FAILED)?
            .join("Shoppi");
        let (backup, fresh) = session
            .safety_destination(local, login, &root, &snapshot)
            .map_err(|_| "Safety copy differs or cannot be verified. Check backup storage.")?;
        drop(session);
        let response = self.rpc(snapshot.call("review"))?;
        if response["destination"] != self.id {
            return Err(DENIED);
        }
        let mapping = response["users"].clone();
        let mut summary = vec![format!(
            "{} bytes · {} bytes available",
            snapshot.manifest["bytes"], response["capacity"]
        )];
        for (name, account) in mapping.as_object().ok_or(DENIED)? {
            let kind = if account["owner"] == true {
                "Owner · Admin"
            } else {
                account["role"].as_str().ok_or(DENIED)?
            };
            summary.push(format!(
                "{name} · {kind} → {}",
                account["id"].as_str().ok_or(DENIED)?
            ));
        }
        for (table, n) in snapshot.manifest["counts"].as_object().ok_or(FAILED)? {
            summary.push(format!("{table} · {n}"));
        }
        let replacing = response["replace"].as_str().map(String::from);
        if let Some(old) = &replacing {
            summary.push(format!("Local records changed. Staging will replace unactivated transfer {old}."));
        }
        let attempt = response["attempt"]
            .as_str()
            .unwrap_or(&snapshot.transfer)
            .to_owned();
        let rejected = response["rejected"] == true;
        summary.push(format!("Attempt {attempt}"));
        if fresh {
            summary.push(format!(
                "Earlier copy unreadable. Preserve it and create a fresh encrypted copy at {}",
                backup.display()
            ));
        }
        if rejected {
            summary.push("Rejected. Retry stages the same books under a new attempt.".into());
        }
        self.review = Some(Review {
            rejected,
            attempt,
            backup,
            fresh,
            replacing,
            verified: response["verified"] == true,
            local,
            owner,
            summary,
            transfer: snapshot.transfer,
            mapping,
        });
        Ok(self)
    }

    fn resolve_transfer(self, id: u64, login: (&str,&str), transfer: &str) -> Result<Self> {
        let result = self.rpc(json!({"action":"resolve","destination":self.id,
            "transfer_id":transfer,"manifest":{}}))
            .map_err(|_| "Local writes locked. Review this upgrade online to resolve it.")?;
        self.finish_transfer(id, login, transfer, result)
    }

    fn finish_transfer(mut self, id: u64, login: (&str,&str), transfer: &str, reply: Value) -> Result<Self> {
        if reply["transfer"] != transfer {
            return Err(DENIED);
        }
        let accepted = match reply["state"].as_str() {
            Some("active") => true,
            Some("rejected") => false,
            _ => return Err(FAILED),
        };
        let store = crate::store::Store::local(id).map_err(|_| DENIED)?;
        let content = reply["content"].as_str().unwrap_or(transfer);
        store.finish_transfer(transfer, content, accepted).map_err(|_| DENIED)?;
        if accepted {
            self.page = vec!["Cloud books active. Local archive · read only".into()];
            for (invoice, amount) in store.archive_invoices(login).map_err(|_| DENIED)? {
                self.archive.push(format!("{invoice}\nTotal ₹{}.{:02}", amount / 100, amount % 100));
            }
        } else {
            self.page = vec!["Transfer rejected. Continue with local books.".into()];
        }
        Ok(self)
    }

    pub fn stage(mut self, password: &str, cancel: &std::sync::atomic::AtomicBool) -> Result<Self> {
        let review = self.review.take().ok_or(DENIED)?;
        if cancel.load(std::sync::atomic::Ordering::Acquire) {
            return Err("Transfer interrupted.");
        }
        self.refresh()?;
        let login = (review.owner.as_str(), password);
        let id = review.local;
        // A fresh Store owns the per-company file lock exclusively for the upload.
        let session = crate::store::Store::local(id)
            .and_then(|s| s.unlock(login))
            .map_err(|_| DENIED)?;
        let mut snapshot = session.portable(id, &self.id, login).map_err(|_| DENIED)?;
        if snapshot.transfer != review.transfer {
            return Err("Local records changed. Review again.");
        }
        let root = crate::store::Store::local_root()
            .map_err(|_| FAILED)?
            .join("Shoppi");
        let (path, fresh) = session
            .safety_destination(id, login, &root, &snapshot)
            .map_err(|_| "Could not verify the encrypted safety backup.")?;
        if path != review.backup || fresh != review.fresh {
            return Err("Backup changed. Review again.");
        }
        session
            .safety_copy(id, login, &path, &snapshot)
            .map_err(|_| "Could not verify the encrypted safety backup.")?;
        snapshot.transfer = review.attempt;
        if review.verified {
            let status = self.rpc(snapshot.call("status"))?;
            if status["state"] != "verified"
                || status["transfer"] != snapshot.transfer
                || status["content"].as_str().unwrap_or(&snapshot.transfer) != review.transfer
                || status["counts"] != snapshot.manifest["counts"]
                || cancel.load(std::sync::atomic::Ordering::Acquire) {
                return Err("Check the transfer again before activation.");
            }
            session.fence(id, &snapshot).map_err(|_| DENIED)?;
            let result = self.rpc(snapshot.call("activate"));
            drop(session);
            if let Ok(reply) = result
                && reply["transfer"] == snapshot.transfer
                && matches!(reply["state"].as_str(), Some("active" | "rejected")) {
                return self.finish_transfer(id, login, &snapshot.transfer, reply);
            }
            return self.resolve_transfer(id, login, &snapshot.transfer);
        }
        let mut body = snapshot.call(if review.rejected { "retry" } else { "begin" });
        body["manifest"]["users"] = review.mapping;
        if let Some(old) = review.replacing {
            body["replaces"] = json!(old);
        }
        if cancel.load(std::sync::atomic::Ordering::Acquire) {
            return Err("Transfer interrupted.");
        }
        let mut reply = self.rpc(body)?;
        if review.rejected {
            snapshot.transfer = reply["attempt"].as_str().ok_or(FAILED)?.to_owned();
        }
        for _ in 0..snapshot.count() {
            if reply["complete"] == true {
                break;
            }
            if cancel.load(std::sync::atomic::Ordering::Acquire) {
                return Err("Transfer interrupted.");
            }
            let index = reply["next"].as_u64().ok_or(FAILED)? as usize;
            let mut body = snapshot.call("part");
            body["part_no"] = json!(index);
            body["data64"] = json!(snapshot.part(index).ok_or(FAILED)?);
            reply = self.rpc(body)?;
        }
        if reply["complete"] != true {
            return Err(FAILED);
        }
        drop(session);
        self.page = vec![format!(
            "Staged {}. Review again after server verification. Local books remain authoritative. Backup saved to {}",
            snapshot.transfer,
            path.display()
        )];
        Ok(self)
    }
}

impl crate::store::Snapshot {
    fn call(&self, action: &str) -> Value {
        json!({"destination":self.manifest["destination"],"transfer_id":self.transfer,"manifest":self.manifest,"action":action})
    }
}

#[test]
fn google_link_cannot_bypass_maintenance_or_receive_platform_access() {
    let verify = |maintenance: bool, role: &str| {
        access(
            json!({"access_token":"session","user":{"id":"u","identities":[{"provider":"google","user_id":"u"}]}}),
            true,
            &|path, _, _| {
                Ok(if path.contains("get_app_access_status") {
                    json!({"maintenance_mode":maintenance,"is_platform_admin":true})
                } else {
                    json!([{"id":"u","company_id":"s","role":role,"companies":{"id":"s","name":"Store","status":"active"}}])
                })
            },
        )
    };
    assert!(verify(true, "admin").is_err());
    assert!(verify(false, "platform_admin").is_err());
    assert_eq!(verify(false, "inventor").unwrap().role, "inventor");
}

#[test]
fn browser_redirect_exchanges_the_bound_code_once_and_cancel_stops_before_exchange() {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use sha2::{Digest, Sha256};
    use std::{
        cell::RefCell,
        io::Write,
        net::TcpStream,
        sync::atomic::{AtomicBool, Ordering},
    };
    let cancelled = AtomicBool::new(false);
    let challenge = RefCell::new(String::new());
    let launch = |url: &str| {
        let (head, redirect) = url.split_once("&redirect_to=http%3A%2F%2F").unwrap();
        assert!(head.contains("provider=google&prompt=select_account"));
        *challenge.borrow_mut() = head.split_once("&code_challenge=").unwrap().1.to_owned();
        let (host, nonce) = redirect.split_once("%2Fauth%2F").unwrap();
        let host = host.replace("%3A", ":");
        let mut socket = TcpStream::connect(&host).unwrap();
        write!(
            socket,
            "GET /auth/{nonce}?code=one HTTP/1.1\r\nHost: {host}\r\n\r\n"
        )
        .unwrap();
        Ok(())
    };
    let result = authorize_google(
        "https://test.invalid",
        &cancelled,
        launch,
        &|path, body, _| {
            Ok(match path {
                "/auth/v1/token?grant_type=pkce" => {
                    let body = body.unwrap();
                    assert_eq!(body["auth_code"], "one");
                    let verifier = body["code_verifier"].as_str().unwrap();
                    assert_eq!(
                        URL_SAFE_NO_PAD.encode(Sha256::digest(verifier)),
                        *challenge.borrow()
                    );
                    json!({"access_token":"temporary","user":{"id":"a","identities":[{"provider":"google","user_id":"a"}]}})
                }
                "/rest/v1/rpc/get_app_access_status" => json!({"maintenance_mode":false}),
                _ => {
                    json!([{"id":"a","role":"admin","company_id":"b","companies":{"id":"b","name":"North","status":"active"}}])
                }
            })
        },
    );
    assert_eq!(result.unwrap().company, "North");
    let cancel = |_: &str| {
        cancelled.store(true, Ordering::Release);
        Ok(())
    };
    assert!(
        authorize_google(
            "https://test.invalid",
            &cancelled,
            cancel,
            &|_, _, _| panic!()
        )
        .is_err()
    );
}
