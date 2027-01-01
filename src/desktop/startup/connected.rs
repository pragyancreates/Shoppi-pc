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
    handoff: Option<Arc<cloud::actions::Handoff>>,
    account: Option<Account>,
    expires: f64,
    selected: Option<usize>,
    action: Option<cloud::actions::Action>,
    fields: Vec<TextEdit>,
    choosing: Option<usize>,
    filters: Vec<TextEdit>,
}

impl Drop for State {
    fn drop(&mut self) {
        if let Some(h) = &self.handoff {
            h.cancel();
        }
        self.cancelled.store(true, Ordering::Release);
    }
}

#[test]
fn back_cancels_only_before_dispatch_and_never_clears_a_pending_result() {
    for sent in [false, true] {
        let mut state = Startup::launch(Ok(vec![]));
        state.page = Page::Cloud;
        let (worker, pending) = mpsc::channel();
        let handoff = Arc::new(cloud::actions::Handoff::default());
        if sent {
            assert!(handoff.dispatch());
        }
        state.connected.handoff = Some(handoff.clone());
        state.connected.pending = Some(pending);
        let mut rt = rune::Runtime::new(state, super::view, (900., 900.), rune::Env::new(false, 1.));
        rt.frame(0.1);
        let label = if sent { "Submission pending" } else { "Preparing submission" };
        assert!(rt.accessibility_tree().nodes.iter().any(|(_, n)| {
            n.label().is_some_and(|text| text.contains(label))
        }));
        rt.click("back");
        rt.frame(0.1);
        assert!(worker.send(Err("Delayed response")).is_err());
        assert!(!handoff.dispatch());
        assert_eq!(handoff.sent(), sent);
    }
}

#[test]
fn outstanding_results_and_upgrade_confirmations_have_distinct_actions() {
    for (outcome, rejected, verified, fresh, label) in [
        (true, false, false, false, "Acknowledge result"),
        (false, true, false, false, "Retry rejected transfer"),
        (false, false, true, false, "Activate cloud books"),
        (false, false, true, true, "Create fresh copy and activate"),
        (false, false, false, true, "Create fresh copy and stage"),
        (false, true, false, true, "Create fresh copy and retry"),
    ] {
        let mut state = Startup::launch(Ok(vec![super::Company {
            id: 11, label: "Local fixture".into(),
        }]));
        state.page = Page::Cloud;
        let mut account = Account::default();
        account.company = "Synthetic".into();
        account.role = "admin".into();
        if outcome {
            account.outcome = Some("previous".into());
            account.page = vec!["Saved. Do not repeat.".into()];
        } else {
            state.connected.selected = Some(0);
            account.review = Some(cloud::Review::confirmation(rejected, verified, fresh));
        }
        state.connected.account = Some(account);
        let mut rt = rune::Runtime::new(state, super::view, (900., 1800.), rune::Env::new(false, 1.));
        rt.frame(0.1);
        let tree = rt.accessibility_tree();
        let named = |label: &str| tree.nodes.iter().any(|(_, n)| n.label() == Some(label));
        assert!(named(label), "{label}");
        assert!(!named("Collect cash receipt"));
        if outcome {
            rt.click("sign-out");
        } else {
            rt.click("cancel-upgrade");
        }
        rt.frame(0.1);
        assert!(!rt.accessibility_tree().nodes.iter().any(|(_, n)| n.label() == Some(label)));
    }
}

