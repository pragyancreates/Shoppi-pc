use super::{AppSpec, Cx, El, ScrollSpec, TextEdit, Tx, caption, col, text, theme};
use crate::store::{Operation, PendingCompany, Role, Session, StaffChange, Store};
mod connected;
mod onboarding;
mod output;
mod settings;
mod shell;
pub(super) mod speed;
mod signin;
mod updates;
mod welcome;
const PASSWORD_CHANGED: &str = "Password changed. Sign in again.";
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
    updates: updates::State,
    connected: connected::State,
    welcome: welcome::Scene,
    animations: bool,
    speed: speed::Preference,
    system_still: std::cell::Cell<bool>,
    dark: Option<bool>,
    shell: shell::Shell,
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
    editor: settings::Editor,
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
            updates: Default::default(),
            connected: Default::default(),
            welcome: welcome::Scene::new(matches!(page, Page::Create), None),
            speed: speed::Preference::load(),
            animations: Store::local_root()
                .ok()
                .is_none_or(|root| !root.join("Shoppi/motion-off").exists()),
            system_still: Default::default(),
            dark: Store::local_root()
                .ok()
                .and_then(|root| fs::read(root.join("Shoppi/theme")).ok())
                .and_then(|value| match value.as_slice() {
                    b"dark" => Some(true),
                    b"light" => Some(false),
                    _ => None,
                }),
            shell: shell::Shell::default(),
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
            editor: settings::Editor::default(),
            setup: None,
            after_setup: None,
            details: onboarding::Details::default(),
        }
    }

    fn go(&mut self, page: Page, tx: &mut Tx) {
        if matches!(self.page, Page::Open(..)) {
            // Discard any running workspace animation before displaying a different session.
            tx.settle();
        }
        let retain_details = matches!(
            (&self.page, &page),
            (Page::Offline, Page::Create) | (Page::Create, Page::Offline)
        );
        self.welcome.change(&self.page, &page, tx);
        let focus = match page {
            Page::Create if matches!(self.page, Page::Cloud) => "cloud",
            Page::Create => "offline",
            Page::Offline => "company-name",
            Page::Recovery(..) => "destination",
            Page::Cloud => "cloud-email",
            Page::Picker if matches!(self.page, Page::Create) => "create",
            Page::Picker => "company-0",
            Page::Login(_) => "username",
            Page::Open(..) => "logout",
            Page::ChangePassword(..) => "current-password",
            Page::Unavailable => "retry",
        };
        self.connected = Default::default();
        self.page = page;
        self.speed.pending = None;
        self.shell = shell::Shell::default();
        self.setup = None;
        self.after_setup = None;
        self.details = onboarding::Details::default();
        self.managing = false;
        self.settings = false;
        self.editor = settings::Editor::default();
        if !retain_details {
            self.name = TextEdit::new("");
            self.admin = TextEdit::new("");
        }
        self.password = TextEdit::new("");
        self.replacement = TextEdit::new("");
        self.delivered = false;
        self.notice = "";
        tx.focus_when_shown(focus, true);
    }

    fn check_idle(&mut self, input: bool, tx: &mut Tx) -> bool {
        if self.cloud_idle(input, tx) {
            return true;
        }
        self.flush_bill(input, std::time::Duration::from_secs_f64(tx.clock()));
        let Page::Open(session, index, _) = &mut self.page else {
            return false;
        };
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
        if self
            .companies
            .iter()
            .any(|c| c.label.eq_ignore_ascii_case(label))
        {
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
        let Page::Recovery(company, label) = &self.page else {
            return;
        };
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
        let Page::Recovery(company, label) = &mut self.page else {
            return;
        };
        if !self.delivered {
            self.notice = "Save or print your key first.";
            return;
        }
        if company.confirm().is_err() {
            self.notice = "Could not finish setup. Check storage and retry.";
            return;
        }
        let index = self.companies.partition_point(|c| c.label < *label);
        self.companies.insert(
            index,
            Company {
                id: company.id(),
                label: label.clone(),
            },
        );
        self.go(Page::Login(index), tx);
    }

    fn sign_in(&mut self, tx: &mut Tx) {
        let Page::Login(index) = self.page else {
            return;
        };
        self.password.set_revealed(false);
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
                if self.setup.is_none() {
                    self.offer_recovery(tx);
                }
            }
            Err(error) => {
                self.notice = match error.downcast_ref::<std::fs::TryLockError>() {
                    Some(std::fs::TryLockError::WouldBlock) => {
                        "This company is already open. Close it in the other window and try again."
                    }
                    _ => "Unable to sign in. Check your credentials and try again.",
                };
                self.password = TextEdit::new("");
                tx.focus("password", true);
            }
        }
    }

    fn team(&mut self, open: bool, tx: &mut Tx) {
        let Page::Open(session, i, _) = &self.page else {
            return;
        };
        if open
            && session
                .shortcut(self.companies[*i].id, Operation::Users)
                .is_err()
        {
            return;
        }
        self.managing = open;
        self.name = TextEdit::new("");
        self.admin = TextEdit::new("");
        self.password = TextEdit::new("");
        self.notice = "";
        tx.focus_when_shown(
            if open {
                "staff-name"
            } else if self.settings {
                "add-user"
            } else {
                "logout"
            },
            true,
        );
    }

    fn save_staff(&mut self, action: StaffAction, tx: &mut Tx) {
        let Page::Open(session, i, username) = &self.page else {
            return;
        };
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
            self.notice =
                "Check the username and password. Owner and current account are protected.";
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
            self.notice = PASSWORD_CHANGED;
        } else {
            self.password = TextEdit::new("");
            self.replacement = TextEdit::new("");
            self.notice = "Unable to change password. Check your current password and try again.";
            tx.focus("current-password", true);
        }
    }
}

