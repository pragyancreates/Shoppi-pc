use super::{El, Operation, Page, Session, Startup, TextEdit, Tx, button, caption, theme};
use rune::{col, row, text};
use std::time::{SystemTime, UNIX_EPOCH};

const GROUPS: [&str; 5] = [
    "Overview", "Billing & Accounts", "Inventory", "Procurement & Suppliers", "Migration & Admin",
];

#[derive(Clone, Copy)]
struct Route {
    slug: &'static str,
    label: &'static str,
    operation: Operation,
    group: Option<usize>,
}

const fn route(slug: &'static str, label: &'static str, operation: Operation, group: Option<usize>) -> Route {
    Route { slug, label, operation, group }
}

use Operation::{Billing, Inventory, Settings, Tally};
const DASHBOARD: Route = route("dashboard", "Dashboard", Billing, Some(0));
const ROUTES: &[Route] = &[
    DASHBOARD,
    route("invoices", "Create Invoice", Billing, Some(1)),
    route("customers", "Customers", Billing, Some(1)),
    route("daybook", "Daybook", Billing, Some(1)),
    route("ledgers", "Ledgers", Billing, Some(1)),
    route("catalog", "Stock Catalog", Inventory, Some(2)),
    route("suppliers", "Suppliers", Inventory, Some(3)),
    route("purchase-orders", "Purchase Orders", Inventory, Some(3)),
    route("tally-import", "Tally XML Import", Tally, Some(4)),
    route("settings", "Settings", Settings, Some(4)),
    route("help", "Help & Shortcuts", Billing, None),
    route("analytics", "Analytics", Settings, None),
    route("ai-insights", "AI Insights", Settings, None),
];

impl Route {
    fn visible(self) -> bool {
        self.group.is_some() || self.slug == "help"
    }

    fn allowed(self, session: &Session, company: u64) -> bool {
        session.shortcut(company, self.operation).is_ok()
    }
}

fn resolve(session: &Session, company: u64, input: &str) -> Option<Route> {
    let query = input.trim().to_ascii_lowercase();
    let slug = match query.as_str() {
        "/app" | "/app/" => "dashboard",
        "/app/parties" => "customers",
        path if path.starts_with("/app/") => &path[5..],
        _ => return ROUTES.iter().copied().find(|r| {
            r.visible() && r.allowed(session, company) && r.label.to_ascii_lowercase().contains(&query)
        }),
    };
    ROUTES.iter().copied().find(|r| r.slug == slug && r.allowed(session, company))
}

pub(super) struct Shell {
    current: Route,
    collapsed: [bool; GROUPS.len()],
    drawer: Option<bool>,
    search: TextEdit,
    updated: String,
    feedback: Option<(&'static str, f64)>,
}

fn timestamp() -> String {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    format!("Updated {:02}:{:02}:{:02} UTC", seconds / 3600 % 24, seconds / 60 % 60, seconds % 60)
}

impl Default for Shell {
    fn default() -> Self {
        Self {
            current: DASHBOARD,
            collapsed: [false; GROUPS.len()],
            drawer: None,
            search: TextEdit::new(""),
            updated: timestamp(),
            feedback: None,
        }
    }
}

impl Startup {
    pub(super) fn search_pages(&mut self, tx: &mut Tx) -> bool {
        if !matches!(self.page, Page::Open(..)) || self.setup.is_some() || self.managing
            || self.settings || matches!(self.after_setup, Some(super::onboarding::AfterSetup::Done))
        {
            return false;
        }
        tx.focus("page-search", true);
        true
    }

    fn feedback(&mut self, message: &'static str, tx: &mut Tx) {
        let until = tx.clock() + 5.0;
        self.shell.feedback = Some((message, until));
        tx.wake_at(until);
    }

    pub(super) fn expire_feedback(&mut self, tx: &mut Tx) -> bool {
        if let Some((_, until)) = self.shell.feedback {
            if tx.clock() >= until {
                self.shell.feedback = None;
                return true;
            }
            tx.wake_at(until);
        }
        false
    }