#[test]
fn cloud_controls_follow_the_current_role_and_sign_out_clears_the_form() {
    use serde_json::json;
    for role in ["admin", "inventor"] {
        let mut state = Startup::launch(Ok(vec![super::Company {
            id: 11,
            label: "Local fixture".into(),
        }]));
        state.page = Page::Cloud;
        state.connected.account = Some(
            cloud::password("staff@example.org", "fixture", |path, _, _| {
                Ok(match path {
                    "/auth/v1/token?grant_type=password" => {
                        json!({"access_token":"test","user":{"id":"a"}})
                    }
                    "/rest/v1/rpc/get_app_access_status" => json!({"maintenance_mode":false}),
                    _ => json!([{"id":"a","company_id":"b","role":role,
                    "companies":{"id":"b","name":"Synthetic","status":"active"}}]),
                })
            })
            .unwrap(),
        );
        let mut rt =
            rune::Runtime::new(state, super::view, (900., 1800.), rune::Env::new(false, 1.));
        rt.frame(0.1);
        let tree = rt.accessibility_tree();
        let named = |label: &str| tree.nodes.iter().any(|(_, n)| n.label() == Some(label));
        for action in cloud::actions::ACTIONS {
            assert_eq!(
                named(action.form().1),
                action.allowed(role),
                "{}",
                action.form().1
            );
        }
        assert_eq!(named("Review upgrade from Local fixture"), role == "admin");
        assert_eq!(named("WhatsApp status in browser"), role == "admin");
        for forbidden in ["Send WhatsApp invoice", "Resend WhatsApp invoice"] {
            assert!(!named(forbidden));
        }
        rt.click("cloud-sale");
        rt.frame(0.1);
        let tree = rt.accessibility_tree();
        assert!(
            tree.nodes
                .iter()
                .any(|(id, n)| *id == tree.focus && n.label() == Some("Invoice number"))
        );
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Choose item"))
        );
        rt.click("sign-out");
        rt.frame(0.1);
        let tree = rt.accessibility_tree();
        assert!(
            tree.nodes
                .iter()
                .any(|(id, n)| *id == tree.focus && n.label() == Some("Registered email"))
        );
        assert!(
            !tree
                .nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Invoice number"))
        );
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
                if account.review.is_none() {
                    self.connected.selected = None;
                }
                if !account.archive.is_empty() {
                    self.replacement = TextEdit::new("");
                }
                let q = &account.query;
                self.connected.filters = [&q.search, &q.from, &q.to, &q.kind].into_iter()
                    .map(|value| TextEdit::new(value)).collect();
                let retry = account.retry.is_some();
                self.connected.account = Some(account);
                if self.connected.expires == 0. {
                    self.connected.expires = tx.clock() + 900.;
                }
                tx.wake_at(self.connected.expires);
                tx.focus_when_shown(
                    if retry {
                        "retry-read"
                    } else if self.connected.choosing.is_some() {
                        "back-to-form"
                    } else {
                        "sign-out"
                    },
                    true,
                );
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
        self.connected.handoff = None;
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
        if account.outcome.is_some() {
            for line in &account.page {
                form = form.child(caption(line.clone()).w_full().wrap());
            }
            return form.child(button(p, "acknowledge", "Acknowledge result", |s, tx| {
                if let Some(a) = s.connected.account.take() {
                    s.connect(tx, move |_| a.acknowledge());
                }
            }));
        }
        if account.retry.is_some() {
            for line in &account.page {
                form = form.child(caption(line.clone()).wrap());
            }
            return form.child(button(p, "retry-read", "Retry lookup", |s, tx| {
                if let Some(a) = s.connected.account.take() {
                    s.connect(tx, move |_| a.retry_read());
                }
            })).child(button(p, "cancel-read", "Cancel lookup", |s, tx| {
                if let Some(a) = &mut s.connected.account {
                    a.page.clear();
                    a.retry = None;
                }
                s.connected.choosing = None;
                tx.focus_when_shown("sign-out", true);
            }));
        }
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
                form=form.child(caption(if review.verified {
                    "Server verified. Activating makes the local archive read only. All future writes must use the cloud. Confirm with your local owner password."
                } else {
                    "Confirm with your local owner password. Shoppi will lock this company during staging and save an encrypted backup. Activation is separate."
                }).wrap().w_full());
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
            return if let Some(review) = &account.review {
                form.child(button(
                    p,
                    "confirm",
                    if review.fresh && review.verified {
                        "Create fresh copy and activate"
                    } else if review.fresh && review.rejected {
                        "Create fresh copy and retry"
                    } else if review.fresh {
                        "Create fresh copy and stage"
                    } else if review.rejected {
                        "Retry rejected transfer"
                    } else if review.verified {
                        "Activate cloud books"
                    } else {
                        "Back up and stage or resume transfer"
                    },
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
        if let Some(index) = self.connected.choosing {
            form = form.child(button(p, "back-to-form", "Back to form", move |s, tx| {
                s.connected.choosing = None;
                tx.focus_when_shown(format!("cloud-field-{index}"), true);
            }));
            if let (Some(report), Some((table, offset, more))) = (&account.report, account.listing)
            {
                form = form.child(caption(report.columns.join(" · ")).w_full().wrap());
                if report.rows.is_empty() {
                    form = form.child(caption("No records"));
                }
                for (i, (id, row)) in account.row_ids.iter().zip(&report.rows).enumerate() {
                    let id = id.clone();
                    let order = (table == "purchase_order_items").then(|| row[0].clone());
                    let label = format!("{} · {}", row.join(" · "), &id[..id.len().min(8)]);
                    form = form.child(button(p, &format!("pick-{i}"), &label, move |s, tx| {
                        if let Some(order) = &order {
                            s.connected.fields[0] = TextEdit::new(order);
                        }
                        s.connected.fields[index] = TextEdit::new(&id);
                        s.connected.choosing = None;
                        tx.focus_when_shown(format!("cloud-field-{index}"), true);
                    }));
                }
                form = Self::cloud_pages(form, p, table, offset, more);
            }
            return form;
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
                let label = label.split(" (").next().unwrap_or(label);
                let table = match label {
                    "Category ID" => "categories",
                    "Item ID" => "stock_items",
                    "Supplier ID" | "Customer ID" => "parties",
                    "Order ID" => "purchase_orders",
                    "Order line ID" => "purchase_order_items",
                    "Receipt voucher ID" => "vouchers",
                    "Staff ID" => "user_profiles",
                    _ => continue,
                };
                let title = format!("Choose {}", label.trim_end_matches(" ID").to_lowercase());
                form = form.child(button(p, &format!("choose-{i}"), &title, move |s, tx| {
                    if let Some(a) = s.connected.account.take() {
                        s.connected.choosing = Some(i);
                        s.connect(tx, move |_| a.browse(table, 0));
                    }
                }));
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
                        let handoff = Arc::new(cloud::actions::Handoff::default());
                        s.connected.handoff = Some(handoff.clone());
                        s.connect(tx, move |_| a.submit(&handoff));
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
        if !account.archive.is_empty() {
            let label = "Find archived invoice by number, date or item";
            let term = self.replacement.text.trim().to_lowercase();
            form = form.child(caption(label)).child(
                super::super::field(p, &self.replacement, label.into()).w_full()
                    .key("archive-search").on_edit(|s: &mut Startup| &mut s.replacement),
            );
            let mut found = account.archive.iter().filter(|line| line.to_lowercase().contains(&term)).peekable();
            if found.peek().is_none() {
                form = form.child(caption("No matching invoices."));
            }
            for detail in found.by_ref().take(10) {
                form = form.child(caption(detail.clone()).w_full().wrap());
            }
            if found.next().is_some() {
                form = form.child(caption("Showing the latest 10 matches. Refine your search to see older bills."));
            }
        }
        if let Some((table, offset, more)) = account.listing {
            if matches!(table, "invoices" | "parties" | "vouchers" | "purchase_orders") {
                let count = match table { "vouchers" => 4, "invoices" => 3, _ => 1 };
                for (index, label) in ["Find by name or number", "From YYYY-MM-DD", "To YYYY-MM-DD", "Voucher type"]
                    .into_iter().take(count).enumerate()
                {
                    form = form.child(caption(label)).child(
                        super::super::field(p, &self.connected.filters[index], label.into()).w_full()
                            .key(format!("filter-{index}"))
                            .on_edit(move |s: &mut Startup| &mut s.connected.filters[index]),
                    );
                }
                form = form.child(button(p, "apply-cloud", "Apply filters", |s, tx| {
                    if let Some(a) = s.connected.account.take() {
                        let mut q = a.query.clone();
                        q.offset = 0;
                        [q.search, q.from, q.to, q.kind] = std::array::from_fn::<_, 4, _>(|i|
                            s.connected.filters[i].text.trim().to_owned());
                        s.connect(tx, move |_| a.lookup(q));
                    }
                }));
                if table == "parties" {
                    for (index, id) in account.row_ids.iter().enumerate() {
                        let Some(row) = account.report.as_ref().and_then(|r| r.rows.get(index)) else { continue };
                        if row[1] != "customer" { continue; }
                        let party = id.clone();
                        form = form.child(button(p, &format!("ledger-{index}"), &format!("Ledger · {}", row[0]), move |s, tx| {
                            if let Some(a) = s.connected.account.take() {
                                let q = cloud::Lookup { table: "vouchers", party: party.clone(), ..Default::default() };
                                s.connect(tx, move |_| a.lookup(q));
                            }
                        }));
                    }
                }
            }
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
            form = Self::cloud_pages(form, p, table, offset, more);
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

    fn cloud_pages(
        mut form: El,
        p: &theme::Palette,
        table: &'static str,
        offset: usize,
        more: bool,
    ) -> El {
        for (key, label, target, show) in [
            (
                "older",
                "Previous 50",
                offset.saturating_sub(50),
                offset > 0,
            ),
            ("newer", "Next 50", offset + 50, more),
            ("refresh-cloud", "Refresh records", offset, true),
        ] {
            if show {
                form = form.child(button(p, key, label, move |s, tx| {
                    if let Some(a) = s.connected.account.take() {
                        let mut query = a.query.clone();
                        query.table = table;
                        query.offset = target;
                        s.connect(tx, move |_| a.lookup(query));
                    }
                }));
            }
        }
        form
    }

    pub(super) fn cloud_form(&self, p: &theme::Palette) -> El {
        let form = col().w_full().gap(10.);
        if self.connected.pending.is_some() {
            let message = match &self.connected.handoff {
                Some(h) if h.sent()=>"Submission pending. Back leaves this screen. Sign in again to check the result.",
                Some(_)=>"Preparing submission. Back cancels only before sending. Check the result on return.",
                None => "Connecting… Go back to cancel.",
            };
            return form.child(caption(message).wrap().role("status").label(message));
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