fn button(
    p: &theme::Palette,
    key: &str,
    label: &str,
    action: impl Fn(&mut Startup, &mut Tx) + Clone + 'static,
) -> El {
    let primary = matches!(key, "login" | "save-password");
    control(p, key, label, action)
        .border(1.0, if primary { p.primary } else { p.border })
        .fill(if primary { p.primary } else { p.card })
        .radius(theme::RADIUS - 2.0)
        .px(16.0)
        .py(10.0)
        .w(340.0)
        .child(if key == "login" {
            signin::action_label(p, label)
        } else if key.starts_with("company-") {
            text(label.to_owned())
                .font(theme::BODY.lh(20.))
                .color(p.card_foreground)
                .wrap()
        } else {
            caption(label.to_owned()).color(if primary {
                p.primary_foreground
            } else {
                p.card_foreground
            })
        })
}

fn control(
    p: &theme::Palette,
    key: &str,
    label: &str,
    action: impl Fn(&mut Startup, &mut Tx) + Clone + 'static,
) -> El {
    speed::surface(col(), key)
        .key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .focus_ring(2.0, 2.0, p.ring)
        .press_on_return()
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
    let system_still =
        cx.system_reduced_motion() || std::env::var_os("SHOPPI_REDUCE_MOTION").is_some();
    s.system_still.set(system_still);
    let reduced = system_still || !s.animations;
    cx.reduced_motion(reduced);
    speed::configure_buttons(s.speed.rate, reduced, s.progress("focus").unwrap_or(1.));
    let wizard = matches!(
        s.page,
        Page::Create | Page::Offline | Page::Recovery(..) | Page::Cloud
    ) || s.setup.is_some()
        || matches!(s.after_setup, Some(onboarding::AfterSetup::Done));
    let dark = s.dark.unwrap_or(cx.env().system_dark)
        && !wizard
        && !matches!(s.page, Page::Login(_) | Page::Picker);
    let p = theme::apply(cx, dark);
    let frame = cx.chrome_insets();
    let (width, height) = cx.window_size();
    let workspace = matches!(s.page, Page::Open(..)) && !wizard && !s.managing;
    let size = (width, height);
    if frame.height > 0. {
        cx.caption_color(p.foreground);
    }
    let field = |edit: &TextEdit, label| super::field(p, edit, label);
    let body = col()
        .on_any_press(|s: &mut Startup, _, _, tx| {
            s.check_idle(true, tx);
        })
        .on_pointer_move_local(|s: &mut Startup, _, tx| {
            s.check_idle(true, tx);
        })
        .on_wheel(|s: &mut Startup, _, tx| s.check_idle(true, tx))
        .w_full()
        .h_full()
        .fill(p.background);
    let standard = |body: El| {
        body.padding(32.0)
            .gap(16.0)
            .scroll(ScrollSpec::default())
            .child(text("Shoppi").font(theme::TITLE).color(p.foreground))
    };
    let body = if wizard || matches!(s.page, Page::Open(..)) {
        body
    } else {
        standard(body)
    };
    let picker = || {
        button(p, "picker", "Choose another company", |s, tx| {
            s.go(Page::Picker, tx)
        })
    };
    let page = match &s.page {
        Page::Create | Page::Offline | Page::Recovery(..) | Page::Cloud => {
            let artwork =
                s.welcome
                    .layout(&s.page, width, height, system_still, cx.window_focused());
            if s.welcome.needs_wake() {
                cx.wake_at_wall_time(cx.wall_time() + std::time::Duration::from_millis(17));
            }
            onboarding::creation(body, s, p, width, height, artwork)
        }
        Page::Picker => signin::view(s, p, size, None),
        Page::Login(i) => signin::view(s, p, size, Some(*i)),
        Page::Open(..) if wizard => onboarding::view(body, s, p, width),
        Page::Open(session, index, _) if s.managing => {
            let body = standard(body);
            let Ok(rows) = session.staff(s.companies[*index].id) else {
                return body.child(caption("Access denied.")).child(picker());
            };
            let mut body = body.child(caption(format!(
                "Manage staff · {}",
                s.companies[*index].label
            )));
            for (name, role, enabled) in rows {
                let state = if enabled { "Active" } else { "Disabled" };
                body = body.child(caption(format!("{name} · {role:?} · {state}")));
            }
            let action = |key: &str, label: &str, command: StaffAction| {
                button(p, key, label, move |s, tx| s.save_staff(command, tx))
            };
            use StaffAction::*;
            body.child(caption("Staff username"))
                .child(
                    field(&s.name, "Staff username".into())
                        .key("staff-name")
                        .w(340.0)
                        .on_edit(|s: &mut Startup| &mut s.name),
                )
                .child(caption(
                    "New staff password · Required to create, edit or re-enable",
                ))
                .child(
                    field(&s.password, "New staff password".into())
                        .secure()
                        .key("staff-password")
                        .w(340.0)
                        .on_edit(|s: &mut Startup| &mut s.password),
                )
                .child(caption(s.notice))
                .child(action(
                    "add-inventor",
                    "Create Inventor",
                    Create(Role::Inventor),
                ))
                .child(action("add-admin", "Create Admin", Create(Role::Admin)))
                .child(button(p, "team-back", "Back to books", |s, tx| {
                    s.team(false, tx)
                }))
                .child(action("disable", "Disable staff access", Disable))
                .child(action("remove", "Remove staff permanently", Remove))
                .child(caption(
                    "New username · Leave blank to keep the current name",
                ))
                .child(
                    field(&s.admin, "New username".into())
                        .key("rename")
                        .w(340.0)
                        .on_edit(|s: &mut Startup| &mut s.admin),
                )
                .child(action(
                    "edit-inventor",
                    "Save and enable as Inventor",
                    Edit(Role::Inventor),
                ))
                .child(action(
                    "edit-admin",
                    "Save and enable as Admin",
                    Edit(Role::Admin),
                ))
        }
        Page::Open(..) => {
            cx.help_look(
                rune::HelpLook::system(dark)
                    .fill(p.card)
                    .ink(p.foreground)
                    .ring(1., p.sidebar_border)
                    .radius(16.)
                    .padding(12., 4.)
                    .gap(12.)
                    .font(rune::TextStyle::new(12., 500.).lh(16.))
                    .on_focus(true)
                    .delay(0.),
            );
            let workspace = shell::view(body, s, p, size, dark, reduced, frame);
            if s.shell.alert_waiting() {
                cx.wake_at_wall_time(cx.wall_time() + std::time::Duration::from_millis(1));
            }
            workspace
        }
        Page::ChangePassword(i, _) => body
            .child(rune::row().center_y().gap(6.)
                .child(shell::gestures::access_key(s.progress("access").unwrap_or(1.), p.primary))
                .child(caption(format!("Change password for {}", s.companies[*i].label)).wrap()))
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
            .child(button(
                p,
                "save-password",
                "Save password",
                Startup::change_password,
            ))
            .child(picker())
            .child(caption(s.notice)),
        Page::Unavailable => body.child(caption(
            "Cannot read local companies. Check storage access and restart Shoppi.",
        )),
    };
    if frame.height == 0. || workspace {
        return page;
    }
    // Keep the sign-in and setup backgrounds behind the window buttons.
    col().size(width, height).child(page).child(
        col()
            .size(width, frame.height)
            .window_drag()
            .absolute(0., 0.),
    )
}

