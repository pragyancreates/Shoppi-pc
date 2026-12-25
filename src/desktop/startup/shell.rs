use super::{El, Operation, Page, Session, Startup, TextEdit, Tx, button, caption, theme};
use rune::{col, row, text};
use std::time::{SystemTime, UNIX_EPOCH};
use rune::Key;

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

const GO: &[(char, &str)] = &[
    ('d', "dashboard"), ('c', "catalog"), ('v', "invoices"),
    ('b', "daybook"), ('s', "suppliers"), ('p', "purchase-orders"),
];

#[derive(Clone, Copy)]
struct Action {
    key: Option<char>,
    label: &'static str,
    slug: &'static str,
    operation: Operation,
}

const ACTIONS: &[Action] = &[
    Action { key: Some('i'), label: "New Item", slug: "catalog", operation: Inventory },
    Action { key: Some('v'), label: "New Tax Invoice", slug: "invoices", operation: Billing },
    Action { key: Some('p'), label: "New Purchase Order", slug: "purchase-orders", operation: Inventory },
    Action { key: None, label: "New Supplier", slug: "suppliers", operation: Inventory },
    Action { key: None, label: "Export Items CSV", slug: "catalog", operation: Operation::Export },
];

#[derive(Clone)]
enum Command {
    Page(Route),
    Launch(Action),
    Item(String, String),
}

impl Command {
    fn label(&self) -> &str {
        match self {
            Self::Page(route) => route.label,
            Self::Launch(action) => action.label,
            Self::Item(_, label) => label,
        }
    }
}

fn commands(session: &Session, company: u64, input: &str) -> Vec<Command> {
    let q = input.trim().to_ascii_lowercase();
    if q.starts_with('/') {
        return resolve(session, company, &q).into_iter().map(Command::Page).collect();
    }
    let mut rows = Vec::new();
    for action in ACTIONS {
        if action.label.to_ascii_lowercase().contains(&q) && session.shortcut(company, action.operation).is_ok() {
            rows.push(Command::Launch(*action));
        }
    }
    for route in ROUTES {
        if route.visible() && route.label.to_ascii_lowercase().contains(&q) && route.allowed(session, company) {
            rows.push(Command::Page(*route));
        }
    }
    if let Ok(items) = session.search_items(company, &q) {
        rows.extend(items.into_iter().map(|(id, label)| Command::Item(id, label)));
    }
    rows
}

enum Panel { Search, Help }

pub(super) struct Shell {
    panel: Option<(Panel, String)>,
    request: Option<Command>,
    prefix: Option<(char, f64)>,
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
            prefix: None,
            panel: None,
            request: None,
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
    fn show_panel(&mut self, panel: Panel, tx: &mut Tx) {
        let key = match panel { Panel::Search => "page-search", Panel::Help => "close-panel" };
        self.shell.panel = Some((panel, tx.focused().unwrap_or("menu").to_owned()));
        self.shell.feedback = None;
        tx.focus_when_shown(key, true);
    }

    fn dismiss(&mut self, tx: &mut Tx) {
        if let Some((_, previous)) = self.shell.panel.take() {
            self.shell.search = TextEdit::new("");
            self.shell.feedback = None;
            tx.focus_when_shown(previous, true);
        }
    }

    fn run_command(&mut self, command: &Command, tx: &mut Tx) {
        let Page::Open(session, i, _) = &self.page else { return };
        let id = self.companies[*i].id;
        let slug = match command {
            Command::Page(route) => route.slug,
            Command::Launch(a) if session.shortcut(id, a.operation).is_ok() => a.slug,
            Command::Item(item, _) if session.search_items(id, self.shell.search.text.as_str())
                .is_ok_and(|rows| rows.iter().any(|(key, _)| key == item)) =>
                "catalog",
            _ => return self.feedback("Page unavailable or access denied.", tx),
        };
        if self.navigate(&format!("/app/{slug}"), tx) && !matches!(command, Command::Page(_)) {
            self.shell.request = Some(command.clone());
        }
    }

    fn submit_search(&mut self, tx: &mut Tx) {
        let Page::Open(session, i, _) = &self.page else { return };
        let rows = commands(session, self.companies[*i].id, self.shell.search.text.as_str());
        if let Some(first) = rows.first() {
            self.run_command(first, tx);
        } else {
            self.feedback("Page unavailable or access denied.", tx);
        }
    }

