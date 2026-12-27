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
    selected: Option<usize>,
    action: Option<cloud::actions::Action>,
    fields: Vec<TextEdit>,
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
            cloud::password(&email, &password, cloud::request).and_then(Account::recover)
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

    pub(super) fn cloud_idle(&mut self, input: bool, tx: &mut Tx) -> bool {
        if self.connected.expires == 0. {
            return false;
        }
        if tx.clock() >= self.connected.expires {
            self.go(Page::Cloud, tx);
            return true;
        }
        if input {
            self.connected.expires = tx.clock() + 900.;
        }
        tx.wake_at(self.connected.expires);
        false
    }

    pub(super) fn poll_connected(&mut self, tx: &mut Tx) -> bool {
        if self.cloud_idle(false, tx) {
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
                if self.connected.expires == 0. {
                    self.connected.expires = tx.clock() + 900.;
                }
                tx.wake_at(self.connected.expires);
                tx.focus_when_shown("sign-out", true);
            }
            result => {
                self.connected = Default::default();
                self.admin = TextEdit::new("");
                self.replacement = TextEdit::new("");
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

    fn review_local(&mut self, tx: &mut Tx) {
        let Some(i) = self.connected.selected else {
            return;
        };
        let Some(account) = self.connected.account.take() else {
            return;
        };
        let id = self.companies[i].id;
        let password = Zeroizing::new(self.password.text.to_string());
        let owner = self.admin.text.trim().to_owned();
        self.password = TextEdit::new("");
        self.connect(tx, move |_| account.review(id, owner, &password));
    }

    fn confirm_upgrade(&mut self, tx: &mut Tx) {
        let Some(account) = self.connected.account.take() else {
            return;
        };
        let password = Zeroizing::new(self.password.text.to_string());
        self.password = TextEdit::new("");
        self.connected.selected = None;
        self.connect(tx, move |cancel| account.stage(&password, &cancel));
    }

    fn prepare_action(&mut self, tx: &mut Tx) {
        let Some(action) = self.connected.action.take() else {
            return;
        };
        let Some(account) = self.connected.account.take() else {
            return;
        };
        let fields = self
            .connected
            .fields
            .drain(..)
            .map(|v| v.text.trim().to_owned())
            .collect();
        self.connect(tx, move |_| account.prepare(action, fields));
    }

    fn connected_home(&self, mut form: El, p: &theme::Palette, account: &Account) -> El {
        form = form
            .child(
                caption(format!("{} · {}", account.company, account.role))
                    .w_full()
                    .wrap(),
            )
            .child(button(p, "sign-out", "Sign out", |s, tx| {
                s.go(Page::Cloud, tx)
            }));
        if let Some(i) = self.connected.selected {
            form = form
                .child(
                    caption(format!("Local source · {}", self.companies[i].label))
                        .w_full()
                        .wrap(),
                )
                .child(
                    caption(format!(
                        "Destination · {} ({})",
                        account.company, account.id
                    ))
                    .w_full()
                    .wrap(),
                )
                .child(button(p, "cancel-upgrade", "Cancel upgrade", |s, tx| {
                    s.connected.selected = None;
                    if let Some(a) = &mut s.connected.account {
                        a.review = None;
                    }
                    s.password = TextEdit::new("");
                    s.admin = TextEdit::new("");
                    tx.focus_when_shown("sign-out", true);
                }));
            if let Some(review) = &account.review {
                for line in &review.summary {
                    form = form.child(caption(line.clone()).w_full().wrap());
                }
                form=form.child(caption("Confirm with your local owner password. Shoppi will lock this company during staging and save an encrypted backup. Activation is separate.").wrap().w_full());
            } else {
                form=form.child(caption("Review sends record counts, hashes and staff names for verification. Use the local owner's credentials.").wrap().w_full())
                    .child(caption("Local owner username"))
                    .child(super::super::field(p,&self.admin,"Local owner username".into()).key("local-owner").w_full()
                        .on_edit(|s:&mut Startup|&mut s.admin)
                        .on_submit(|_:&mut Startup,tx|tx.focus("local-password",true)));
            }
            form = form.child(caption("Local owner password")).child(
                super::super::field(p, &self.password, "Local owner password".into())
                    .key("local-password")
                    .w_full()
                    .secure()
                    .on_edit(|s: &mut Startup| &mut s.password),
            );
            return if account.review.is_some() {
                form.child(button(
                    p,
                    "confirm",
                    "Back up and stage or resume transfer",
                    Self::confirm_upgrade,
                ))
            } else {
                form.child(button(
                    p,
                    "start",
                    "Review destination and staff",
                    Self::review_local,
                ))
            };
        }
        if let Some(action) = self.connected.action {
            let (_, title, labels) = action.form();
            form = form.child(caption(title));
            for (i, &label) in labels.iter().enumerate() {
                form = form.child(caption(label)).child(
                    super::super::field(p, &self.connected.fields[i], label.into())
                        .w_full()
                        .key(format!("cloud-field-{i}"))
                        .on_edit(move |s: &mut Startup| &mut s.connected.fields[i]),
                );
            }
            return form
                .child(button(p, "start", "Review", Self::prepare_action))
                .child(button(p, "cancel", "Cancel", |s, tx| {
                    s.connected.action = None;
                    s.connected.fields.clear();
                    tx.focus_when_shown("sign-out", true);
                }));
        }
        if let Some(submission) = &account.submission {
            form = form
                .child(caption(submission.message.clone()).w_full().wrap())
                .child(button(p, "confirm", "Confirm and save", |s, tx| {
                    if let Some(a) = s.connected.account.take() {
                        s.connect(tx, move |_| a.submit());
                    }
                }));
            {
                form = form.child(button(p, "cancel", "Cancel", |s, tx| {
                    if let Some(a) = &mut s.connected.account {
                        a.submission = None;
                    }
                    tx.focus_when_shown("sign-out", true);
                }));
            }
            return form;
        }
        for (key, label) in [
            ("stock_items", "Catalog"),
            ("categories", "Categories"),
            ("purchase_order_items", "Order lines"),
            ("parties", "Customers and suppliers"),
            ("invoices", "Invoices"),
            ("purchase_orders", "Purchase orders"),
            ("vouchers", "Daybook"),
            ("user_profiles", "Staff"),
        ] {
            if key == "user_profiles" && account.role != "admin" {
                continue;
            }
            form = form.child(button(p, key, label, move |s, tx| {
                if let Some(a) = s.connected.account.take() {
                    s.connect(tx, move |_| a.browse(key, 0));
                }
            }));
        }
        for line in &account.page {
            form = form.child(caption(line.clone()).w_full().wrap());
        }
        if let Some((table, offset, more)) = account.listing {
            form = form
                .child(caption("Save this page as PDF"))
                .child(
                    super::super::field(p, &self.replacement, "New PDF file path".into())
                        .w_full()
                        .key("cloud-pdf-path")
                        .on_edit(|s: &mut Startup| &mut s.replacement),
                )
                .child(button(p, "cloud-pdf", "Save page as A4 PDF", |s, tx| {
                    let Some(mut a) = s.connected.account.take() else {
                        return;
                    };
                    let path = std::path::PathBuf::from(s.replacement.text.trim());
                    s.connect(tx, move |_| {
                        let report = a.report.take().ok_or("No records to save.")?;
                        a.refresh()?;
                        a.page = vec![if super::shell::report_pdf(&a.company, &report, &path)
                            .is_ok()
                        {
                            "PDF saved.".into()
                        } else {
                            "Choose an unused absolute .pdf file path.".into()
                        }];
                        Ok(a)
                    });
                }));
            for (key, label, target, show) in [
                (
                    "older",
                    "Previous 50",
                    offset.saturating_sub(50),
                    offset > 0,
                ),
                ("newer", "Next 50", offset + 50, more),
            ] {
                if show {
                    form = form.child(button(p, key, label, move |s, tx| {
                        if let Some(a) = s.connected.account.take() {
                            s.connect(tx, move |_| a.browse(table, target));
                        }
                    }));
                }
            }
        }
        for action in cloud::actions::ACTIONS {
            if !action.allowed(&account.role) {
                continue;
            }
            let (key, title, labels) = action.form();
            form = form.child(button(p, &format!("cloud-{key}"), title, move |s, tx| {
                s.connected.action = Some(action);
                s.connected.fields = labels.iter().map(|_| TextEdit::new("")).collect();
                tx.focus_when_shown("cloud-field-0", true);
            }));
        }
        if account.role == "admin" {
            for (key, label, path) in [
                (
                    "cloud-users",
                    "Users and linked identities in browser",
                    "/app/settings?tab=users",
                ),
                (
                    "cloud-whatsapp",
                    "WhatsApp status in browser",
                    "/app/settings?tab=whatsapp",
                ),
            ] {
                form = form.child(button(p, key, label, move |s, _| {
                    s.notice = cloud::site(path).err().unwrap_or_default()
                }));
            }
            for (i, c) in self.companies.iter().enumerate() {
                form = form.child(button(
                    p,
                    &format!("upgrade-{i}"),
                    &format!("Review upgrade from {}", c.label),
                    move |s, tx| {
                        s.connected.selected = Some(i);
                        tx.focus_when_shown("local-owner", true);
                    },
                ));
            }
        }
        form.child(button(
            p,
            "online",
            "Open Shoppi website in a separate session",
            |s, _| {
                s.notice = cloud::site("/login").err().unwrap_or_default();
            },
        ))
    }

    pub(super) fn cloud_form(&self, p: &theme::Palette) -> El {
        let form = col().w_full().gap(10.);
        if self.connected.pending.is_some() {
            return form.child(caption("Connecting… Go back to cancel."));
        }
        if let Some(account) = &self.connected.account {
            return self.connected_home(form, p, account);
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
                s.connect(tx, |cancel|cloud::google(cancel).and_then(Account::recover))
            },
        ))
        .child(caption("Separate browser sessions · Platform login requires a password. After 30 minutes idle, the browser locks and unsaved setup details may be lost.").w_full().wrap())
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