pub(super) fn run() {
    let mut spec = AppSpec::new(
        "Shoppi",
        (900.0, 600.0),
        || {
            let Ok(root) = Store::local_root() else {
                return Startup::launch(Err(io::ErrorKind::NotFound.into()));
            };
            let mut state = Startup::launch(companies(&root));
            state.welcome = welcome::Scene::new(
                matches!(state.page, Page::Create),
                Some(root.join("Shoppi/welcome-consumed")),
            );
            state
        },
        view,
    );
    spec.poll = Some(|s, _, tx| {
        let updates_changed = s.updates.poll(tx);
        let welcome_changed = s.welcome.poll(tx);
        s.poll_connected(tx)
            || s.check_idle(false, tx)
            || s.poll_shell(tx)
            || updates_changed
            || welcome_changed
    });
    theme::fonts(&mut spec);
    let app = rune::App::new(spec);
    #[cfg(windows)]
    let app = app.titlebar(rune::Titlebar::new(32.));
    app.on_key_capture(|s, event, tx| s.check_idle(true, tx) || s.shell_key(event, tx))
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
    assert!(
        tree.nodes
            .iter()
            .any(|(id, n)| *id == tree.focus && n.label() == Some("Username"))
    );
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
    for label in ["Create offline company", "Sign in to cloud"] {
        assert!(
            tree.nodes.iter().any(|(_, n)| n.label() == Some(label)),
            "{label}"
        );
    }
    rt.click("offline");
    rt.frame(0.1);
    let tree = rt.accessibility_tree();
    assert!(
        tree.nodes
            .iter()
            .any(|(id, n)| *id == tree.focus && n.label() == Some("Company name"))
    );
    for label in ["Admin username", "Admin password", "Continue to recovery"] {
        assert!(
            tree.nodes.iter().any(|(_, n)| n.label() == Some(label)),
            "{label}"
        );
    }
    for (key, expected) in [
        ("back", "Create offline company"),
        ("cloud", "Registered email"),
        ("back", "Sign in to cloud"),
    ] {
        rt.click(key);
        rt.frame(0.1);
        let tree = rt.accessibility_tree();
        assert!(
            tree.nodes
                .iter()
                .any(|(id, n)| *id == tree.focus && n.label() == Some(expected)),
            "{expected}"
        );
        if key == "cloud" {
            assert!(
                tree.nodes
                    .iter()
                    .any(|(_, n)| n.author_id() == Some("cloud-password")
                        && n.label() == Some("Cloud password"))
            );
            for label in [
                "Cloud password",
                "Sign in",
                "Continue with linked Google",
                "Back to storage choices",
            ] {
                assert!(
                    tree.nodes.iter().any(|(_, n)| n.label() == Some(label)),
                    "{label}"
                );
            }
        }
    }
}

