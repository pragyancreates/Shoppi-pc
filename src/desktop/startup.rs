use super::{AppSpec, Cx, El, ScrollSpec, TextEdit, Tx, caption, col, text, theme};
use crate::store::{Operation, PendingCompany, Role, Session, StaffChange, Store};
mod output;
mod onboarding;
use std::{fs, io, path::Path};

struct Company {
    id: u64,
    label: String,
}

// Read only picker metadata. Opening books requires an explicit sign-in.
fn companies(root: &Path) -> io::Result<Vec<Company>> {
    let entries = match fs::read_dir(root.join("Shoppi/companies")) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        result => result?,
    };
    let mut list = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let Some(id) = name.to_str().and_then(|s| s.parse::<u64>().ok()) else {
            continue;
        };
        if name != std::ffi::OsStr::new(&id.to_string()) || !entry.file_type()?.is_dir() {
            continue;
        }
        let dir = entry.path();
        if !dir.join("books.db").try_exists()? {
            continue;
        }
        let label = match fs::read_to_string(dir.join("display-name.txt")) {
            Ok(value) => value.trim().to_owned(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e),
        };
        list.push(Company { id, label });
    }
    list.sort_by_key(|company| company.id);
    for (index, company) in list.iter_mut().enumerate() {
        if company.label.is_empty() {
            company.label = format!("Local company {}", index + 1);
        }
    }
    list.sort_by(|a, b| a.label.cmp(&b.label));
    Ok(list)
}

enum Page {
    Create,
    Offline,
    Recovery(Box<PendingCompany>, String),
    Cloud,
    Picker,
    Login(usize),
    Open(Session, usize, String),
    ChangePassword(usize, String),
    Unavailable,
}

struct Startup {
    companies: Vec<Company>,
    page: Page,
    name: TextEdit,
    admin: TextEdit,
    password: TextEdit,
    replacement: TextEdit,
    delivered: bool,
    notice: &'static str,
    managing: bool,
    settings: bool,
    setup: Option<crate::store::Setup>,
    after_setup: Option<onboarding::AfterSetup>,
    details: onboarding::Details,
}

impl Startup {
    fn launch(list: io::Result<Vec<Company>>) -> Self {
        let page = match &list {
            Ok(items) if items.is_empty() => Page::Create,
            Ok(_) => Page::Picker,
            Err(_) => Page::Unavailable,
        };
        Self {
            companies: list.unwrap_or_default(),
            page,
            name: TextEdit::new(""),
            admin: TextEdit::new(""),
            password: TextEdit::new(""),
            replacement: TextEdit::new(""),
            delivered: false,
            notice: "",
            managing: false,
            settings: false,
            setup: None,
            after_setup: None,
            details: onboarding::Details::default(),
        }
    }

    fn go(&mut self, page: Page, tx: &mut Tx) {
        let focus = match page {
            Page::Create => "offline",
            Page::Offline => "company-name",
            Page::Recovery(..) => "destination",
            Page::Cloud => "back",
            Page::Picker => "company-0",
            Page::Login(_) => "username",
            Page::Open(..) => "logout",
            Page::ChangePassword(..) => "current-password",
            Page::Unavailable => "retry",
        };
        self.page = page;
        self.setup = None;
        self.after_setup = None;
        self.details = onboarding::Details::default();
        self.managing = false;
        self.settings = false;
        self.name = TextEdit::new("");
        self.admin = TextEdit::new("");
        self.password = TextEdit::new("");
        self.replacement = TextEdit::new("");
        self.delivered = false;
        self.notice = "";
        tx.focus_when_shown(focus, true);
    }

    fn check_idle(&mut self, input: bool, tx: &mut Tx) -> bool {
        let Page::Open(session, index, _) = &mut self.page else { return false };
        let now = std::time::Duration::from_secs_f64(tx.clock());
        if session.lock_if_idle(now, input) {
            let login = Page::Login(*index);
            self.go(login, tx);
            return true;
        }
        if let Some(deadline) = session.idle_deadline() {
            tx.wake_at(deadline.as_secs_f64());
        }
        false
    }

