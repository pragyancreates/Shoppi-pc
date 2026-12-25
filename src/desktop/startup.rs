use super::{AppSpec, Cx, El, ScrollSpec, TextEdit, Tx, caption, col, field, text, tok};
use crate::store::{Session, Store};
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
    Ok(list)
}

enum Page {
    Create,
    Offline,
    Cloud,
    Picker,
    Login(usize),
    Open(Session),
    Unavailable,
}

struct Startup {
    companies: Vec<Company>,
    page: Page,
    name: TextEdit,
    password: TextEdit,
    denied: bool,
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
            password: TextEdit::new(""),
            denied: false,
        }
    }

    fn go(&mut self, page: Page, tx: &mut Tx) {
        let focus = match page {
            Page::Create => "offline",
            Page::Offline => "company-name",
            Page::Cloud => "back",
            Page::Picker => "company-0",
            Page::Login(_) => "username",
            Page::Open(_) => "logout",
            Page::Unavailable => "retry",
        };
        self.page = page;
        self.name = TextEdit::new("");
        self.password = TextEdit::new("");
        self.denied = false;
        tx.focus_when_shown(focus, true);
    }

    fn sign_in(&mut self, tx: &mut Tx) {
        let Page::Login(index) = self.page else {
            return;
        };
        let result = Store::local(self.companies[index].id)
            .and_then(|store| store.unlock((&self.name.text, &self.password.text)));
        match result {
            Ok(session) => self.go(Page::Open(session), tx),
            Err(_) => {
                self.denied = true;
                self.password = TextEdit::new("");
                tx.focus("password", true);
            }
        }
    }
}

fn button(key: &str, label: &str, action: impl Fn(&mut Startup, &mut Tx) + Copy + 'static) -> El {
    let theme = tok::theme(false);
    col()
        .key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .focus_ring(2.0, 2.0, theme.text)
        .border(1.0, theme.text_secondary)
        .padding(12.0)
        .w(340.0)
        .child(caption(label.to_owned()))
        .on_key(move |s: &mut Startup, event, tx| {
            if event.key == rune::Key::Enter {
                action(s, tx);
                return true;
            }
            false
        })
        .on_press(action)
}

fn view(s: &Startup, _: &mut Cx<Startup>) -> El {
    let theme = tok::theme(false);
    let body = col()
        .w_full()
        .h_full()
        .fill(theme.bg)
        .padding(32.0)
        .gap(16.0)
        .scroll(ScrollSpec::default())
        .child(text("Shoppi").font(tok::type_::TITLE).color(theme.text));
    let back = || {
        button("back", "Back to storage choices", |s, tx| {
            s.go(Page::Create, tx)
        })
    };
    let picker = || {
        button("picker", "Choose another company", |s, tx| {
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
                .child(button("offline", "Create offline company", |s, tx| {
                    s.go(Page::Offline, tx)
                }))
                .child(caption(
                    "Optional cloud storage · Records are stored online with Supabase.",
                ))
                .child(caption(
                    "Requires an internet connection and a cloud account.",
                ))
                .child(button("cloud", "Cloud requirements", |s, tx| {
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
            .child(caption(
                "Admin setup is not yet available. No records have been saved.",
            ))
            .child(back()),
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
                button(&format!("company-{i}"), &company.label, move |s, tx| {
                    s.go(Page::Login(i), tx)
                })
            }))
            .child(button("create", "Create offline company", |s, tx| {
                s.go(Page::Create, tx)
            })),
        Page::Login(i) => {
            let body = body
                .child(caption(format!("Sign in to {}", s.companies[*i].label)))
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
                .child(button("login", "Sign in", Startup::sign_in))
                .child(picker());
            if s.denied {
                body.child(caption(
                    "Unable to sign in. Check your credentials and try again.",
                ))
            } else {
                body
            }
        }
        Page::Open(_) => body
            .child(caption("Signed in to local books"))
            .child(button("logout", "Sign out", |s, tx| {
                if let Page::Open(session) = &mut s.page {
                    session.logout();
                }
                s.go(Page::Picker, tx);
            })),
        Page::Unavailable => body.child(caption(
            "Cannot read local companies. Check storage access and restart Shoppi.",
        )),
    }
}

pub(super) fn run() {
    rune::run(AppSpec::new(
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
    ));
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
