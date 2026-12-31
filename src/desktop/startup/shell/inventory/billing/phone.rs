use super::*;
use rustls::{
    ServerConfig, ServerConnection, StreamOwned,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

type Error = Box<dyn std::error::Error>;
const LIFETIME: Duration = Duration::from_secs(300);

#[test]
fn local_tls_pairing_requires_qr_and_accepts_one_batch() {
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let mut roots = rustls::RootCertStore::empty();
    roots.add(cert.cert.der().clone()).unwrap();
    let config = ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(
            vec![cert.cert.der().clone()],
            rustls::pki_types::PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der()).into(),
        )
        .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let expires = Instant::now() + LIFETIME;
    let (tx, rx) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let config = Arc::new(config);
        let mut saved = None;
        for _ in 0..6 {
            let (socket, _) = listener.accept().unwrap();
            serve(
                socket,
                config.clone(),
                "secret",
                2,
                expires,
                &tx,
                &mut saved,
            )
            .unwrap();
        }
    });
    let client = Arc::new(
        rustls::ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth(),
    );
    for (token, body, ok) in [
        ("wrong", "A", false),
        ("secret", "A\nB\nC", false),
        ("secret", "A\na", false),
        (
            "secret",
            r#"{"model":"  Desk  lamp ","serials":["A","B"]}"#,
            true,
        ),
        (
            "secret",
            r#"{"model":"  Desk  lamp ","serials":["A","B"]}"#,
            true,
        ),
        ("secret", "C", false),
    ] {
        let conn =
            rustls::ClientConnection::new(client.clone(), "localhost".try_into().unwrap()).unwrap();
        let mut stream = StreamOwned::new(conn, TcpStream::connect(addr).unwrap());
        let content = if body.starts_with('{') {
            "Content-Type: application/json\r\n"
        } else {
            ""
        };
        write!(stream,"POST /serials HTTP/1.1\r\nAuthorization: Bearer {token}\r\n{content}Content-Length: {}\r\n\r\n{body}",body.len()).unwrap();
        stream.flush().unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert_eq!(response.starts_with("HTTP/1.1 200"), ok);
        assert!(response.ends_with("\r\n\r\n"));
    }
    worker.join().unwrap();
    assert_eq!(
        serde_json::to_value(rx.recv().unwrap()).unwrap(),
        serde_json::json!({"model":"  Desk  lamp ","serials":["A","B"]})
    );
    assert!(rx.try_recv().is_err());
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Batch {
    #[serde(default)]
    model: String,
    serials: Vec<String>,
}

pub(super) struct Pairing {
    qr: rune::Pixels,
    expires: Instant,
    incoming: mpsc::Receiver<Batch>,
    serials: Vec<String>,
    model: TextEdit,
    choices: Vec<(String, String)>,
    target: Option<(Option<String>, String, usize, String)>,
    _cancel: mpsc::Sender<()>,
}

fn qr_image(url: &str) -> Result<(usize, Vec<u8>), Error> {
    let code = qrcode::QrCode::new(url)?;
    let width = code.width();
    let side = (width + 8) * 6;
    let mut rgba = Vec::with_capacity(side * side * 4);
    for y in 0..side {
        for x in 0..side {
            let black = (24..side - 24).contains(&x)
                && (24..side - 24).contains(&y)
                && code[(x / 6 - 4, y / 6 - 4)] == qrcode::Color::Dark;
            let c = if black { 0 } else { 255 };
            rgba.extend([c, c, c, 255]);
        }
    }
    Ok((side, rgba))
}

#[test]
fn pairing_qr_preserves_the_local_https_fragment() {
    let url = "https://192.168.1.25:8443/#synthetic-only";
    let (side, rgba) = qr_image(url).unwrap();
    let luma = rgba.iter().step_by(4).copied().collect();
    let result = rxing::helpers::detect_in_luma(luma, side as u32, side as u32, None).unwrap();
    assert_eq!(result.getText(), url);
    assert_eq!(LIFETIME, Duration::from_secs(300));
}