    fn prepare(&mut self, tx: &mut Tx) {
        let label = self.name.text.trim();
        if self.companies.iter().any(|c| c.label.eq_ignore_ascii_case(label)) {
            self.notice = "Choose a different company name.";
            return;
        }
        let owner = (self.admin.text.trim(), self.password.text.as_str());
        match Store::local_root().and_then(|root| Store::prepare(&root, label, owner)) {
            Ok(pending) => self.go(Page::Recovery(Box::new(pending), label.to_owned()), tx),
            Err(_) => self.notice = "Check all three fields and local storage access.",
        }
    }

    fn deliver(&mut self, print: bool) {
        let Page::Recovery(company, label) = &self.page else { return };
        let sheet = output::sheet(label, company.key());
        let result = if print {
            output::print(&sheet)
        } else {
            output::save(Path::new(self.name.text.trim()), &sheet)
        };
        self.delivered = result.is_ok();
        self.notice = match (print, result) {
            (true, Ok(())) => "Print submitted. Check the paper before confirming.",
            (true, Err(_)) => "Printing failed. Check your default printer or save a file.",
            (false, Ok(())) => "Saved. Check the file before confirming.",
            (false, Err(_)) => "Use a new, full file path outside Shoppi storage.",
        };
    }

    fn confirm(&mut self, tx: &mut Tx) {
        let Page::Recovery(company, label) = &mut self.page else { return };
        if !self.delivered {
            self.notice = "Save or print your key first.";
            return;
        }
        if company.confirm().is_err() {
            self.notice = "Could not finish setup. Check storage and retry.";
            return;
        }
        let index = self.companies.partition_point(|c| c.label < *label);
        self.companies.insert(index, Company { id: company.id(), label: label.clone() });
        self.go(Page::Login(index), tx);
    }

    fn sign_in(&mut self, tx: &mut Tx) {
        let Page::Login(index) = self.page else {
            return;
        };
        let result = Store::local(self.companies[index].id)
            .and_then(|store| store.unlock((&self.name.text, &self.password.text)));
        match result {
            Ok(session) => {
                let Ok(setup) = session.setup_state(self.companies[index].id) else {
                    self.password = TextEdit::new("");
                    self.notice = "Cannot load company setup. Try signing in again.";
                    return;
                };
                self.go(Page::Open(session, index, self.name.text.to_string()), tx);
                self.show_setup(setup, tx);
            }
            Err(error) => {
                self.notice = match error.downcast_ref::<std::fs::TryLockError>() {
                    Some(std::fs::TryLockError::WouldBlock) =>
                        "This company is already open. Close it in the other window and try again.",
                    _ => "Unable to sign in. Check your credentials and try again.",
                };
                self.password = TextEdit::new("");
                tx.focus("password", true);
            }
        }
    }

    fn team(&mut self, open: bool, tx: &mut Tx) {
        let Page::Open(session, i, _) = &self.page else { return };
        if open && session.shortcut(self.companies[*i].id, Operation::Users).is_err() {
            return;
        }
        self.managing = open;
        self.name = TextEdit::new("");
        self.admin = TextEdit::new("");
        self.password = TextEdit::new("");
        self.notice = "";
        tx.focus_when_shown(if open { "staff-name" } else { "logout" }, true);
    }

