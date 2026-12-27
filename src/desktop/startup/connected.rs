use super::{El, Page, Startup, TextEdit, Tx, caption, col, onboarding::button, theme};
use crate::cloud::{self, Account};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use zeroize::Zeroizing;

#[derive(Default)]
pub(super) struct State {
    pending: Option<mpsc::Receiver<Result<Account, &'static str>>>,
    cancelled: Arc<AtomicBool>,
    account: Option<Account>,
    expires: f64,
}

impl Drop for State {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

impl Startup {
    fn cloud_login(&mut self, tx: &mut Tx) {
        let email = self.name.text.to_string();
        let password = Zeroizing::new(self.password.text.to_string());
        self.password = TextEdit::new("");
        self.connect(tx, move |_| {
            cloud::password(&email, &password, cloud::request)
        });
    }

    fn connect(
        &mut self,
        tx: &mut Tx,
        task: impl FnOnce(Arc<AtomicBool>) -> Result<Account, &'static str> + Send + 'static,
    ) {
        if self.connected.pending.is_some() {
            return;
        }
        let (send, receive) = mpsc::channel();
        self.notice = "";
        self.connected.pending = Some(receive);
        let cancel = self.connected.cancelled.clone();
        std::thread::spawn(move || {
            let _ = send.send(task(cancel));
        });
        tx.focus_when_shown("back", true);
        tx.wake_at(tx.clock() + 0.1);
    }

    pub(super) fn poll_connected(&mut self, tx: &mut Tx) -> bool {
        if self.connected.account.is_some() && tx.clock() >= self.connected.expires {
            self.go(Page::Cloud, tx);
            return true;
        }
        let Some(channel) = &self.connected.pending else {
            return false;
        };
        match channel.try_recv() {
            Err(mpsc::TryRecvError::Empty) => {
                tx.wake_at(tx.clock() + 0.1);
                return false;
            }
            Ok(Ok(account)) => {
                self.connected.account = Some(account);
                self.connected.expires = tx.clock() + 900.;
                tx.wake_at(self.connected.expires);
                tx.focus_when_shown("sign-out", true);
            }
            result => {
                self.notice = result
                    .ok()
                    .and_then(Result::err)
                    .unwrap_or("Connection interrupted.");
                tx.focus_when_shown("cloud-email", true);
            }
        }
        self.connected.pending = None;
        true
    }

    pub(super) fn cloud_form(&self, p: &theme::Palette) -> El {
        let form = col().w_full().gap(10.);
        if self.connected.pending.is_some() {
            return form.child(caption("Signing in… Go back to cancel."));
        }
        if let Some(account) = &self.connected.account {
            return form
                .child(caption(format!("{} · {}", account.company, account.role)))
                .child(button(p, "sign-out", "Sign out", |s, tx| {
                    s.go(Page::Cloud, tx)
                }));
        }
        form.child(
            caption(
                "Sign in with your registered email. Local books are never uploaded automatically.",
            )
            .w_full()
            .wrap(),
        )
        .child(caption("Registered email"))
        .child(
            super::super::field(p, &self.name, "Registered email".into())
                .w_full()
                .key("cloud-email")
                .on_edit(|s: &mut Startup| &mut s.name)
                .on_submit(|_: &mut Startup, tx| tx.focus("cloud-password", true)),
        )
        .child(caption("Cloud password"))
        .child(
            super::super::field(p, &self.password, "Cloud password".into())
                .w_full()
                .secure()
                .key("cloud-password")
                .on_edit(|s: &mut Startup| &mut s.password)
                .on_submit(Self::cloud_login),
        )
        .child(button(p, "start", "Sign in", Self::cloud_login))
        .child(button(
            p,
            "google",
            "Continue with linked Google",
            |s, tx| {
                s.password = TextEdit::new("");
                s.connect(tx, cloud::google)
            },
        ))
        .child(caption("Separate browser sessions"))
        .child(button(
            p,
            "website",
            "Website and browser installation",
            |s, _| {
                s.notice = cloud::site("/").err().unwrap_or_default();
            },
        ))
        .child(button(
            p,
            "platform",
            "Platform administrator login",
            |s, _| {
                s.notice = cloud::site("/admin/login").err().unwrap_or_default();
            },
        ))
    }
}