#[test]
fn cancelled_and_expired_sessions_release_the_listener() {
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let config = Arc::new(
        ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(
                vec![cert.cert.der().clone()],
                rustls::pki_types::PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der()).into(),
            )
            .unwrap(),
    );
    for duration in [Duration::ZERO, LIFETIME] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let pair = Pairing::listen(listener, config.clone(), 1, Instant::now() + duration).unwrap();
        assert_eq!(pair.expired(), duration.is_zero());
        if duration.is_zero() {
            assert_eq!(
                pair.incoming.recv_timeout(Duration::from_secs(3)),
                Err(mpsc::RecvTimeoutError::Disconnected)
            );
        }
        drop(pair);
        let until = Instant::now() + Duration::from_secs(3);
        while TcpListener::bind(addr).is_err() {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Pairing {
    fn start(limit: usize) -> Result<Self, Error> {
        // The offline native replay supplies only the external device response.
        if let Some(value) = super::super::super::replay_outcome("phone") {
            let batch: Batch = serde_json::from_str(&value)?;
            return Ok(Self {
                qr: rune::Pixels::from_rgba(1, 1, vec![0; 4]),
                expires: Instant::now() + LIFETIME,
                incoming: mpsc::channel().1,
                serials: batch.serials,
                model: TextEdit::new(&batch.model),
                choices: vec![],
                target: None,
                _cancel: mpsc::channel().0,
            });
        }
        let ip: Ipv4Addr = std::env::var("SHOPPI_SCAN_IP")?.parse()?;
        if !ip.is_private() {
            return Err("Use a private LAN address".into());
        }
        let certs = CertificateDer::pem_file_iter(
            std::env::var_os("SHOPPI_SCAN_CERT").ok_or("Missing cert")?,
        )?
        .collect::<Result<Vec<_>, _>>()?;
        let key = PrivateKeyDer::from_pem_file(
            std::env::var_os("SHOPPI_SCAN_KEY").ok_or("Missing key")?,
        )?;
        let config = Arc::new(
            ServerConfig::builder()
                .with_no_client_auth()
                .with_single_cert(certs, key)?,
        );
        let listener = TcpListener::bind((ip, 8443))?;
        Self::listen(listener, config, limit, Instant::now() + LIFETIME)
    }

    fn listen(
        listener: TcpListener,
        config: Arc<ServerConfig>,
        limit: usize,
        expires: Instant,
    ) -> Result<Self, Error> {
        listener.set_nonblocking(true)?;
        let token = format!("{:032x}", u128::from_be_bytes(uuid()?));
        let (side, rgba) = qr_image(&format!("https://{}/#{token}", listener.local_addr()?))?;
        let qr = rune::Pixels::from_rgba(side as u32, side as u32, rgba);
        let (tx, incoming) = mpsc::channel();
        let (cancel, stop) = mpsc::channel();
        std::thread::spawn(move || {
            let mut saved = None;
            while Instant::now() < expires
                && matches!(stop.try_recv(), Err(mpsc::TryRecvError::Empty))
            {
                match listener.accept() {
                    Ok((socket, peer)) if matches!(peer.ip(),std::net::IpAddr::V4(v) if v.is_private()) =>
                    {
                        let _ = serve(
                            socket,
                            config.clone(),
                            &token,
                            limit,
                            expires,
                            &tx,
                            &mut saved,
                        );
                    }
                    Ok(_) => (),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        if !matches!(
                            stop.recv_timeout(Duration::from_millis(50)),
                            Err(mpsc::RecvTimeoutError::Timeout)
                        ) {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });
        Ok(Self {
            qr,
            expires,
            incoming,
            serials: vec![],
            model: TextEdit::new(""),
            choices: vec![],
            target: None,
            _cancel: cancel,
        })
    }

    pub(super) fn expired(&self) -> bool {
        Instant::now() >= self.expires
    }
    pub(super) fn refresh(&mut self) {
        if let Ok(batch) = self.incoming.try_recv() {
            if !self.expired() {
                self.serials = batch.serials;
                self.model = TextEdit::new(&batch.model);
            }
        }
    }
    pub(super) fn view(&self, mut el: El, p: &theme::Palette) -> El {
        let seconds = self
            .expires
            .saturating_duration_since(Instant::now())
            .as_secs();
        el = el.child(
            caption(format!(
                "Local Wi-Fi · {}:{:02} remaining",
                seconds / 60,
                seconds % 60
            ))
            .role("status"),
        );
        if self.serials.is_empty() {
            el.child(
                caption(
                    "Scan with your phone on the same Wi-Fi. Only the optional model and serials are sent to this PC.",
                )
                .wrap(),
            )
            .child(
                rune::col()
                    .pixels(&self.qr)
                    .w(246.)
                    .h(246.)
                    .label("Phone pairing QR code"),
            )
        } else {
            el = el
                .child(caption(format!("Received · {}", self.serials.join(", "))).wrap())
                .child(
                    inventory_field(p, &self.model, "Phone model (optional)".into())
                        .key("phone-model")
                        .w_full()
                        .on_edit(|s: &mut Startup| {
                            let pair = s.shell.bill.pairing.as_mut().expect("mounted phone editor");
                            pair.choices.clear();
                            &mut pair.model
                        }),
                )
                .child(button(p, "use-phone", "Use phone serials", |s, tx| {
                    s.accept_phone(None, tx)
                }));
            for (key, label) in &self.choices {
                let key = key.clone();
                el = el.child(button(
                    p,
                    &format!("phone-choice-{key}"),
                    &format!("Use {label}"),
                    move |s, tx| s.accept_phone(Some(&key), tx),
                ));
            }
            el
        }
    }
}

impl Startup {
    pub(super) fn pair_phone(&mut self, tx: &mut Tx) {
        let b = &mut self.shell.bill;
        let limit = b.fields[4]
            .text
            .trim()
            .parse::<usize>()
            .unwrap_or(0)
            .min(50);
        let limit = if self.shell.current.slug == "purchase-orders" {
            1
        } else {
            limit
        };
        if limit == 0 {
            return self.feedback("Check quantity and existing serials.", tx);
        }
        match Pairing::start(limit) {
            Ok(mut pair) => {
                pair.target = Some((
                    b.created.clone(),
                    b.fields[3].text.to_string(),
                    b.lines.len(),
                    b.fields[4].text.to_string(),
                ));
                b.message.clear();
                b.pairing = Some(pair);
                tx.focus_when_shown("cancel-scan", true);
                tx.wake_at(tx.clock() + 0.25);
            }
            Err(_) => {
                b.message="Phone pairing unavailable. Check local IP, HTTPS certificate and port 8443. Manual entry is available.".into();
                tx.focus_when_shown("bill-10", true);
            }
        }
    }

    fn accept_phone(&mut self, choice: Option<&str>, tx: &mut Tx) {
        let Page::Open(session, i, ..) = &self.page else {
            return;
        };
        let id = self.companies[*i].id;
        let b = &mut self.shell.bill;
        let Some(pair) = &mut b.pairing else { return };
        if pair.expired()
            || pair.target.as_ref()
                != Some(&(
                    b.created.clone(),
                    b.fields[3].text.to_string(),
                    b.lines.len(),
                    b.fields[4].text.to_string(),
                ))
        {
            b.message =
                "Phone target changed or expired. Cancel and pair again for this line.".into();
            return;
        }
        if self.shell.current.slug == "purchase-orders" {
            let Some(code) = pair.serials.first().cloned() else {
                return;
            };
            b.pairing = None;
            self.accept_order_code(&code, tx);
            return;
        }
        if !pair.model.text.trim().is_empty() {
            let matches = match session.model_items(id, &pair.model.text) {
                Ok(matches) => matches,
                Err(_) => {
                    b.message = "Cannot read model choices. Retry.".into();
                    return;
                }
            };
            let selected = choice.and_then(|key| matches.iter().find(|item| item.id == key));
            let candidate =
                selected.or_else(|| (choice.is_none() && matches.len() == 1).then(|| &matches[0]));
            let current = b
                .created
                .clone()
                .or_else(|| session.exact_item(id, &b.fields[3].text).ok().map(|v| v.id));
            let conflict = candidate.is_some_and(|v| {
                current.as_ref().is_some_and(|key| key != &v.id) || b.created.is_none()
            });
            if candidate.is_none() || (conflict && selected.is_none()) {
                pair.choices = matches
                    .iter()
                    .map(|v| {
                        (
                            v.id.clone(),
                            format!(
                                "{} · {} · {} · {} units{}",
                                v.name,
                                v.model,
                                v.sku,
                                b.fields[4].text,
                                if b.created.as_ref() == Some(&v.id) {
                                    ""
                                } else {
                                    " · replace edits and serials"
                                }
                            ),
                        )
                    })
                    .collect();
                b.message = if matches.is_empty() { "Unknown model. Correct the phone model or clear it to use the manual selection." }
                    else { "Choose the intended model. The manual selection has not been changed." }.into();
                return;
            }
            if let Some(item) = candidate {
                let serials = pair.serials.clone();
                let Ok(item) = session.catalog_item(id, &item.id) else {
                    b.message = "Item unavailable.".into();
                    return;
                };
                let matched = current.as_ref() == Some(&item.id);
                if let Err(message) = b.select_product(&item, Some(&serials), true, matched) {
                    b.message = message.into();
                    return;
                }
                b.pairing = None;
                self.effect("serial", tx);
                tx.focus_when_shown("bill-10", true);
                return;
            }
        }
        let serials = pair.serials.clone();
        // Retain the batch when serial validation fails so it can be corrected.
        let accepted = self.accept_scans(serials, tx);
        let b = &mut self.shell.bill;
        if accepted {
            b.pairing = None;
            self.effect("serial", tx);
        } else if let Some(pair) = &mut b.pairing {
            pair.target = Some((
                b.created.clone(),
                b.fields[3].text.to_string(),
                b.lines.len(),
                b.fields[4].text.to_string(),
            ));
        }
    }
}

fn serve(
    socket: TcpStream,
    config: Arc<ServerConfig>,
    token: &str,
    limit: usize,
    expires: Instant,
    tx: &mpsc::Sender<Batch>,
    saved: &mut Option<Batch>,
) -> Result<(), Error> {
    socket.set_read_timeout(Some(Duration::from_secs(3)))?;
    socket.set_write_timeout(Some(Duration::from_secs(3)))?;
    let mut stream = StreamOwned::new(ServerConnection::new(config)?, socket);
    let mut buf = [0; 32768];
    let mut len = 0;
    let deadline = expires.min(Instant::now() + Duration::from_secs(6));
    let (status, page) = loop {
        let n = stream.read(&mut buf[len..])?;
        if n == 0 || Instant::now() >= deadline {
            return Err("Request expired".into());
        }
        len += n;
        let mut headers = [httparse::EMPTY_HEADER; 48];
        let mut req = httparse::Request::new(&mut headers);
        let httparse::Status::Complete(offset) = req.parse(&buf[..len])? else {
            continue;
        };
        if offset > 8192 {
            break ("400 Bad Request", "");
        }
        if req.method == Some("GET") && req.path == Some("/") {
            break ("200 OK", include_str!("phone.html"));
        }
        let header = |name: &str| {
            req.headers
                .iter()
                .find(|h| h.name.eq_ignore_ascii_case(name))
                .map(|h| h.value)
        };
        if req.method != Some("POST")
            || req.path != Some("/serials")
            || header("Authorization") != Some(format!("Bearer {token}").as_bytes())
            || header("Transfer-Encoding").is_some()
        {
            break ("403 Forbidden", "");
        }
        let size = std::str::from_utf8(header("Content-Length").ok_or("Missing length")?)?
            .parse::<usize>()?;
        if size > buf.len() - offset {
            break ("413 Too Large", "");
        }
        if len < offset + size {
            continue;
        }
        let body = std::str::from_utf8(&buf[offset..offset + size])?;
        let batch: Batch = if header("Content-Type") == Some(b"application/json".as_slice()) {
            serde_json::from_str(body)?
        } else {
            Batch {
                model: String::new(),
                serials: body.lines().map(|v| v.trim().to_owned()).collect(),
            }
        };
        let mut seen = std::collections::HashSet::new();
        if batch.serials.is_empty()
            || batch.serials.len() > limit
            || batch.model.chars().count() > 120
            || batch.model.chars().any(char::is_control)
            || batch.serials.iter().any(|v| {
                v.is_empty()
                    || v.chars().count() > 120
                    || v.contains(',')
                    || v.chars().any(char::is_control)
                    || v.trim().is_empty()
                    || !seen.insert(v.trim().to_lowercase())
            })
            || saved.as_ref().is_some_and(|old| old != &batch)
        {
            break ("409 Conflict", "");
        }
        if saved.is_none() {
            tx.send(batch.clone())?;
            *saved = Some(batch);
        }
        break ("200 OK", "");
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; connect-src 'self'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; frame-ancestors 'none'\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{page}",
        page.len()
    )?;
    stream.conn.send_close_notify();
    stream.flush()?;
    Ok(())
}