    fn save_staff(&mut self, action: StaffAction, tx: &mut Tx) {
        let Page::Open(session, i, username) = &self.page else { return };
        let name = self.name.text.trim();
        let password = self.password.text.as_str();
        let new_name = self.admin.text.trim();
        let change = match action {
            StaffAction::Create(role) => StaffChange::Create((name, password), role),
            StaffAction::Edit(role) => {
                let target = if new_name.is_empty() { name } else { new_name };
                StaffChange::Edit(name, (target, password), role)
            }
            StaffAction::Disable => StaffChange::Disable(name),
            StaffAction::Remove => StaffChange::Remove(name),
        };
        if name == username.as_str() || session.manage(self.companies[*i].id, change).is_err() {
            self.password = TextEdit::new("");
            self.notice = "Check the username and password. Owner and current account are protected.";
            tx.focus("staff-name", true);
        } else {
            self.team(true, tx);
            self.notice = "Staff updated.";
        }
    }

    fn change_password(&mut self, tx: &mut Tx) {
        let Page::ChangePassword(index, username) = &self.page else {
            return;
        };
        let index = *index;
        if self.password.text == self.replacement.text || self.replacement.text.trim().is_empty() {
            self.notice = "Choose a different, nonblank password.";
            tx.focus("new-password", true);
            return;
        }
        let result = Store::local(self.companies[index].id).and_then(|store| {
            store.change_password((username, &self.password.text), &self.replacement.text)
        });
        if result.is_ok() {
            self.go(Page::Login(index), tx);
            self.notice = "Password changed. Sign in again.";
        } else {
            self.password = TextEdit::new("");
            self.replacement = TextEdit::new("");
            self.notice = "Unable to change password. Check your current password and try again.";
            tx.focus("current-password", true);
        }
    }
}

fn button(p: &theme::Palette, key: &str, label: &str, action: impl Fn(&mut Startup, &mut Tx) + Copy + 'static) -> El {
    let primary = matches!(key, "login" | "prepare" | "confirm" | "save-password" | "offline" | "start" | "save-details" | "finish");
    col()
        .key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .focus_ring(2.0, 2.0, p.ring)
        .border(1.0, if primary { p.primary } else { p.border })
        .fill(if primary { p.primary } else { p.card })
        .radius(theme::RADIUS - 2.0).px(16.0).py(10.0)
        .w(340.0)
        .child(caption(label.to_owned()).color(if primary { p.primary_foreground } else { p.card_foreground }))
        .on_key(move |s: &mut Startup, event, tx| {
            if event.key == rune::Key::Enter {
                action(s, tx);
                return true;
            }
            false
        })
        .on_press(action)
}

#[derive(Clone, Copy)]
enum StaffAction {
    Create(Role),
    Edit(Role),
    Disable,
    Remove,
}