#[cfg(test)]
#[test]
fn revealing_sign_in_preserves_the_editor_and_resets_on_company_change() {
    let mut s = Startup::launch(Ok(vec![Company { id: 1, label: "North".into() }]));
    s.page = Page::Login(0);
    s.password = TextEdit::new("sample").secure();
    s.password.set_selection(1, 4);
    let mut rt = rune::Runtime::new(s, view, (900., 760.), rune::Env::new(false, 1.));
    rt.frame(0.1);
    for visible in [true, false, true] {
        rt.click("password-visibility");
        rt.frame(0.04);
        let edit = &rt.state.password;
        assert!(edit.is_secure());
        assert_eq!(edit.is_revealed(), visible);
        assert_eq!(edit.range(), (1, 4));
        assert!(edit.text.as_str() == "sample");
        assert!(rt.accessibility_tree().nodes.iter().all(|(_, node)| {
            node.value() != Some("sample") && node.label() != Some("sample")
        }));
    }
    rt.click("picker");
    rt.frame(0.04);
    assert!(rt.state.password.text.is_empty());
    assert!(!rt.state.password.is_revealed());
    assert!(rt.state.progress("eye").is_none());
}

#[test]
fn first_company_keeps_one_headline_and_focuses_the_form_immediately() {
    let state = Startup::launch(Ok(vec![]));
    let mut rt = rune::Runtime::new(state, view, (1440., 900.), rune::Env::new(false, 1.));
    rt.frame(0.1);
    for action in ["", "cloud", "back", "offline", "back"] {
        if !action.is_empty() {
            rt.click(action);
            rt.frame(0.02);
        }
        let tree = rt.accessibility_tree();
        let headings = tree
            .nodes
            .iter()
            .filter(|(_, n)| n.label() == Some("Organize your shop"))
            .count();
        assert_eq!(headings, usize::from(action != "cloud"), "{action}");
        if action == "offline" {
            assert!(
                tree.nodes
                    .iter()
                    .any(|(id, n)| *id == tree.focus && n.label() == Some("Company name"))
            );
        }
    }
}

#[test]
fn welcome_pieces_follow_the_pointer_without_moving_the_form() {
    // Grab each piece from its opening pose so one throw cannot cover the next.
    for id in 0..24 {
        let mut rt = rune::Runtime::new(
            Startup::launch(Ok(vec![])),
            view,
            (1200., 800.),
            rune::Env::new(false, 1.),
        );
        rt.frame(0.1);
        let button = rt.find("offline").unwrap();
        let key = format!("welcome-{id}");
        let (x, y) = rt.find(&key).unwrap();
        let dx = if x > 330. { -22. } else { 22. };
        rt.pointer_down(x, y);
        rt.pointer_move(x + dx, y);
        rt.frame(0.02);
        let (dropped, _) = rt.find(&key).unwrap();
        assert!((dropped - x - dx).abs() < 2., "{key}: {x} to {dropped}");
        rt.pointer_up(x + dx, y);
        rt.frame(0.02);
        assert_eq!(rt.find("offline"), Some(button));
    }
}