    pub(super) fn shell_key(&mut self, event: &rune::KeyEvent, tx: &mut Tx) -> bool {
        let prefix = self.shell.prefix.take();
        if !matches!(self.page, Page::Open(..)) || self.setup.is_some() || self.managing
            || self.settings || matches!(self.after_setup, Some(super::onboarding::AfterSetup::Done))
        {
            return false;
        }
        if self.shell.panel.is_some() {
            if event.key == Key::Escape {
                self.dismiss(tx);
                return true;
            }
            return false;
        }
        if tx.text_focused() { return false; }
        if event.is_command('k') {
            self.show_panel(Panel::Search, tx);
            return true;
        }
        let mods = event.mods;
        if mods.cmd || mods.ctrl || mods.alt || mods.logo { return false; }
        let Key::Text(value) = &event.key else { return false };
        if value.len() != 1 { return false; }
        let key = value.as_bytes()[0].to_ascii_lowercase() as char;
        if let Some(('g', until)) = prefix && tx.clock() <= until
            && let Some((_, slug)) = GO.iter().find(|(k, _)| *k == key)
        {
            self.navigate(&format!("/app/{slug}"), tx);
            return true;
        }
        if key == '?' || (key == '/' && mods.shift) {
            self.show_panel(Panel::Help, tx);
            return true;
        }
        if let Some(('n', until)) = prefix && tx.clock() <= until
            && let Some(action) = ACTIONS.iter().find(|a| a.key == Some(key))
        {
            self.run_command(&Command::Launch(*action), tx);
            return true;
        }
        if matches!(key, 'g' | 'n') {
            self.shell.prefix = Some((key, tx.clock() + 0.5));
            return true;
        }
        false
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

    fn navigate(&mut self, input: &str, tx: &mut Tx) -> bool {
        let Page::Open(session, i, _) = &self.page else { return false };
        let Some(destination) = resolve(session, self.companies[*i].id, input) else {
            self.feedback("Page unavailable or access denied.", tx);
            tx.focus("page-search", true);
            return false;
        };
        self.shell.search = TextEdit::new("");
        self.shell.panel = None;
        self.shell.request = None;
        self.shell.drawer = None;
        self.shell.feedback = None;
        self.after_setup = None;
        self.settings = destination.slug == "settings";
        if !self.settings {
            self.shell.current = destination;
        }
        tx.focus_when_shown(if self.settings { "idle-5" } else { "menu" }, true);
        true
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
    if let Some((panel, _)) = &shell.panel {
        let mut panel_body = body;
        match panel {
            Panel::Help => panel_body = panel_body.child(shortcuts()),
            Panel::Search => {
                let label = "Search items, pages, actions";
                panel_body = panel_body.child(text("Command palette").font(theme::TITLE))
                    .child(caption(label))
                    .child(super::super::field(p, &shell.search, label.into()).key("page-search")
                        .w((width - 68.0).clamp(180.0, 480.0))
                        .on_edit(|s: &mut Startup| &mut s.shell.search)
                        .on_submit(Startup::submit_search))
                    .child(caption("Enter: open first match · Tab: choose · Esc: close"));
                if let Some((message, _)) = shell.feedback {
                    panel_body = panel_body.child(caption(message).role("status").label(message));
                }
                let rows = commands(session, company.id, shell.search.text.as_str());
                if rows.is_empty() {
                    panel_body = panel_body.child(caption("No matches").role("status"));
                }
                let mut list = col().gap(4.0);
                for (i, command) in rows.into_iter().enumerate() {
                    let name = command.label().to_owned();
                    list = list.child(button(p, &format!("result-{i}"), &name,
                        move |s, tx| s.run_command(&command, tx)).py(5.0).w(w));
                }
                panel_body = panel_body.child(list);
            }
        }
        return panel_body.child(button(p, "close-panel", "Close · Esc", Startup::dismiss).w(w));
    }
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
        .child(button(p, "open-search", "Search pages · Ctrl+K", |s, tx| {
            s.show_panel(Panel::Search, tx);
        }).w(w))
        .child(button(p, "notifications", "Notifications", |s, tx| {
            s.feedback("No local notifications.", tx);
        }).w(148.0))
        .child(button(p, "refresh", "Refresh", Startup::refresh).w(108.0))
        .child(button(p, "menu", if open { "Hide navigation" } else { "Show navigation" },
            move |s, _| s.shell.drawer = Some(!open)).w(164.0));
    let mut body = body
        .child(caption(format!("Signed in to local books: {} · Account: {user}", company.label)))
        .child(account)
        .child(caption("Search items, pages and actions · ? for shortcuts"))
        .child(header)
        .child(caption(shell.updated.clone()).font(theme::FIGURE));
    if let Some((message, _)) = shell.feedback {
        body = body.child(caption(message).role("status").label(message));
    }
    let mut content = col().gap(10.0).padding(12.0).fill(p.card).radius(theme::RADIUS)
        .child(text(shell.current.label).font(theme::TITLE).label(format!("Workspace: {}", shell.current.label)));
    if let Some(request) = &shell.request {
        content = content.child(caption(format!("Requested: {}", request.label())).role("status"));
    }
    match shell.current.slug {
        "help" => content = content.child(shortcuts()),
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

fn shortcuts() -> El {
    col().gap(8.0)
        .child(text("Keyboard shortcuts").font(theme::TITLE))
        .child(caption("Ctrl+K: command palette · ?: shortcuts"))
        .child(caption("Tab: move focus · Enter: open · Esc: close"))
        .child(caption("G D  Dashboard · G C  Stock Catalog"))
        .child(caption("G V  Invoices · G B  Daybook"))
        .child(caption("G S  Suppliers · G P  Purchase Orders"))
        .child(caption("N I  New Item · N V  New Tax Invoice"))
        .child(caption("N P  New Purchase Order"))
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
        for action in ACTIONS {
            let rows = commands(&session, id, action.label);
            assert_eq!(rows.first().map(Command::label), Some(action.label));
            assert!(commands(&session, id.wrapping_add(1), action.label).is_empty());
        }
        assert!(commands(&session, id, "Movements").is_empty());
        assert_eq!(commands(&session, id, "Settings").is_empty(), login == clerk);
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
        assert!(commands(&session, id, "").is_empty());
        assert!(resolve(&session, id, "/app/help").is_none());
        assert!(session.set_timeout(id, 5).is_err());
    }
    std::fs::remove_dir_all(root)?;
    Ok(())
}