fn view(s: &Startup, cx: &mut Cx<Startup>) -> El {
    let dark = cx.env().system_dark && !matches!(s.page, Page::Login(_));
    let p = theme::apply(cx, dark);
    let field = |edit: &TextEdit, label| super::field(p, edit, label);
    let body = col()
        .on_any_press(|s: &mut Startup, _, _, tx| { s.check_idle(true, tx); })
        .on_pointer_move_local(|s: &mut Startup, _, tx| { s.check_idle(true, tx); })
        .on_wheel(|s: &mut Startup, _, tx| s.check_idle(true, tx))
        .w_full()
        .h_full()
        .fill(p.background)
        .padding(32.0)
        .gap(16.0)
        .scroll(ScrollSpec::default())
        .child(text("Shoppi").font(theme::TITLE).color(p.foreground));
    let back = || {
        button(p, "back", "Back to storage choices", |s, tx| {
            s.go(Page::Create, tx)
        })
    };
    let picker = || {
        button(p, "picker", "Choose another company", |s, tx| {
            s.go(Page::Picker, tx)
        })
    };
    match &s.page {
        Page::Create => {
            let body = body
                .child(caption("Create a company"))
                .child(caption(
                    "Free offline storage · Encrypted books stay on this PC.",
                ))
                .child(caption(
                    "No account, subscription or internet needed. Keep a separate backup.",
                ))
                .child(button(p, "offline", "Create offline company", |s, tx| {
                    s.go(Page::Offline, tx)
                }))
                .child(caption(
                    "Optional cloud storage · Records are stored online with Supabase.",
                ))
                .child(caption(
                    "Requires an internet connection and a cloud account.",
                ))
                .child(button(p, "cloud", "Cloud requirements", |s, tx| {
                    s.go(Page::Cloud, tx)
                }));
            if s.companies.is_empty() {
                body
            } else {
                body.child(picker())
            }
        }
        Page::Offline => body
            .child(caption("Create offline company"))
            .child(caption(
                "Company name · This label will be visible before sign-in.",
            ))
            .child(
                field(&s.name, "Company name".into())
                    .key("company-name")
                    .w(340.0)
                    .on_edit(|s: &mut Startup| &mut s.name),
            )
            .child(caption("Admin username"))
            .child(field(&s.admin, "Admin username".into()).key("admin").w(340.0)
                .on_edit(|s: &mut Startup| &mut s.admin))
            .child(caption("Admin password"))
            .child(field(&s.password, "Admin password".into()).secure().key("admin-password")
                .w(340.0).on_edit(|s: &mut Startup| &mut s.password))
            .child(button(p, "prepare", "Continue to recovery", Startup::prepare))
            .child(caption(s.notice))
            .child(back()),
        Page::Recovery(_, label) => body
            .child(caption(format!("Secure your recovery key · {label}")))
            .child(caption("Losing both password and key can permanently lock you out."))
            .child(caption("Back up your books too. A key cannot restore missing records."))
            .child(caption("Full file path on removable storage, or use a trusted default printer:"))
            .child(field(&s.name, "Full recovery file path".into()).key("destination")
                .w(520.0).on_edit(|s: &mut Startup| &mut s.name))
            .child(button(p, "save", "Save recovery key", |s, _| s.deliver(false)))
            .child(button(p, "print", "Print recovery key", |s, _| s.deliver(true)))
            .child(caption(s.notice))
            .child(caption("I have stored the key separately from this PC and backups."))
            .child(button(p, "confirm", "Confirm safekeeping and create", Startup::confirm))
            .child(button(p, "cancel", "Cancel setup", |s, tx| s.go(Page::Offline, tx))),
        Page::Cloud => body
            .child(caption("Cloud requirements"))
            .child(caption(
                "Connect to the internet and sign in with a Shoppi cloud account.",
            ))
            .child(caption(
                "Company records go to Supabase. Local books are never uploaded automatically.",
            ))
            .child(caption("Cloud setup is not yet available."))
            .child(back()),
        Page::Picker => body
            .child(caption("Choose a company"))
            .child(caption(
                "Local books · Encrypted on this PC. Sign in each time.",
            ))
            .children(s.companies.iter().enumerate().map(|(i, company)| {
                button(p, &format!("company-{i}"), &company.label, move |s, tx| {
                    s.go(Page::Login(i), tx)
                })
            }))
            .child(button(p, "create", "Create offline company", |s, tx| {
                s.go(Page::Create, tx)
            })),
        Page::Login(i) => {
            body
                .children((cx.window_size().0 >= 880.0).then(|| col().absolute(440.0, 100.0).w(400.0)
                    .child(text("Organize your").font(theme::DISPLAY).color(p.foreground))
                    .child(text("shop today.").font(theme::DISPLAY.italic()).color(p.primary))))
                .child(caption(format!("Sign in to {}", s.companies[*i].label)))
                .child(caption(s.notice))
                .child(caption("Username"))
                .child(
                    field(&s.name, "Username".into())
                        .key("username")
                        .w(340.0)
                        .on_edit(|s: &mut Startup| &mut s.name)
                        .on_submit(|_: &mut Startup, tx| tx.focus("password", true)),
                )
                .child(caption("Password"))
                .child(
                    field(&s.password, "Password".into())
                        .secure()
                        .key("password")
                        .w(340.0)
                        .on_edit(|s: &mut Startup| &mut s.password)
                        .on_submit(Startup::sign_in),
                )
                .child(button(p, "login", "Sign in", Startup::sign_in))
                .child(picker())
        }
        Page::Open(..) if matches!(s.after_setup, Some(onboarding::AfterSetup::Done)) => onboarding::done(body, p),
        Page::Open(..) if s.setup.is_some() => onboarding::view(body, s, p),
        Page::Open(session, index, _) if s.settings => {
            let company = s.companies[*index].id;
            let Ok(current) = session.timeout(company) else {
                return body.child(caption("Access denied.")).child(picker());
            };
            let label = |minutes| match minutes {
                0 => "Never".to_owned(),
                _ => format!("{minutes} minutes"),
            };
            let mut body = body.child(caption("Settings · Lock after inactivity"))
                .child(caption(format!("Current: {}", label(current))));
            for minutes in [5, 15, 30, 60, 0] {
                body = body.child(button(p, &format!("idle-{minutes}"), &label(minutes), move |s, tx| {
                    let Page::Open(session, ..) = &mut s.page else { return };
                    s.notice = if session.set_timeout(company, minutes).is_ok() {
                        "Saved"
                    } else {
                        "Unable to save the inactivity timeout."
                    };
                    s.check_idle(true, tx);
                }));
            }
            body.child(button(p, "settings-back", "Back to books", |s, tx| {
                s.settings = false;
                s.notice = "";
                tx.focus_when_shown("settings", true);
            })).child(caption(s.notice))
        }
        Page::Open(session, index, _) if s.managing => {
            let Ok(rows) = session.staff(s.companies[*index].id) else {
                return body.child(caption("Access denied.")).child(picker());
            };
            let mut body = body.child(caption(format!("Manage staff · {}", s.companies[*index].label)));
            for (name, role, enabled) in rows {
                let state = if enabled { "Active" } else { "Disabled" };
                body = body.child(caption(format!("{name} · {role:?} · {state}")));
            }
            let action = |key: &str, label: &str, command: StaffAction| {
                button(p, key, label, move |s, tx| s.save_staff(command, tx))
            };
            use StaffAction::*;
            body.child(caption("Staff username"))
                .child(field(&s.name, "Staff username".into()).key("staff-name").w(340.0)
                    .on_edit(|s: &mut Startup| &mut s.name))
                .child(caption("New staff password · Required to create, edit or re-enable"))
                .child(field(&s.password, "New staff password".into()).secure()
                    .key("staff-password").w(340.0).on_edit(|s: &mut Startup| &mut s.password))
                .child(caption(s.notice))
                .child(action("add-inventor", "Create Inventor", Create(Role::Inventor)))
                .child(action("add-admin", "Create Admin", Create(Role::Admin)))
                .child(button(p, "team-back", "Back to books", |s, tx| s.team(false, tx)))
                .child(action("disable", "Disable staff access", Disable))
                .child(action("remove", "Remove staff permanently", Remove))
                .child(caption("New username · Leave blank to keep the current name"))
                .child(field(&s.admin, "New username".into()).key("rename").w(340.0)
                    .on_edit(|s: &mut Startup| &mut s.admin))
                .child(action("edit-inventor", "Save and enable as Inventor", Edit(Role::Inventor)))
                .child(action("edit-admin", "Save and enable as Admin", Edit(Role::Admin)))
        }
        Page::Open(session, index, _) => {
            let body = match s.after_setup {
                Some(onboarding::AfterSetup::AddItem) => body.child(caption("Add Item is not yet available.").label("Add Item is not yet available.")),
                Some(onboarding::AfterSetup::NewInvoice) => body.child(caption("New Invoice is not yet available.").label("New Invoice is not yet available.")),
                _ => body,
            };
            let body = body
            .child(caption(format!("Signed in to local books: {}", s.companies[*index].label)))
            .child(button(p, "logout", "Sign out or switch company", |s, tx| {
                if let Page::Open(session, ..) = &mut s.page {
                    session.logout();
                }
                s.go(Page::Picker, tx);
            }))
            .child(button(p, "change-password", "Change password", |s, tx| {
                // Release the shared credential lock before requesting an exclusive update.
                if let Page::Open(session, index, username) = &mut s.page {
                    session.logout();
                    let page = Page::ChangePassword(*index, std::mem::take(username));
                    s.go(page, tx);
                }
            }));
            if session.shortcut(s.companies[*index].id, Operation::Users).is_ok() {
                body.child(button(p, "staff", "Manage staff", |s, tx| s.team(true, tx)))
                    .child(button(p, "settings", "Settings", |s, tx| {
                        s.settings = true;
                        tx.focus_when_shown("idle-5", true);
                    }))
            } else {
                body
            }
        }
        Page::ChangePassword(i, _) => body
            .child(caption(format!("Change password for {}", s.companies[*i].label)))
            .child(caption("Current password"))
            .child(
                field(&s.password, "Current password".into())
                    .secure()
                    .key("current-password")
                    .w(340.0)
                    .on_edit(|s: &mut Startup| &mut s.password)
                    .on_submit(|_: &mut Startup, tx| tx.focus("new-password", true)),
            )
            .child(caption("New password"))
            .child(
                field(&s.replacement, "New password".into())
                    .secure()
                    .key("new-password")
                    .w(340.0)
                    .on_edit(|s: &mut Startup| &mut s.replacement)
                    .on_submit(Startup::change_password),
            )
            .child(button(p, "save-password", "Save password", Startup::change_password))
            .child(picker())
            .child(caption(s.notice)),
        Page::Unavailable => body.child(caption(
            "Cannot read local companies. Check storage access and restart Shoppi.",
        )),
    }
}

