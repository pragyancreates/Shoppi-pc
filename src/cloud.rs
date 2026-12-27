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

pub struct Account {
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
    let path = format!("/rest/v1/user_profiles?id=eq.{id}&select=*,companies(id,name,status)");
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

pub fn request(path: &str, body: Option<Value>, token: Option<&str>) -> Result<Value> {
    send(&origin()?, path, body, token)
}

fn send(origin: &str, path: &str, body: Option<Value>, token: Option<&str>) -> Result<Value> {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let key = std::env::var("SHOPPI_SUPABASE_KEY").map_err(|_| FAILED)?;
    if !safe(&key) || !(key.starts_with("sb_publishable_") || key.starts_with("eyJ")) {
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
            "-gfs",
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
    if response.status.code() == Some(22) {
        return Err(DENIED);
    }
    if !response.status.success() {
        return Err(FAILED);
    }
    serde_json::from_slice(&response.stdout).map_err(|_| FAILED)
}

#[test]
fn disposable_supabase() {
    if std::env::var_os("SHOPPI_DISPOSABLE").is_none() {
        return;
    }
    let login = |email| {
        password(email, "synthetic-only-987", |p, b, t| {
            send("http://127.0.0.1:54321", p, b, t)
        })
    };
    assert_eq!(login(" ADMIN@example.org ").unwrap().role, "admin");
    assert_eq!(login("staff@example.org").unwrap().role, "inventor");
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
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
    use sha2::{Digest, Sha256};
    use std::{
        io::{Read, Write},
        net::TcpListener,
        time::{Duration, Instant},
    };
    let origin = origin()?;
    if request("/auth/v1/settings", None, None)?["external"]["google"] != true {
        return Err("Google sign-in is unavailable.");
    }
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
            return access(session, true, &request);
        }
    }
    Err("Google sign-in cancelled or timed out.")
}