    fn navigate(&mut self, input: &str, tx: &mut Tx) {
        let Page::Open(session, i, _) = &self.page else { return };
        let Some(destination) = resolve(session, self.companies[*i].id, input) else {
            self.feedback("Page unavailable or access denied.", tx);
            tx.focus("page-search", true);
            return;
        };
        self.shell.search = TextEdit::new("");
        self.shell.feedback = None;
        self.after_setup = None;
        self.settings = destination.slug == "settings";
        if !self.settings {
            self.shell.current = destination;
        }
        tx.focus_when_shown(if self.settings { "idle-5" } else { "page-search" }, true);
    }

    fn refresh(&mut self, tx: &mut Tx) {
        let Page::Open(session, i, _) = &self.page else { return };
        let id = self.companies[*i].id;
        if !self.shell.current.allowed(session, id) || !matches!(session.setup_state(id), Ok(None)) {
            self.feedback("Cannot refresh local books. Sign in again.", tx);
            return;
        }
        self.shell.updated = timestamp();
        self.feedback("Local books refreshed.", tx);
    }
}

fn link(p: &theme::Palette, route: Route, width: f32, wide: bool) -> El {
    button(p, route.slug, route.label, move |s, tx| {
        if !wide {
            s.shell.drawer = None;
        }
        s.navigate(&format!("/app/{}", route.slug), tx);
    }).w(width).py(5.0)
}

pub(super) fn view(body: El, s: &Startup, p: &theme::Palette, width: f32) -> El {
    let Page::Open(session, i, user) = &s.page else { return body };
    let company = &s.companies[*i];
    let shell = &s.shell;
    let allowed = |route: Route| route.allowed(session, company.id);
    if !allowed(shell.current) {
        return body.child(caption("Access denied."));
    }
    let wide = width >= 820.0;
    let w = (width - 68.0).clamp(180.0, 240.0);
    let stack = || if wide { row().gap(8.0) } else { col().gap(6.0) };
    let mut account = stack()
        .child(button(p, "logout", "Sign out or switch company", |s, tx| {
            if let Page::Open(session, ..) = &mut s.page { session.logout(); }
            s.go(Page::Picker, tx);
        }).w(w))
        .child(button(p, "change-password", "Change password", |s, tx| {
            if let Page::Open(session, index, username) = &mut s.page {
                session.logout();
                let page = Page::ChangePassword(*index, std::mem::take(username));
                s.go(page, tx);
            }
        }).w(168.0));
    if session.shortcut(company.id, Operation::Users).is_ok() {
        account = account.child(button(p, "staff", "Manage staff", |s, tx| s.team(true, tx)).w(144.0));
    }
    if session.shortcut(company.id, Settings).is_ok() {
        account = account.child(button(p, "settings", "Settings", |s, tx| {
            s.navigate("/app/settings", tx);
        }).w(112.0));
    }
    let open = shell.drawer.unwrap_or(wide);
    let header = stack()
        .child(super::super::field(p, &shell.search, "Search pages".into()).key("page-search").w(w)
            .on_edit(|s: &mut Startup| &mut s.shell.search)
            .on_submit(move |s: &mut Startup, tx| {
                if !wide {
                    s.shell.drawer = None;
                }
                let query = s.shell.search.text.to_string();
                s.navigate(&query, tx);
            }))
        .child(button(p, "notifications", "Notifications", |s, tx| {
            s.feedback("No local notifications.", tx);
        }).w(148.0))
        .child(button(p, "refresh", "Refresh", Startup::refresh).w(108.0))
        .child(button(p, "menu", if open { "Hide navigation" } else { "Show navigation" },
            move |s, _| s.shell.drawer = Some(!open)).w(164.0));
    let mut body = body
        .child(caption(format!("Signed in to local books: {} · Account: {user}", company.label)))
        .child(account)
        .child(caption("Search pages · Ctrl+K · Enter to open"))
        .child(header)
        .child(caption(shell.updated.clone()).font(theme::FIGURE));
    if let Some((message, _)) = shell.feedback {
        body = body.child(caption(message).role("status").label(message));
    }
    let query = shell.search.text.trim().to_ascii_lowercase();
    if !query.is_empty() && !query.starts_with('/') {
        let mut results = col().gap(4.0);
        for route in ROUTES.iter().copied().filter(|r| {
            r.visible() && allowed(*r) && r.label.to_ascii_lowercase().contains(&query)
        }) {
            results = results.child(link(p, route, w, wide).key(format!("result-{}", route.slug)));
        }
        body = body.child(results);
    }
    let mut content = col().gap(10.0).padding(12.0).fill(p.card).radius(theme::RADIUS)
        .child(text(shell.current.label).font(theme::TITLE).label(format!("Workspace: {}", shell.current.label)));
    match shell.current.slug {
        "help" => content = content.child(caption("Ctrl+K: search pages. Tab: move focus. Enter: open.")),
        "dashboard" => {
            for route in ROUTES.iter().copied().filter(|r| r.group == Some(4) && allowed(*r)) {
                content = content.child(link(p, route, w, wide).key(format!("card-{}", route.slug)));
            }
        }
        _ => content = content.child(caption("This workspace is not yet available.")),
    }
    let mut layout = stack();
    if open {
        let mut nav = col().gap(5.0).fill(p.sidebar).radius(theme::RADIUS);
        for (group, label) in GROUPS.iter().enumerate() {
            let routes = ROUTES.iter().copied().filter(|r| r.group == Some(group) && allowed(*r));
            if routes.clone().next().is_none() { continue; }
            let verb = if shell.collapsed[group] { "Expand" } else { "Collapse" };
            nav = nav.child(button(p, &format!("group-{group}"), label, move |s, _| {
                s.shell.collapsed[group] ^= true;
            }).label(format!("{verb} {label}")).w(w).py(5.0).fill(p.background));
            if !shell.collapsed[group] {
                for route in routes {
                    let active = route.slug == shell.current.slug;
                    nav = nav.child(link(p, route, w, wide).key(format!("nav-{}", route.slug))
                        .fill(if active { p.sidebar_accent } else { p.sidebar }));
                }
            }
        }
        for route in ROUTES.iter().copied().filter(|r| r.group.is_none() && r.visible() && allowed(*r)) {
            nav = nav.child(link(p, route, w, wide));
        }
        layout = layout.child(nav);
    }
    body.child(layout.child(content))
}

#[test]
fn routes_follow_the_active_company_and_role() -> Result<(), Box<dyn std::error::Error>> {
    use crate::store::{Role, StaffChange, Store, uuid};
    let root = std::env::temp_dir().join(format!("shell-{:x?}", uuid()?));
    let owner = ("owner", "synthetic owner");
    let clerk = ("clerk", "synthetic clerk");
    let mut company = Store::prepare(&root, "North", owner)?;
    company.confirm()?;
    let id = company.id();
    let store = Store::new(&root, id)?;
    store.unlock(owner)?.manage(id, StaffChange::Create(clerk, Role::Inventor))?;
    for login in [owner, clerk] {
        let mut session = store.unlock(login)?;
        let page = |input| resolve(&session, id, input).map(|r| r.label);
        assert_eq!(page("/app"), Some("Dashboard"));
        assert_eq!(page("/app/parties"), Some("Customers"));
        assert_eq!(page("help"), Some("Help & Shortcuts"));
        for input in ["analytics", "AI Insights", "/app/movements", "/app/unknown"] {
            assert_eq!(page(input), None, "{input}");
        }
        for input in ["Settings", "Tally", "/app/settings", "/app/tally-import", "/app/analytics", "/app/ai-insights"] {
            assert_eq!(page(input).is_some(), login == owner, "{input}");
            assert!(resolve(&session, id.wrapping_add(1), input).is_none());
        }
        assert!(session.set_timeout(id.wrapping_add(1), 5).is_err());
        if login == clerk {
            assert!(session.set_timeout(id, 5).is_err());
        }
        session.logout();
        assert!(resolve(&session, id, "/app/help").is_none());
        assert!(session.set_timeout(id, 5).is_err());
    }
    std::fs::remove_dir_all(root)?;
    Ok(())
}