pub(super) fn run() {
    let mut spec = AppSpec::new(
        "Shoppi",
        (900.0, 600.0),
        || {
            Startup::launch(
                Store::local_root()
                    .map_err(|_| io::ErrorKind::NotFound.into())
                    .and_then(|root| companies(&root)),
            )
        },
        view,
    );
    spec.poll = Some(|s, _, tx| s.check_idle(false, tx));
    theme::fonts(&mut spec);
    rune::App::new(spec)
        .on_key_capture(|s, _, tx| s.check_idle(true, tx))
        .run();
}

#[test]
fn returning_owner_must_select_a_company_and_gets_fresh_login_fields() {
    let state = Startup::launch(Ok(vec![Company {
        id: 11,
        label: "Test Grocer".into(),
    }]));
    let mut rt = rune::Runtime::new(state, view, (900.0, 600.0), rune::Env::new(false, 1.0));
    rt.frame(0.1);
    rt.click("company-0");
    rt.frame(0.1);
    let tree = rt.accessibility_tree();
    assert!(tree.nodes.iter().any(|(id, n)| *id == tree.focus && n.label() == Some("Username")));
    for label in ["Username", "Password", "Sign in", "Choose another company"] {
        assert!(
            tree.nodes.iter().any(|(_, n)| n.label() == Some(label)),
            "{label}"
        );
    }
}

#[test]
fn clean_launch_names_both_storage_choices() {
    let mut rt = rune::Runtime::new(
        Startup::launch(Ok(vec![])),
        view,
        (900.0, 600.0),
        rune::Env::new(false, 1.0),
    );
    rt.frame(0.1);
    let tree = rt.accessibility_tree();
    for label in ["Create offline company", "Cloud requirements"] {
        assert!(
            tree.nodes.iter().any(|(_, n)| n.label() == Some(label)),
            "{label}"
        );
    }
    rt.click("offline");
    rt.frame(0.1);
    let tree = rt.accessibility_tree();
    assert!(tree.nodes.iter().any(|(id, n)| *id == tree.focus && n.label() == Some("Company name")));
    for label in ["Admin username", "Admin password", "Continue to recovery"] {
        assert!(tree.nodes.iter().any(|(_, n)| n.label() == Some(label)), "{label}");
    }
}
