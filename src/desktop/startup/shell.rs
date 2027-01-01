use super::{El, Operation, Page, Session, Startup, TextEdit, Tx, button, caption, theme};
pub(super) mod glass;
pub(super) mod icons;
use inventory::billing::reports;
mod inventory;
pub(super) use inventory::report_pdf;
pub(super) mod gestures;
mod help;
mod planning;
pub(super) use planning::{toggle, thumb};
mod migration;
use super::control;
use rune::Key;
use rune::{Color, Icon, ScrollSpec, col, icon, row, text};
use std::time::{SystemTime, UNIX_EPOCH};

// Keep a 420-pixel workspace usable alongside the collapsed navigation rail.
fn workspace_action(
    p: &theme::Palette,
    key: &str,
    label: &str,
    action: impl Fn(&mut Startup, &mut Tx) + Clone + 'static,
) -> El {
    control(p, key, label, action)
        .border(1., p.border)
        .radius(theme::RADIUS - 2.)
        .px(12.)
        .py(10.)
        .w(284.)
        .fill(p.card)
        .child(caption(label.to_owned()).color(p.card_foreground).wrap())
}

const GROUPS: [&str; 5] = [
    "Overview",
    "Billing & Accounts",
    "Inventory",
    "Procurement & Suppliers",
    "Migration & Admin",
];

#[derive(Clone, Copy)]
struct Route {
    slug: &'static str,
    label: &'static str,
    operation: Operation,
    group: Option<usize>,
}

const fn route(
    slug: &'static str,
    label: &'static str,
    operation: Operation,
    group: Option<usize>,
) -> Route {
    Route {
        slug,
        label,
        operation,
        group,
    }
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
    fn glyph(self) -> &'static Icon {
        match self.slug {
            "dashboard" => &icons::HOME,
            "invoices" => &icons::RECEIPT,
            "customers" => &icons::PEOPLE,
            "daybook" => &icons::CALENDAR,
            "ledgers" => &icons::BOOK,
            "catalog" => &icons::BOX,
            "suppliers" => &icons::TRUCK,
            "purchase-orders" => &icons::CART,
            "tally-import" => &icons::UPLOAD,
            "settings" => &icons::SETTINGS,
            _ => &icons::HELP,
        }
    }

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
        _ => {
            return ROUTES.iter().copied().find(|r| {
                r.visible()
                    && r.allowed(session, company)
                    && r.label.to_ascii_lowercase().contains(&query)
            });
        }
    };
    ROUTES
        .iter()
        .copied()
        .find(|r| r.slug == slug && r.allowed(session, company))
}

const GO: &[(char, &str)] = &[
    ('d', "dashboard"),
    ('c', "catalog"),
    ('v', "invoices"),
    ('b', "daybook"),
    ('s', "suppliers"),
    ('p', "purchase-orders"),
];

#[derive(Clone, Copy)]
struct Action {
    key: Option<char>,
    label: &'static str,
    slug: &'static str,
    operation: Operation,
}

const ACTIONS: &[Action] = &[
    Action {
        key: Some('i'),
        label: "New Item",
        slug: "catalog",
        operation: Inventory,
    },
    Action {
        key: Some('v'),
        label: "New Tax Invoice",
        slug: "invoices",
        operation: Billing,
    },
    Action {
        key: Some('p'),
        label: "New Purchase Order",
        slug: "purchase-orders",
        operation: Inventory,
    },
    Action {
        key: None,
        label: "New Supplier",
        slug: "suppliers",
        operation: Inventory,
    },
    Action {
        key: None,
        label: "Export Items CSV",
        slug: "catalog",
        operation: Operation::Export,
    },
];

#[derive(Clone)]
enum Command {
    Page(Route),
    Launch(Action),
    Item(String, String),
}

impl Command {
    fn group(&self) -> &'static str {
        match self {
            Self::Page(_) => "Pages",
            Self::Launch(_) => "Actions",
            Self::Item(..) => "Items",
        }
    }

    fn hint(&self) -> Option<String> {
        match self {
            Self::Page(route) => GO
                .iter()
                .find(|(_, slug)| *slug == route.slug)
                .map(|(key, _)| format!("G {}", key.to_ascii_uppercase())),
            Self::Launch(action) => action
                .key
                .map(|key| format!("N {}", key.to_ascii_uppercase())),
            Self::Item(..) => None,
        }
    }

    fn label(&self) -> &str {
        match self {
            Self::Page(route) if route.slug == "catalog" => "Catalog",
            Self::Page(route) => route.label,
            Self::Launch(action) => action.label,
            Self::Item(_, label) => label,
        }
    }
}

fn commands(session: &Session, company: u64, input: &str) -> Vec<Command> {
    search_rows(session, company, input).0
}

fn search_rows(session: &Session, company: u64, input: &str) -> (Vec<Command>, bool) {
    let q = input.trim().to_ascii_lowercase();
    if q.starts_with('/') {
        return (resolve(session, company, &q)
            .into_iter()
            .map(Command::Page)
            .collect(), false);
    }
    let mut rows = Vec::new();
    let result = session.palette_items(company, &q);
    let completed = result.is_ok() && !q.is_empty();
    if let Ok(items) = result {
        rows.extend(
            items
                .into_iter()
                .map(|(id, label)| Command::Item(id, label)),
        );
    }
    let movements = route("movements", "Movements", Inventory, Some(2));
    let order = [
        "dashboard",
        "catalog",
        "movements",
        "suppliers",
        "purchase-orders",
        "settings",
    ];
    let mut pages = ROUTES.to_vec();
    pages.push(movements);
    pages.sort_by_key(|route| {
        order
            .iter()
            .position(|&slug| slug == route.slug)
            .unwrap_or(order.len())
    });
    for route in &pages {
        if route.visible()
            && route.label.to_ascii_lowercase().contains(&q)
            && route.allowed(session, company)
        {
            rows.push(Command::Page(*route));
        }
    }
    for action in ACTIONS {
        if action.label.to_ascii_lowercase().contains(&q)
            && session.shortcut(company, action.operation).is_ok()
        {
            rows.push(Command::Launch(*action));
        }
    }
    (rows, completed)
}

#[derive(Default)]
struct SearchMotion {
    deadline: Option<f64>,
    empty: std::cell::Cell<bool>,
    seen: std::collections::HashSet<String>,
    badges: Vec<String>,
    previous: Vec<String>,
}

#[derive(Clone, Copy)]
enum Panel {
    Search,
    Help,
    Tour(usize),
}

enum Effect {
    Cue(&'static str),
    Focus(bool),
    Line { discounted: bool },
    Scan { added: bool },
    Collection { remaining: i64 },
    Alert { dismissed: bool, last: bool, read: bool },
}

impl From<&'static str> for Effect {
    fn from(name: &'static str) -> Self { Self::Cue(name) }
}

#[derive(Default)]
struct Motion {
    gesture: Option<gestures::Gesture>,
    accent: Option<gestures::Gesture>,
    confirmation: Option<gestures::Gesture>,
    wall: Option<f64>,
    rate: u8,
    late_frames: u8,
    now: f64,
    opened: Option<f64>,
    closing: Option<(Panel, f64)>,
    page: Option<f64>,
}

impl Motion {
    fn clear_effects(&mut self) {
        self.accent = None;
        self.confirmation = None;
    }

    fn cancel(&mut self, name: &str) {
        for cue in [&mut self.accent, &mut self.confirmation, &mut self.gesture] {
            *cue = cue.filter(|g| !g.matches(name));
        }
    }

    fn stop_gesture(&mut self) {
        self.gesture = None;
    }

    fn query_changed(&mut self) {
        self.stop_gesture();
        self.accent = None;
    }

    fn help_changed(&mut self) {
        self.accent = None;
    }

    fn remove_line(&mut self) -> bool {
        let animate_gap = self.progress("remove").is_none();
        self.clear_effects();
        animate_gap
    }

    fn leave_record(&mut self) {
        self.stop_gesture();
        self.clear_effects();
    }

    fn retire_effects(&mut self) {
        for cue in [&mut self.accent, &mut self.confirmation, &mut self.gesture] {
            *cue = cue.filter(|g| g.progress(self.now) < 1.);
        }
    }

    // Accents can play alongside a transaction confirmation. Text focus
    // borrows the confirmation only while the transaction has no cue.
    fn request(&mut self, effect: impl Into<Effect>) -> bool {
        // Input can arrive between the deadline and the next scheduled tick.
        self.retire_effects();
        let now = self.now;
        let start = |name| gestures::Gesture::start(name, now);
        match effect.into() {
            Effect::Focus(focused) => {
                if self.confirmation.is_some_and(|g| !g.matches("focus"))
                    || (!focused && self.confirmation.is_none())
                {
                    return false;
                }
                self.confirmation = if focused { start("focus") } else { None };
            }
            Effect::Line { discounted } => {
                self.confirmation = start("line");
                if discounted { self.accent = start("discount"); }
                else { self.cancel("discount"); }
            }
            Effect::Scan { added } => {
                self.accent = start("scan");
                self.confirmation = if added { start("line") } else { None };
            }
            Effect::Collection { remaining } => {
                self.accent = start("collection");
                if remaining >= 0 {
                    self.confirmation = start(if remaining == 0 { "settled" } else { "balance" });
                }
            }
            Effect::Alert { dismissed, last, read } => {
                if dismissed { self.accent = start("dismiss"); }
                if last { self.confirmation = start("last"); }
                else if read { self.accent = start("read"); }
            }
            Effect::Cue("plot") if self.progress("period").is_some() => return false,
            Effect::Cue("fold") if self.progress("print").is_some() => return false,
            Effect::Cue(name @ ("switch" | "demo" | "answer" | "hide-answer" | "chip" | "unchip"
                | "cards" | "tour-finished" | "supplier" | "dropdown" | "collapse" | "sort"
                | "method" | "statement" | "paper" | "fold" | "check" | "uncheck" | "category"
                | "reject" | "buyer" | "point")) => {
                if name == "paper" { self.page = None; }
                self.accent = start(name);
            }
            Effect::Cue(name) => self.confirmation = start(name),
        }
        true
    }

    fn reset(&mut self) {
        *self = Self::default();
    }

    fn panel(&mut self, closing: Option<Panel>, wall: f64, rate: u8) {
        self.reset();
        self.wall = Some(wall);
        self.rate = rate;
        if let Some(panel) = closing { self.closing = Some((panel, 0.)); }
        else { self.opened = Some(0.); }
    }

    fn enter_page(&mut self) {
        self.page = Some(self.now);
    }

    fn center_truck(&mut self, wall: f64) {
        self.advance(wall);
        if let Some(g) = &mut self.gesture { g.center_truck(self.now); }
    }

    // Only the visual timeline is scaled. Wake deadlines stay on Rune's clock.
    fn advance(&mut self, wall: f64) {
        let previous = self.wall.replace(wall).unwrap_or(wall);
        self.now += (wall - previous).max(0.) * f64::from(self.rate.max(1));
    }

    fn start_gesture(&mut self, slug: &'static str) {
        if matches!(slug, "theme" | "eye") && let Some(g) = self.gesture.as_mut().filter(|g| g.matches(slug)) {
            g.reverse(self.now);
        } else {
            self.gesture = gestures::Gesture::start(slug, self.now);
        }
    }

    fn activate(&mut self, slug: &'static str, tx: &mut Tx) {
        self.advance(tx.clock());
        self.start_gesture(slug);
        if self.gesture.is_some() {
            tx.instant();
            tx.wake_at(tx.clock() + 1. / 60.);
        }
    }

    fn progress(&self, slug: &str) -> Option<f32> {
        self.accent.into_iter()
            .chain(self.confirmation)
            .chain(self.gesture)
            .find(|g| g.matches(slug))
            .map(|g| g.progress(self.now))
    }

    fn active(&self) -> bool {
        self.gesture.is_some() || self.accent.is_some() || self.confirmation.is_some()
            || self.opened.is_some()
            || self.closing.is_some()
            || self.page.is_some()
    }

    fn tick(&mut self, tx: &mut Tx) -> bool {
        if !self.active() {
            return false;
        }
        let wall = tx.clock();
        // Two frame intervals with no presentation mean at least one miss.
        self.late_frames = if self.wall.is_some_and(|last| wall - last > 2. / 60.) {
            self.late_frames.saturating_add(1)
        } else { 0 };
        self.advance(wall);
        if self.late_frames >= 2 {
            for effect in [&mut self.accent, &mut self.confirmation] {
                *effect = effect.filter(|g| !g.matches("cards")
                    && (self.late_frames == 2 || !(g.matches("plot") || g.matches("period") || g.matches("remove"))));
            }
        }
        self.retire_effects();
        self.opened = self.opened.filter(|start| self.now - start < 0.2);
        self.page = self.page.filter(|start| self.now - start < 0.18);
        self.closing = self.closing.filter(|(_, start)| self.now - start < 0.15);
        tx.instant();
        if self.active() { tx.wake_at(tx.clock() + 1. / 60.); }
        true
    }

    // Shoppi Web styles.css: each segment has its own cubic easing.
    fn dialog(&self) -> (f32, f32, f32, f32) {
        if let Some((_, start)) = self.closing {
            let t = (self.now - start) as f32;
            return (
                1. - rune::Easing::EASE_OUT.eval((t / 0.12).min(1.)),
                1.,
                0.,
                1. - rune::Easing::EASE.eval(t / 0.15),
            );
        }
        let Some(start) = self.opened else {
            return (1., 1., 0., 1.);
        };
        let t = (self.now - start) as f32;
        let pop = rune::CubicBezier::new(0.34, 1.3, 0.64, 1.);
        let shade = rune::Easing::EASE.eval((t / 0.15).min(1.));
        if t < 0.12 {
            let k = pop.eval(t / 0.12);
            (k.min(1.), 0.985 + 0.019 * k, 4. * (1. - k), shade)
        } else {
            (1., 1.004 - 0.004 * pop.eval((t - 0.12) / 0.08), 0., shade)
        }
    }
}

#[derive(Default)]
struct Specifications {
    key: Option<String>,
    fields: Vec<(String, bool, TextEdit)>,
}

pub(super) struct Shell {
    migration: migration::State,
    planning: planning::State,
    stock_group: Option<usize>,
    stock_page: usize,
    restock_page: usize,
    all_presets: bool,
    dismissed: std::collections::HashSet<String>,
    po: inventory::billing::purchases::Purchases,
    inventory: inventory::State,
    bill: inventory::billing::Bill,
    day: reports::Day,
    customer_editor: inventory::billing::Bill,
    specs: Specifications,
    motion: Motion,
    switch: Option<(String, f32)>,
    plot: planning::Plot,
    alert_counts: std::cell::Cell<Option<(usize, usize)>>,
    alert_pending: std::cell::Cell<Option<&'static str>>,
    alert_row: Option<usize>,
    departing_alert: Option<(bool, String)>,
    panel: Option<(Panel, String)>,
    request: Option<Command>,
    prefix: Option<(char, f64)>,
    current: Route,
    collapsed: [bool; GROUPS.len()],
    expanded: bool,
    search: TextEdit,
    faq: TextEdit,
    query_motion: SearchMotion,
    field_focus: Option<String>,
    invalid_record: usize,
    disclosure_height: f32,
    disclosure_from: f32,
    category_from: (f32, f32),
    statement_height: f32,
    closing_answer: Option<usize>,
    answer: Option<usize>,
    selection: usize,
    updated: String,
    invoices: Option<u64>,
    feedback_icon: Option<&'static str>,
    feedback: Option<(&'static str, f64)>,
}

// Only hosted scripted captures can opt into a synthetic device or storage outcome.
fn replay_outcome(operation: &str) -> Option<String> {
    let value = std::env::var("SHOPPI_REPLAY_OUTCOME").ok()?;
    let (name, outcome) = value.split_once('=')?;
    (name == operation && std::env::args_os().any(|arg| arg == "--script"))
        .then(|| outcome.to_owned())
}

fn timestamp() -> String {
    if std::env::args_os().any(|arg| arg == "--snap") {
        return "Updated 12:00:00 UTC".into();
    }
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    format!(
        "Updated {:02}:{:02}:{:02} UTC",
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60
    )
}

impl Default for Shell {
    fn default() -> Self {
        Self {
            motion: Motion::default(),
            switch: None,
            plot: Default::default(),
            alert_counts: Default::default(),
            alert_pending: Default::default(),
            alert_row: None,
            departing_alert: None,
            prefix: None,
            panel: None,
            request: None,
            migration: Default::default(),
            planning: Default::default(),
            stock_group: None,
            stock_page: 0,
            restock_page: 0,
            all_presets: false,
            dismissed: Default::default(),
            po: Default::default(),
            inventory: inventory::State::default(),
            bill: inventory::billing::Bill::default(),
            day: reports::Day::default(),
            customer_editor: inventory::billing::Bill::default(),
            specs: Specifications::default(),
            current: DASHBOARD,
            collapsed: [false; GROUPS.len()],
            expanded: false,
            search: TextEdit::new(""),
            faq: TextEdit::new(""),
            query_motion: SearchMotion::default(),
            field_focus: None,
            invalid_record: 0,
            disclosure_height: 0.,
            disclosure_from: 0.,
            category_from: (0., 0.),
            statement_height: 0.,
            closing_answer: None,
            answer: None,
            selection: 0,
            updated: timestamp(),
            invoices: None,
            feedback_icon: None,
            feedback: None,
        }
    }
}

impl Startup {
    pub(super) fn flip(&mut self, key: &str, on: bool, tx: &mut Tx) {
        let (from, _) = self.thumb(key, on);
        self.shell.switch = Some((key.to_owned(), from));
        self.effect("switch", tx);
    }

    pub(super) fn thumb(&self, key: &str, on: bool) -> (f32, f32) {
        let end = if on { 1. } else { 0. };
        if let Some((target, from)) = &self.shell.switch
            && target == key && let Some(t) = self.progress("switch") {
            let ease = t * t * (3. - 2. * t);
            return (from + (end - from) * ease, 1. - 0.06 * (t * std::f32::consts::PI).sin());
        }
        (end, 1.)
    }

    pub(super) fn toggle_animations(&mut self, tx: &mut Tx) {
        let saved = super::Store::local_root().is_ok_and(|root| {
            let path = root.join("Shoppi/motion-off");
            if self.animations {
                std::fs::write(path, b"off").is_ok()
            } else {
                std::fs::remove_file(path).is_ok()
            }
        });
        if !saved {
            self.feedback("Unable to save animation preference.", tx);
            return;
        }
        self.animations = !self.animations;
        self.speed.discard();
        self.editor.speed_error = false;
        self.shell.motion.reset();
        self.shell.query_motion.deadline = None;
        tx.settle();
        if self.animations { self.effect("demo", tx); }
        tx.focus_when_shown("interactive-animations", true);
    }

    pub(super) fn change_rate(&mut self, wall: f64) {
        if self.animations && !self.system_still.get() {
            self.shell.motion.advance(wall);
        } else {
            self.shell.motion.reset();
        }
        self.shell.motion.rate = self.speed.rate();
    }

    fn effect(&mut self, effect: impl Into<Effect>, tx: &mut Tx) {
        if !self.animations || self.system_still.get() { return; }
        let motion = &mut self.shell.motion;
        motion.rate = self.speed.rate();
        motion.advance(tx.clock());
        if !motion.request(effect) { return; }
        tx.instant();
        tx.wake_at(tx.clock() + 1. / 60.);
    }

    pub(super) fn animate(&mut self, slug: &'static str, tx: &mut Tx) {
        if self.animations && !self.system_still.get() {
            self.shell.motion.rate = self.speed.rate();
            self.shell.motion.activate(slug, tx);
        } else {
            // Land implicit Rune color and layout tracks on this same input frame.
            tx.settle();
        }
    }

    fn dropdown_pose(&self, open: bool, from: f32) -> f32 {
        let t = self.progress(if open { "dropdown" } else { "collapse" }).unwrap_or(1.);
        let target = if open { 1. } else { 0. };
        from + (target - from) * t * t * (3. - 2. * t)
    }

    fn disclosure(&self, open: bool) -> f32 {
        let name = if open { "answer" } else { "hide-answer" };
        let t = self.progress(name).unwrap_or(1.);
        let target = if open { 1. } else { 0. };
        self.shell.disclosure_from + (target - self.shell.disclosure_from) * t * t * (3. - 2. * t)
    }

    fn disclose(&mut self, open: bool, same: bool, tx: &mut Tx) {
        self.shell.disclosure_from = if same { self.disclosure(!open) } else { 0. };
        if !same { self.shell.disclosure_height = 0.; }
        self.effect(if open { "answer" } else { "hide-answer" }, tx);
    }

    fn reveal(&self, body: El, open: bool) -> El {
        let content = body.shrink_by(0.).on_layout(|s: &mut Startup, [_, _, _, h]| {
            s.shell.disclosure_height = h;
        });
        let mut clip = col().w_full().clip_rounded(0.);
        let k = self.disclosure(open);
        if k < 1. { clip = clip.max_h(k * self.shell.disclosure_height); }
        if !open { clip = clip.inert(); }
        clip.child(content)
    }

    fn outcome(&self, name: &str, ink: Color) -> Option<El> {
        self.progress(name).map(|t| gestures::outcome(name, t, ink).inert())
    }

    pub(super) fn progress(&self, slug: &str) -> Option<f32> {
        self.shell.motion.progress(slug).filter(|_| self.animations && !self.system_still.get())
    }

    fn show_panel(&mut self, panel: Panel, tx: &mut Tx) {
        tx.instant();
        let now = tx.clock();
        self.shell.motion.panel(None, now, self.speed.rate());
        tx.wake_at(now + 1. / 60.);
        self.shell.query_motion = SearchMotion::default();
        self.shell.search = TextEdit::new("");
        let key = match panel {
            Panel::Search => {
                self.animate("search", tx);
                "page-search"
            }
            Panel::Help => "close-panel",
            Panel::Tour(_) => "tour-next",
        };
        self.shell.panel = Some((panel, tx.focused().unwrap_or("menu").to_owned()));
        self.shell.selection = 0;
        self.shell.feedback = None;
        tx.focus_when_shown(key, true);
    }

    fn dismiss(&mut self, tx: &mut Tx) {
        if let Some((panel, previous)) = self.shell.panel.take() {
            self.shell.close_panel(panel, tx);
            self.shell.feedback = None;
            tx.focus_when_shown(previous, true);
        }
    }

    fn run_command(&mut self, command: &Command, tx: &mut Tx) {
        let Page::Open(session, i, _) = &self.page else {
            return;
        };
        let id = self.companies[*i].id;
        let slug = match command {
            Command::Page(route) if route.slug == "movements" && route.allowed(session, id) => {
                if self.navigate("/app/dashboard", tx) {
                    tx.scroll_center("stock-movements");
                    tx.focus_when_shown("activity-0", true);
                }
                return;
            }
            Command::Page(route) => route.slug,
            Command::Launch(a) if session.shortcut(id, a.operation).is_ok() => a.slug,
            Command::Item(item, _)
                if session
                    .palette_items(id, self.shell.search.text.as_str())
                    .is_ok_and(|rows| rows.iter().any(|(key, _)| key == item)) =>
            {
                "catalog"
            }
            _ => return self.feedback("Page unavailable or access denied.", tx),
        };
        if matches!(command, Command::Launch(_)) && self.shell.po.editing() {
            self.dismiss(tx);
            return self.feedback("Finish or cancel the current purchase first.", tx);
        }
        if self.navigate(&format!("/app/{slug}"), tx) && !matches!(command, Command::Page(_)) {
            if let Command::Item(key, _) = command
                && let Page::Open(session, _, _) = &self.page
                && let Ok(item) = session.catalog_item(id, key)
            {
                self.shell.inventory.search = TextEdit::new(self.shell.search.text.as_str());
                self.shell.inventory.open_search_result(item, tx);
            }
            if matches!(command, Command::Launch(a) if a.label == "Export Items CSV") {
                tx.focus_when_shown("catalog-file", true);
            }
            self.shell.request = Some(command.clone());
            if slug == "invoices" && !self.shell.bill.recovering() {
                self.start_invoice(tx);
            }
            if slug == "purchase-orders" {
                self.new_order(tx);
            }
            if matches!(command, Command::Launch(a) if matches!(a.label,"New Item"|"New Supplier"))
            {
                self.new_record(tx);
            }
        }
    }

    fn search_changed(&mut self, tx: &mut Tx) {
        self.shell.motion.query_changed();
        let state = &mut self.shell.query_motion;
        state.empty.set(false);
        state.deadline = None;
        if !self.animations || self.system_still.get() { return; }
        let text = self.shell.search.text.as_str();
        if !text.trim().is_empty() {
            let end = tx.clock() + 0.300;
            state.deadline = Some(end);
            tx.wake_at(end);
        }
        let badges = crate::store::inventory::PaletteQuery::parse(text)
            .map(|q| q.badges(false)).unwrap_or_default();
        state.previous = std::mem::replace(&mut state.badges, badges);
        if state.previous.len() != state.badges.len() {
            let adding = state.previous.len() < state.badges.len();
            self.effect(if adding { "chip" } else { "unchip" }, tx);
        }
    }

    fn poll_search(&mut self, tx: &mut Tx) {
        let state = &mut self.shell.query_motion;
        if !self.animations || self.system_still.get() {
            state.deadline = None;
            return;
        }
        if !state.empty.get() { self.shell.motion.cancel("curious"); }
        let Some(end) = state.deadline else { return };
        if tx.clock() < end { tx.wake_at(end); return; }
        state.deadline = None;
        if state.empty.get() && self.shell.feedback.is_none()
            && matches!(self.shell.panel, Some((Panel::Search, _)))
            && state.seen.insert(self.shell.search.text.trim().to_ascii_lowercase())
        {
            self.animate("curious", tx);
        }
    }

    fn submit_search(&mut self, tx: &mut Tx) {
        let Page::Open(session, i, _) = &self.page else {
            return;
        };
        let rows = commands(
            session,
            self.companies[*i].id,
            self.shell.search.text.as_str(),
        );
        if let Some(selected) = rows.get(self.shell.selection) {
            self.run_command(selected, tx);
        } else {
            self.feedback("Page unavailable or access denied.", tx);
        }
    }

    pub(super) fn shell_key(&mut self, event: &rune::KeyEvent, tx: &mut Tx) -> bool {
        if self.shell.panel.is_none() && super::speed::key(self, event, tx) {
            return true;
        }
        let prefix = self.shell.prefix.take();
        if !matches!(self.page, Page::Open(..))
            || self.setup.is_some()
            || self.managing
            || matches!(self.after_setup, Some(super::onboarding::AfterSetup::Done))
        {
            return false;
        }
        if self.preset_open() {
            if event.key == Key::Escape {
                self.escape_preset(tx);
                return true;
            }
            return false;
        }
        if self.shell.planning.open {
            if event.key == Key::Escape {
                planning::close(self, tx);
                return true;
            }
            return false;
        }
        if self.settings && self.shell.panel.is_none() && self.settings_key(event, tx) {
            return true;
        }
        if self.shell.panel.is_some() {
            if tx.focused() == Some("page-search")
                && matches!(event.key, Key::Down | Key::Up)
                && let Page::Open(session, i, _) = &self.page
            {
                let query = self.shell.search.text.as_str();
                let count = commands(session, self.companies[*i].id, query).len();
                if count > 0 {
                    let step = if event.key == Key::Down { 1 } else { count - 1 };
                    let index = (self.shell.selection + step) % count;
                    self.shell.selection = index;
                    tx.scroll_into_view(format!("result-{index}"));
                }
                return true;
            }
            if event.key == Key::Escape {
                self.dismiss(tx);
                return true;
            }
            return false;
        }
        if event.key == Key::Escape && self.dismiss_editor(tx) {
            return true;
        }
        if self.shell.po.drawer_open(self)
            || self.shell.inventory.drawer(self.shell.current.slug)
            || self.shell.bill.modal(self.shell.current.slug)
        {
            return false;
        }
        if tx.text_focused() {
            return false;
        }
        if event.is_command('k') {
            self.show_panel(Panel::Search, tx);
            return true;
        }
        let mods = event.mods;
        if mods.cmd || mods.ctrl || mods.alt || mods.logo {
            return false;
        }
        let Key::Text(value) = &event.key else {
            return false;
        };
        if value.len() != 1 {
            return false;
        }
        let key = value.as_bytes()[0].to_ascii_lowercase() as char;
        if let Some(('g', until)) = prefix
            && tx.clock() <= until
            && let Some((_, slug)) = GO.iter().find(|(k, _)| *k == key)
        {
            self.navigate(&format!("/app/{slug}"), tx);
            return true;
        }
        if key == '?' || (key == '/' && mods.shift) {
            self.show_panel(Panel::Help, tx);
            return true;
        }
        if let Some(('n', until)) = prefix
            && tx.clock() <= until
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

    pub(super) fn feedback(&mut self, message: &'static str, tx: &mut Tx) {
        let until = tx.clock() + 5.0;
        self.shell.feedback_icon = None;
        self.shell.feedback = Some((message, until));
        tx.wake_at(until);
    }

    fn confirmation(&self, name: &str, ink: Color) -> El {
        gestures::outcome(name, self.progress(name).unwrap_or(1.), ink).inert()
    }

    fn exported(&mut self, message: &'static str, tx: &mut Tx) {
        self.feedback(message, tx);
        self.shell.feedback_icon = Some("export");
        self.effect("export", tx);
    }

    fn feedback_view(&self, message: &'static str, p: &theme::Palette) -> El {
        self.status_view(message, self.shell.feedback_icon, p)
    }

    fn status_view(&self, message: &'static str, icon: Option<&'static str>, p: &theme::Palette) -> El {
        let status = caption(message).role("status").label(message).wrap();
        if let Some(name) = icon {
            row().center_y().gap(6.).child(self.confirmation(name, p.primary)).child(status.wrap())
        } else { status }
    }

    pub(super) fn flush_bill(&mut self, input: bool, now: std::time::Duration) {
        if self.shell.current.slug == "invoices"
            && let Page::Open(session, i, ..) = &self.page
        {
            // Never defer a final attempt at the lock deadline or explicit checkout.
            if input || !self.shell.bill.retry_pending() || session.idle_deadline().is_some_and(|t| t <= now) {
                self.shell.bill.flush(session, self.companies[*i].id);
            }
        }
    }

    pub(super) fn poll_shell(&mut self, tx: &mut Tx) -> bool {
        self.shell.motion.rate = self.speed.rate();
        let focus = tx.focused().filter(|_| tx.text_focused());
        if focus != self.shell.field_focus.as_deref() {
            self.shell.field_focus = focus.map(str::to_owned);
            let focused = focus.is_some();
            self.effect(Effect::Focus(focused), tx);
        }
        if let Some(event) = self.shell.alert_pending.take() {
            self.effect(event, tx);
        }
        let history_changed = self.shell.bill.sync_history_query();
        self.poll_search(tx);
        let closing = self.shell.motion.closing.is_some();
        let stopped = (!self.animations || self.system_still.get()) && self.shell.motion.active();
        if stopped {
            self.shell.motion.reset();
            tx.settle();
        }
        let moving =
            stopped | self.shell.motion.tick(tx) | self.poll_capture(tx) | self.poll_migration(tx) | self.poll_delivery(tx);
        if self.shell.departing_alert.is_some() && self.progress("dismiss").is_none() {
            self.shell.departing_alert = None;
        }
        if closing && self.shell.motion.closing.is_none() {
            self.shell.search = TextEdit::new("");
        }
        if let Some((_, until)) = self.shell.feedback {
            if tx.clock() >= until {
                self.shell.feedback = None;
                return true;
            }
            tx.wake_at(until);
        }
        moving || history_changed
    }

    pub(super) fn navigate(&mut self, input: &str, tx: &mut Tx) -> bool {
        let Page::Open(session, i, _) = &self.page else {
            return false;
        };
        let Some(destination) = resolve(session, self.companies[*i].id, input) else {
            self.feedback("Page unavailable or access denied.", tx);
            tx.focus("page-search", true);
            return false;
        };
        if let Some((panel, _)) = self.shell.panel.take() {
            self.shell.close_panel(panel, tx);
        }
        let entering = destination.slug != self.shell.current.slug;
        if self.shell.current.slug == "invoices" && self.shell.bill.pending_receipt() {
            tx.focus_when_shown("back-history", true);
            return false;
        }
        if self.shell.current.slug == "invoices"
            && self.shell.bill.recovering()
            && destination.slug != "invoices"
        {
            tx.focus_when_shown("resume-draft", true);
            return false;
        }
        if matches!(self.shell.current.slug, "customers" | "ledgers")
            != matches!(destination.slug, "customers" | "ledgers")
        {
            self.shell.bill.leave_editor();
            std::mem::swap(&mut self.shell.bill, &mut self.shell.customer_editor);
        }
        self.shell.bill.leave_editor();
        if destination.slug == "invoices" {
            self.shell.bill.start(session, self.companies[*i].id);
            self.shell.bill.recent();
        }
        self.shell.stock_group = None;
        self.shell.stock_page = 0;
        self.shell.planning = Default::default();
        self.shell.migration = Default::default();
        self.shell.po = Default::default();
        self.shell.inventory = inventory::State::default();
        self.shell.inventory.entering = entering;
        self.shell.request = None;
        self.shell.specs = Specifications::default();
        self.shell.feedback = None;
        self.after_setup = None;
        self.settings = destination.slug == "settings";
        self.speed.discard();
        self.shell.switch = None;
        self.shell.plot = Default::default();
        self.shell.alert_row = None;
        self.shell.departing_alert = None;
        self.shell.alert_pending.set(None);
        self.shell.motion.reset();
        self.shell.current = destination;
        if destination.slug == "help" {
            self.shell.faq = TextEdit::new("");
            self.shell.answer = None;
            tx.scroll_to("workspace", 0., 0.);
            tx.focus_when_shown("faq-search", true);
        } else if self.settings {
            self.open_settings_tab(0, tx);
        } else if matches!(destination.slug, "suppliers" | "catalog") {
            tx.scroll_to("workspace", 0., 0.);
            tx.focus_when_shown("new-record", true);
        } else if destination.slug == "daybook" {
            tx.scroll_to("workspace", 0., 0.);
            tx.focus_when_shown("day-search", true);
        } else if matches!(destination.slug, "customers" | "ledgers" | "invoices") {
            tx.scroll_to("workspace", 0., 0.);
            tx.focus_when_shown(
                if self.shell.bill.recovering() {
                    "resume-draft"
                } else if destination.slug == "invoices" {
                    "start-invoice"
                } else {
                    "bill-0"
                },
                true,
            );
        } else if matches!(
            destination.slug,
            "tally-import" | "analytics" | "ai-insights"
        ) {
            let key = match destination.slug {
                "analytics" => "switch-report",
                "ai-insights" => "lead",
                _ if session.has_stage(self.companies[*i].id).unwrap_or(false) => "resume",
                _ => "browse-xml",
            };
            tx.scroll_to("workspace", 0., 0.);
            tx.focus_when_shown(key, true);
        } else if destination.visible() {
            tx.focus_when_shown(format!("nav-{}", destination.slug), true);
        } else {
            tx.focus_when_shown("menu", true);
        }
        if entering && self.animations && !self.system_still.get() {
            if destination.slug == "dashboard" {
                self.effect("cards", tx);
            } else {
                self.shell.motion.enter_page();
                tx.instant();
                tx.wake_at(tx.clock() + 1. / 60.);
            }
        }
        self.animate(destination.slug, tx);
        true
    }

    pub(super) fn refresh(&mut self, tx: &mut Tx) {
        self.refresh_from("refresh", tx);
    }

    fn refresh_from(&mut self, action: &'static str, tx: &mut Tx) {
        let Page::Open(session, i, _) = &self.page else {
            return;
        };
        let id = self.companies[*i].id;
        if !self.shell.current.allowed(session, id)
            || !matches!(session.setup_state(id), Ok(None))
            || replay_outcome("refresh").as_deref() == Some("failed")
        {
            self.feedback("Cannot refresh local books. Sign in again.", tx);
            return;
        }
        let Ok(count) = session.invoice_count(id) else {
            self.feedback("Cannot refresh local books. Sign in again.", tx);
            return;
        };
        session.discard_overview();
        self.shell.invoices = Some(count);
        self.shell.updated = timestamp();
        self.animate(action, tx);
        self.feedback("Local books refreshed.", tx);
    }
}

impl Shell {
    pub(super) fn alert_waiting(&self) -> bool { self.alert_pending.get().is_some() }

    pub(super) fn discard_summary(&mut self) {
        self.invoices = None;
    }

    fn close_panel(&mut self, panel: Panel, tx: &mut Tx) {
        tx.instant();
        let now = tx.clock();
        self.query_motion = SearchMotion::default();
        self.motion.panel(Some(panel), now, self.motion.rate);
        tx.wake_at(now + 1. / 60.);
    }
}

fn pill(p: &theme::Palette, el: El, glyph: &'static Icon, size: f32) -> El {
    pill_face(p, el, size).child(
        icon(glyph, size * 0.45)
            .color(p.sidebar_foreground)
            .absolute(size * 0.275, size * 0.275),
    )
}

fn pill_face(p: &theme::Palette, el: El, size: f32) -> El {
    el.size(size, size)
        .radius(size / 2.)
        .center()
        .fill(p.card.alpha(0.9))
        .border(1., p.border.alpha(0.75))
        .shadow(1., 3., Color::default().alpha(0.08))
        .hover(p.sidebar_accent)
        .press(p.sidebar_border)
}

pub(super) fn view(
    root: El,
    s: &Startup,
    p: &theme::Palette,
    (width, height): (f32, f32),
    dark: bool,
    reduced: bool,
    frame: rune::ChromeInsets,
) -> El {
    let mut body = root;
    let Page::Open(session, i, user) = &s.page else {
        return body;
    };
    let company = &s.companies[*i];
    let shell = &s.shell;
    let gesture = shell.motion.gesture.filter(|_| !reduced);
    let allowed = |route: Route| route.allowed(session, company.id);
    if !allowed(shell.current) {
        return body.child(caption("Access denied."));
    }
    let w = (width - 68.0).clamp(180.0, 240.0);
    let mut overlay = None;
    let panel_height = (height - frame.height).max(1.);
    let mut modal_root = None;
    let active = shell.panel.is_some();
    let closing = shell.motion.closing.filter(|_| !reduced);
    if let Some(panel) = shell
        .panel
        .as_ref()
        .map(|(kind, _)| *kind)
        .or(closing.map(|(kind, _)| kind))
    {
        if active {
            modal_root = Some(body);
            body = col().size(width, height).absolute(0., 0.).inert();
        }
        let panel_width = (width - 16.).clamp(200., 512.);
        let inner = panel_width - 34.;
        let mut panel_body = col()
            .key("command-dialog")
            .role("dialog")
            .w(panel_width)
            .padding(16.)
            .gap(10.)
            .fill(p.background)
            .border(1., p.border)
            .radius(12.)
            .shadow(6., 18., Color::default().alpha(0.15));
        match panel {
            Panel::Tour(index) => {
                panel_body = help::tour(panel_body, index, session, company.id, p, inner);
            }
            Panel::Help => panel_body = panel_body.child(shortcuts(p, inner, height)),
            Panel::Search => {
                let label = "Search items, pages, actions";
                let inner = panel_width - 2.;
                let (rows, completed) = search_rows(session, company.id, &shell.search.text);
                let empty = completed && rows.is_empty() && shell.feedback.is_none();
                shell.query_motion.empty.set(empty);
                let input = rune::text_input(&shell.search, rune::TextStyle::new(14., 400.))
                    .single_line()
                    .label(label)
                    .placeholder("Search items, pages, actions…", p.muted_foreground)
                    .key("page-search")
                    .w(inner - 84.)
                    .h(36.)
                    .py(8.)
                    .color(p.foreground)
                    .on_edit(|s: &mut Startup| &mut s.shell.search)
                    .on_input_change(|s: &mut Startup, tx| {
                        s.search_changed(tx);
                        s.shell.selection = 0;
                        s.shell.feedback = None;
                        tx.scroll_to("command-list", 0., 0.);
                    })
                    .on_submit(Startup::submit_search);
                panel_body = col()
                    .key("command-dialog")
                    .role("dialog")
                    .label("Search")
                    .w(panel_width)
                    .fill(p.background)
                    .border(1., p.border)
                    .radius(12.)
                    .shadow(6., 18., Color::default().alpha(0.15))
                    .child(
                        row()
                            .center_y()
                            .h(48.)
                            .px(12.)
                            .gap(8.)
                            .child(if let Some(t) = s.progress("curious").filter(|_| empty) {
                                gestures::curious(t, p.muted_foreground)
                            } else {
                                gestures::draw(gesture, shell.motion.now, "search",
                                    &icons::LENS, false, 20., p.muted_foreground)
                            })
                            .child(input)
                            .child(
                                control(p, "close-panel", "Close · Esc", Startup::dismiss)
                                    .size(24., 24.)
                                    .center()
                                    .child(icon(&icons::CROSS, 16.).color(p.muted_foreground)),
                            ),
                    )
                    .child(col().size(inner, 1.).fill(p.border));
                let parsed = crate::store::inventory::PaletteQuery::parse(&shell.search.text);
                let filters = |empty| {
                    let mut badges = col().gap(4.).px(8.);
                    let state = &shell.query_motion;
                    let removing = s.progress("unchip");
                    let values = parsed.as_ref().map(|q| q.badges(empty)).unwrap_or_default();
                    let clear = values.is_empty();
                    let mut display = values.clone();
                    if removing.is_some() {
                        for (i, old) in state.previous.iter().take(if empty { 2 } else { 4 }).enumerate() {
                            if !values.contains(old) {
                                display.insert(i.min(display.len()), old.clone());
                            }
                        }
                    }
                    if !display.is_empty() {
                        let mut line = row().gap(4.);
                        let mut used = 0.;
                        for value in display {
                            let w = (value.chars().count() as f32 * 6. + 16.).min(inner - 55.);
                            if used > 0. && used + w > inner - 55. {
                                badges = badges.child(line);
                                line = row().gap(4.);
                                used = 0.;
                            }
                            let gone = !values.contains(&value);
                            let added = !state.previous.contains(&value);
                            let t = removing.unwrap_or(1.);
                            let slot = if gone && !clear { w * (1. - t).powi(2) } else { w };
                            let clip = if gone && !clear { w * (1. - t / 0.6).max(0.) }
                                else if added { w * s.progress("chip").unwrap_or(1.) } else { w };
                            let face = caption(value)
                                    .font(rune::TextStyle::new(10., 500.).lh(14.))
                                    .w(w)
                                    .wrap()
                                    .px(6.)
                                    .py(2.)
                                    .border(1., p.border)
                                    .radius(6.).shrink_by(0.);
                            let chip = col().w(clip).clip_rounded(0.).child(face);
                            line = line.child(col().w(slot).child(if gone { chip.inert() } else { chip }));
                            used += slot + 4.;
                        }
                        if used > 0. {
                            badges = badges.child(line);
                        }
                    }
                    if clear { badges.opacity(1. - removing.unwrap_or(0.)) } else { badges }
                };
                let mut list = col()
                    .key("command-list")
                    .w(inner)
                    .h((height - 86.).clamp(
                        64.,
                        if rows.is_empty() && parsed.is_none() {
                            68.
                        } else {
                            300.
                        },
                    ))
                    .scroll(ScrollSpec::default())
                    .px(8.)
                    .py(4.);
                if let Some((message, _)) = shell.feedback {
                    list = list.child(caption(message).role("status"));
                }
                if rows.is_empty() {
                    list = list.child(
                        caption("No items match your query.")
                            .label("No matches")
                            .role("status")
                            .py(20.),
                    );
                }
                if parsed.is_none() && s.progress("unchip").is_some() {
                    list = list.child(filters(rows.is_empty()));
                }
                if rows.is_empty() && parsed.is_some() {
                    list = list.child(filters(true));
                }
                let mut group = "";
                let width = inner - 31.;
                for (i, command) in rows.into_iter().enumerate() {
                    if group != command.group() {
                        group = command.group();
                        list = list.child(
                            caption(if group == "Items" && parsed.is_some() {
                                "Search Results"
                            } else {
                                group
                            })
                            .label(group)
                            .font(rune::TextStyle::new(12., 500.).lh(16.))
                            .px(8.)
                            .py(6.)
                            .color(p.muted_foreground),
                        );
                    }
                    if i == 0 && parsed.is_some() && group == "Items" {
                        list = list.child(filters(false));
                    }
                    let name = command.label().to_owned();
                    let glyph = match &command {
                        Command::Page(route) if route.slug == "movements" => &icons::ARROWS,
                        Command::Page(route) if route.slug == "purchase-orders" => &icons::CART,
                        Command::Page(route) if route.slug == "settings" => &icons::GEAR,
                        Command::Page(route) => route.glyph(),
                        Command::Launch(_) => &icons::PLUS,
                        Command::Item(..) => &icons::BOX,
                    };
                    let mut line =
                        row()
                            .center_y()
                            .gap(8.)
                            .px(8.)
                            .h(44.)
                            .child(icon(glyph, 20.).color(
                                if matches!(command, Command::Item(..)) {
                                    p.muted_foreground
                                } else {
                                    p.foreground
                                },
                            ));
                    if let Command::Item(key, _) = &command
                        && let Ok((title, sku, units, point)) =
                            session.search_stock(company.id, key)
                    {
                        let color = if units <= 0 {
                            p.destructive
                        } else if units <= point {
                            rune::oklch_mapped(0.77, 0.19, 70.)
                        } else {
                            rune::oklch_mapped(0.7, 0.17, 162.)
                        };
                        line = line
                            .child(col().size(8., 8.).radius(4.).fill(color))
                            .child(
                                caption(title)
                                    .font(rune::TextStyle::new(14., 400.))
                                    .w((width - 207.).max(40.)),
                            )
                            .child(
                                caption(sku)
                                    .font(rune::TextStyle::new(12., 400.).mono())
                                    .color(p.muted_foreground)
                                    .w(106.),
                            )
                            .child(
                                caption(units.to_string())
                                    .font(rune::TextStyle::new(12., 400.).mono())
                                    .px(6.)
                                    .py(2.)
                                    .fill(p.muted)
                                    .radius(4.),
                            );
                    } else {
                        line = line.child(
                            caption(&name)
                                .font(rune::TextStyle::new(14., 400.))
                                .w(width - 94.),
                        );
                        if matches!(command, Command::Launch(_))
                            && let Some(hint) = command.hint()
                        {
                            line = line.child(caption(hint).color(p.muted_foreground));
                        }
                    }
                    let mut entry = control(p, &format!("result-{i}"), &name, move |s, tx| {
                        s.run_command(&command, tx)
                    })
                    .w(width)
                    .radius(8.)
                    .hover(p.muted)
                    .press(p.border)
                    .child(line);
                    if shell.selection == i {
                        entry = entry.fill(p.muted).label(format!("Selected: {name}"));
                    }
                    list = list.child(entry);
                }
                panel_body = panel_body.child(list);
            }
        }
        let (opacity, scale, dy, shade) = if reduced {
            (1., 1., 0., 1.)
        } else {
            shell.motion.dialog()
        };
        let close = if matches!(panel, Panel::Tour(_)) {
            "Skip tour · Esc"
        } else {
            "Close · Esc"
        };
        let dialog = if matches!(panel, Panel::Search) {
            panel_body
        } else {
            panel_body.child(button(p, "close-panel", close, Startup::dismiss).w(inner))
        }
        .scale(scale)
        .opacity(opacity);
        let layer = col()
            .key("panel-layer")
            .absolute(0., 0.)
            .size(width, height)
            .fill(Color::default().alpha(0.3 * shade))
            .child(
                col()
                    .absolute(0., dy)
                    .size(width, height)
                    .center()
                    .child(dialog),
            );
        overlay = Some(if active { layer } else { layer.inert() });
    }
    if !active && shell.planning.open {
        modal_root = Some(body);
        body = col().size(width, height).absolute(0., 0.).inert();
    }
    if !active && s.preset_open() {
        modal_root = Some(body);
        body = col().size(width, height).absolute(0., 0.).inert();
        overlay = Some(super::settings::dialog(
            s,
            p,
            session,
            company.id,
            width,
            panel_height,
        ));
    }
    if !active && shell.inventory.drawer(shell.current.slug) {
        modal_root = Some(body);
        body = col().size(width, height).absolute(0., 0.).inert();
        overlay = Some(inventory::drawer(
            s,
            p,
            session,
            company.id,
            width,
            panel_height,
        ));
    }
    if !active && shell.po.drawer_open(s) {
        modal_root = Some(body);
        body = col().size(width, height).absolute(0., 0.).inert();
        overlay = Some(inventory::billing::purchases::drawer(
            s,
            p,
            session,
            company.id,
            width,
            panel_height,
        ));
    }
    if !active && shell.bill.modal(shell.current.slug) {
        modal_root = Some(body);
        body = col().size(width, height).absolute(0., 0.).inert();
        overlay = Some(inventory::billing::dialog(
            s,
            p,
            session,
            company.id,
            width,
            panel_height,
        ));
    }
    let compact = width < 820.;
    let expanded = shell.expanded;
    let rail = if expanded {
        248.
    } else if compact {
        64.
    } else {
        92.
    };
    let inset = if compact { 10. } else { (rail - 44.) / 2. };
    let green = rune::oklch_mapped(0.48, 0.14, 162.);
    let mut body = glass::canvas(body, p, width, height);
    let utility = |el: El, glyph, label: &'static str| {
        pill(p, el.help(label).help_side(rune::Side::Right), glyph, 44.)
    };
    let logout = utility(
        control(p, "logout", "Sign out or switch company", |s, tx| {
            if let Page::Open(session, ..) = &mut s.page {
                session.logout();
            }
            s.go(Page::Picker, tx);
        }),
        &icons::EXIT,
        "Sign out or switch company",
    );
    let password = utility(
        control(p, "change-password", "Change password", |s, tx| {
            if let Page::Open(session, index, username) = &mut s.page {
                session.logout();
                let page = Page::ChangePassword(*index, std::mem::take(username));
                s.go(page, tx);
                // The old session is gone. Only the new form owns this animation.
                s.animate("access", tx);
            }
        }),
        &icons::KEY,
        "Change password",
    );
    body = body
        .child(logout.absolute(inset, height - 60.))
        .child(password.absolute(inset, height - 112.));
    // Keep the same element tree across a resize so the rail retains keyboard focus.
    let stacked = frame.height > 0. && width < 640.;
    let size = if stacked {
        32.
    } else if compact {
        44.
    } else {
        36.
    };
    let menu_size = if stacked { size } else { 44. };
    let toolbar_y = if stacked { frame.height + 2. } else { 16. };
    if frame.height > 0. {
        body = body.child(col().size(width, 64.).absolute(0., 0.).window_drag());
    }
    let mut right = width - if stacked { 12. } else { frame.trailing + 12. };
    let mut tool = |el: El, glyph: &'static Icon, label: &'static str| {
        right -= size + 8.;
        let ink = p.sidebar_foreground;
        let face = if glyph.name == icons::BELL.name {
            gestures::bell(s, size * 0.45, ink)
        } else if glyph.name == icons::MODE.name && s.dark.is_some() {
            gestures::theme(dark, s.progress("theme").unwrap_or(1.), size * 0.45, ink)
        } else {
            let action = if glyph.name == icons::REFRESH.name { "refresh" }
                else if glyph.name == icons::SETTINGS.name { "settings" }
                else { "" };
            gestures::draw(gesture, shell.motion.now, action, glyph, false, size * 0.45, ink)
        };
        pill_face(p, el.help(label), size)
            .child(face.absolute(size * 0.275, size * 0.275)).absolute(right, toolbar_y)
    };
    if session.shortcut(company.id, Operation::Users).is_ok() {
        body = body.child(tool(
            control(p, "staff", "Manage staff", |s, tx| s.team(true, tx)),
            &icons::PEOPLE,
            "Manage staff",
        ));
    }
    if session.shortcut(company.id, Settings).is_ok() {
        body = body.child(tool(
            control(p, "settings", "Settings", |s, tx| {
                s.navigate("/app/settings", tx);
            }),
            &icons::SETTINGS,
            "Settings",
        ));
    }
    let inbox = session.display_inbox(company.id, !active && shell.planning.open);
    let unread = inbox
        .as_ref()
        .map_or(0, |i| i.unread);
    if let Ok(data) = &inbox && !data.orders_unavailable
        && let Some((before, low)) = shell.alert_counts.replace(Some((unread, data.low_stock)))
        && !reduced && unread > before {
        shell.alert_pending.set(Some(if data.low_stock > low { "stock-arrival" } else { "arrival" }));
    }
    let mut notifications = tool(
        control(
            p,
            "notifications",
            &format!("Notifications · {unread} unread"),
            |s, tx| {
                s.shell.planning.open = true;
                s.shell.planning.tab = 0;
                tx.focus_when_shown("close-alerts", true);
            },
        ),
        &icons::BELL,
        "Notifications",
    );
    if let Some(t) = s.progress("last").filter(|_| unread == 0) {
        let k = (t * 312. / 168.).min(1.);
        let diameter = 10. * (1. - k);
        notifications = notifications.child(col().size(diameter, diameter).radius(diameter / 2.)
            .absolute(size * 0.71 - k * 5., k * 10.).fill(p.primary).inert());
    }
    if unread > 0 {
        let badge = if unread > 99 {
            "99+".to_owned()
        } else {
            unread.to_string()
        };
        notifications = notifications.child(
            caption(badge)
                .font(rune::TextStyle::new(11., 600.))
                .fill(p.primary)
                .color(p.primary_foreground)
                .radius(8.)
                .px(3.)
                .absolute(14., -5.),
        );
    }
    let refresh = tool(
        control(p, "refresh", "Refresh", Startup::refresh),
        &icons::REFRESH,
        "Refresh",
    );
    let mode = if dark {
        "Switch to light mode"
    } else {
        "Switch to dark mode"
    };
    let toggle = tool(
        control(p, "theme", mode, move |s, tx| {
            let value = if dark { "light" } else { "dark" };
            let saved = super::Store::local_root()
                .is_ok_and(|root| std::fs::write(root.join("Shoppi/theme"), value).is_ok());
            if saved {
                s.dark = Some(!dark);
                s.animate("theme", tx);
            } else {
                s.feedback("Unable to save theme.", tx);
            }
        }),
        &icons::MODE,
        mode,
    );
    let search_label = "Search pages · Ctrl+K";
    let mut search = pill(
        p,
        control(p, "open-search", search_label, |s, tx| {
            s.show_panel(Panel::Search, tx);
        })
        .help(search_label),
        &theme::SEARCH,
        size,
    );
    let start = if compact { 68. } else { rail + 12. };
    if right - start >= 360. {
        search = search
            .w((right - start - 12.).min(448.))
            .child(
                caption("Ctrl+K")
                    .font(rune::TextStyle::new(11., 500.))
                    .color(p.muted_foreground)
                    .border(1., p.border)
                    .radius(10.)
                    .px(6.)
                    .py(2.)
                    .absolute((right - start - 12.).min(448.) - 58., (size - 20.) / 2.),
            )
            .child(
                caption("Search items, pages and actions")
                    .color(p.muted_foreground)
                    .absolute(40., (size - 18.) / 2.),
            );
    }
    let menu = if expanded {
        "Collapse navigation"
    } else {
        "Expand navigation"
    };
    body = body
        .child(search.absolute(start, toolbar_y))
        .child(notifications)
        .child(refresh)
        .child(toggle)
        .child(
            pill_face(
                p,
                control(p, "menu", menu, |s, tx| {
                    s.shell.expanded ^= true;
                    s.animate("menu", tx);
                }),
                menu_size,
            )
            .child(
                gestures::draw(
                    gesture,
                    shell.motion.now,
                    "menu",
                    &icons::MENU,
                    expanded,
                    menu_size * 0.45,
                    p.sidebar_foreground,
                )
                .absolute(menu_size * 0.275, menu_size * 0.275),
            )
            .help(menu)
            .help_side(rune::Side::Right)
            .absolute(if compact { 10. } else { inset }, toolbar_y),
        );
    let page_left = if compact { 64. } else { rail };
    let max = if s.settings {
        1034.
    } else if shell.current.slug == "tally-import" {
        1058.
    } else if shell.current.slug == "dashboard" {
        1474.
    } else if matches!(
        shell.current.slug,
        "suppliers" | "customers" | "catalog" | "invoices" | "ledgers" | "purchase-orders"
    ) {
        1434.
    } else {
        1400.
    };
    let available = (width - page_left).max(1.);
    let page_width = (available - 32.).clamp(1., max);
    let progress = shell.motion.page.filter(|_| !reduced).map_or(1., |start| {
        rune::Easing::EASE_OUT.eval(((shell.motion.now - start) / 0.18) as f32)
    });
    let fixed_meta = right - start >= 760.
        && matches!(
            shell.current.slug,
            "dashboard"
                | "suppliers"
                | "daybook"
                | "invoices"
                | "customers"
                | "ledgers"
                | "catalog"
        );
    if fixed_meta {
        body = body
            .child(
                caption(format!("{}  ·  {user}", company.label))
                    .w(right - start - 490.)
                    .absolute(start + 470., 14.),
            )
            .child(
                caption(shell.updated.clone())
                    .font(theme::FIGURE)
                    .color(p.muted_foreground)
                    .absolute(start + 470., 36.),
            );
    }
    let mut page = col()
        .key("workspace")
        .absolute(page_left, 72. + 6. * (1. - progress))
        .opacity(progress)
        .size(available, (height - 72.).max(1.))
        .px((available - page_width) / 2. - if s.settings { 8. } else { 0. })
        .py(20.)
        .gap(12.)
        .scroll(ScrollSpec::default());
    let title = match shell.current.slug {
        "suppliers" => "Supplier Directory",
        "customers" => "Customers Directory & Purchase History",
        "ledgers" => "Customer Ledgers",
        "catalog" => "Product Catalog",
        _ => shell.current.label,
    };
    let heading = if shell.current.slug == "dashboard" {
        rune::TextStyle::new(30., 700.).lh(36.).tracking(-0.75)
    } else if shell.current.slug == "invoices" {
        rune::TextStyle::new(18., 600.).lh(28.)
    } else if matches!(
        shell.current.slug,
        "daybook" | "customers" | "ledgers" | "catalog"
    ) {
        rune::TextStyle::new(24., 700.).lh(32.).tracking(-0.6)
    } else if shell.current.slug == "suppliers" {
        theme::TITLE.lh(32.)
    } else {
        theme::TITLE
    };
    let account = format!(
        "Signed in to local books: {} · Account: {user}",
        company.label
    );
    let order_list = shell.current.slug == "purchase-orders" && shell.po.list_visible(s);
    if s.settings || order_list || shell.current.slug == "tally-import" {
        page = page.py(8.).gap(0.).label(account);
    } else {
        if fixed_meta {
            page = page.gap(4.);
        }
        let list_header =
            fixed_meta && matches!(shell.current.slug, "invoices" | "customers" | "ledgers");
        if !matches!(shell.current.slug, "customers" | "ledgers" | "invoices") {
            page = page.child(
                text(title)
                    .font(heading)
                    .wrap()
                    .w(page_width)
                    .px(16.)
                    .label(format!("Workspace: {}", shell.current.label)),
            );
        } else {
            let mut title_row = row().w(page_width).px(16.).center_y().gap(8.);
            if shell.current.slug == "invoices" {
                title_row =
                    title_row.child(rune::icon(&icons::RECEIPT, 24.).color(p.muted_foreground));
            }
            title_row = title_row.child(
                text(title)
                    .font(heading)
                    .wrap()
                    .w(page_width
                        - if list_header {
                            330.
                        } else if shell.current.slug == "invoices" {
                            68.
                        } else {
                            34.
                        })
                    .label(format!("Workspace: {}", shell.current.label)),
            );
            if list_header {
                title_row = title_row
                    .child(
                        caption(shell.updated.clone())
                            .w(164.)
                            .font(rune::TextStyle::new(12., 400.))
                            .color(p.muted_foreground),
                    )
                    .child(
                        control(p, "refresh-list", "Refresh", |s, tx| s.refresh_from("refresh-list", tx))
                            .center()
                            .min_h(30.)
                            .w(88.)
                            .radius(10.)
                            .hover(p.muted)
                            .child(
                                row()
                                    .gap(5.)
                                    .center_y()
                                    .child(
                                        gestures::draw(
                                            gesture, shell.motion.now, "refresh-list",
                                            &icons::REFRESH, false, 14., p.muted_foreground,
                                        ),
                                    )
                                    .child(
                                        caption("Refresh")
                                            .font(rune::TextStyle::new(12., 500.))
                                            .color(p.muted_foreground),
                                    ),
                            ),
                    );
            }
            page = page.child(title_row);
        }
        if fixed_meta {
            if shell.current.slug == "dashboard" {
                page = page
                    .child(
                        caption(format!(
                            "Welcome, {user}. Here is your live inventory status."
                        ))
                        .px(16.)
                        .font(theme::BODY.lh(20.))
                        .color(p.muted_foreground)
                        .label(account),
                    )
                    .child(
                        caption("Stock levels, alerts and recent movements")
                            .font(rune::TextStyle::new(12., 400.).lh(16.))
                            .px(16.)
                            .color(p.muted_foreground),
                    );
            } else if matches!(shell.current.slug, "customers" | "invoices") {
                let subtitle = if shell.current.slug == "customers" {
                    "Complete list of retail customers with billing history and ledger balances."
                } else {
                    "Generate Indian GST-compliant A4 invoices and deduct stock in one print."
                };
                page = page.child(
                    caption(subtitle)
                        .px(16.)
                        .font(theme::BODY.lh(20.))
                        .color(p.muted_foreground)
                        .label(account)
                        .wrap(),
                );
            } else if shell.current.slug == "daybook" {
                page = page.child(caption("Date-range voucher statement: Sales, Purchase, Payment, and Receipt entries in Tally format.")
                .px(16.).font(theme::BODY.lh(20.)).color(p.muted_foreground).label(account).wrap());
            } else {
                page = page.child(col().w_full().h(1.).label(account));
            }
        } else {
            page = page
                .child(
                    caption(format!("{}  ·  {user}", company.label))
                        .wrap()
                        .w(page_width)
                        .label(account),
                )
                .child(
                    caption(shell.updated.clone())
                        .font(theme::FIGURE)
                        .color(p.muted_foreground),
                );
        }
    }
    if let Some((message, _)) = shell.feedback {
        page = page.child(s.feedback_view(message, p));
    }
    let mut content = col().w(page_width).gap(12.).padding(16.);
    if !s.settings
        && !order_list
        && shell.current.slug != "tally-import"
        && !matches!(
            shell.current.slug,
            "dashboard"
                | "daybook"
                | "suppliers"
                | "invoices"
                | "customers"
                | "ledgers"
                | "catalog"
        )
    {
        content = content
            .fill(p.card.alpha(0.85))
            .border(1., p.border)
            .radius(16.)
            .shadow(2., 6., Color::default().alpha(0.05));
    }

    if let Some(request) = &shell.request {
        content = content.child(caption(format!("Requested: {}", request.label())).role("status"));
    }
    if !active && shell.planning.open {
        overlay = Some(planning::inbox(
            s,
            p,
            company.id,
            inbox.ok(),
            width,
            panel_height,
        ));
    }
    match shell.current.slug {
        "settings" => {
            content = super::settings::workspace(content, s, p, company, page_width - 34.)
        }
        "tally-import" => {
            content = migration::view(
                content,
                p,
                session,
                company.id,
                &shell.migration,
                page_width - 34.,
            )
        }
        "analytics" | "ai-insights" => {
            let insights = shell.current.slug == "ai-insights";
            content = planning::controls(content, s, p, insights);
            shell.plot.update_marker(page_width, s.progress("threshold").unwrap_or(1.));
            let render = || planning::view(col().w_full().gap(12.), p, session, company.id,
                &shell.planning, insights, &shell.plot, page_width);
            // Keep full movement text, keyboard targets and export rows together.
            // Reuse only after a fresh access check. Rolling age can change
            // between commits even if no writes have taken place.
            let report = if shell.request.is_none() && !s.settings
                && let Ok(stamp) = session.display_revision(company.id, Operation::Inventory)
            {
                let second = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default().as_secs();
                let version = (company.id, stamp, insights, &shell.planning,
                    page_width.to_bits(), std::ptr::from_ref(p), second);
                rune::memo("analytics-content", version, render)
            } else {
                render()
            };
            if !insights && !shell.plot.empty() {
                content = content.child(shell.plot.draw(s, p, page_width - 34.));
            }
            content = content.child(report);
        }
        "purchase-orders" => {
            content = inventory::billing::purchases::view(
                content,
                s,
                p,
                session,
                company.id,
                page_width - 34.,
            )
        }
        "daybook" => content = reports::view(content, s, p, session, company.id, page_width - 34.),
        "invoices" | "customers" | "ledgers" => {
            content =
                inventory::billing::workspace(content, s, p, session, company.id, page_width - 34.)
        }
        "suppliers" => {
            content = inventory::directory(content, s, p, session, company.id, page_width - 34.)
        }
        "catalog" => {
            content = inventory::directory(content, s, p, session, company.id, page_width - 34.);
            if let Some(Command::Item(item, _)) = &shell.request
                && let Ok(Some(history)) = session.item_classification(company.id, item)
            {
                content = content.child(caption(format!("Item classification: {history}")).wrap());
            }
            let summary = match session.available_presets(company.id) {
                Ok(names) if names.is_empty() => "No presets enabled.".to_owned(),
                Ok(names) => format!("Available presets: {}", names.join(", ")),
                Err(_) => "Unable to read presets.".to_owned(),
            };
            content = content.child(caption(summary).wrap().w(page_width - 34.));
            if let Some(Command::Item(item, _)) = &shell.request {
                let id = company.id;
                use super::onboarding::button;
                if shell.specs.key.is_some() {
                    for (index, (field, required, edit)) in shell.specs.fields.iter().enumerate() {
                        let label = if *required {
                            format!("{field} (required)")
                        } else {
                            field.clone()
                        };
                        content = content.child(caption(label.clone()).wrap()).child(
                            inventory::inventory_field(p, edit, label)
                                .w_full()
                                .key(format!("spec-{index}"))
                                .on_edit(move |s: &mut Startup| &mut s.shell.specs.fields[index].2),
                        );
                    }
                    let item = item.clone();
                    content = content
                        .child(button(
                            p,
                            "save-specs",
                            "Save specifications",
                            move |s, tx| {
                                let Page::Open(session, ..) = &s.page else {
                                    return;
                                };
                                let Some(key) = &s.shell.specs.key else {
                                    return;
                                };
                                let fields = &s.shell.specs.fields;
                                if let Some(index) =
                                    fields.iter().position(|(_, required, edit)| {
                                        *required && edit.text.trim().is_empty()
                                    })
                                {
                                    tx.focus(format!("spec-{index}"), true);
                                    s.feedback("Complete the required fields.", tx);
                                    return;
                                }
                                let values: Vec<_> = fields
                                    .iter()
                                    .map(|(name, _, edit)| (name.as_str(), edit.text.as_str()))
                                    .collect();
                                if session.save_specs(id, &item, key, &values).is_ok() {
                                    s.shell.specs = Specifications::default();
                                    s.feedback("Specifications saved.", tx);
                                } else {
                                    s.feedback("Unable to save specifications.", tx);
                                }
                            },
                        ))
                        .child(button(p, "cancel-specs", "Cancel", |s, _| {
                            s.shell.specs = Specifications::default()
                        }));
                } else if let Ok(presets) = session.enabled_custom(id) {
                    for (key, name) in presets {
                        let item = item.clone();
                        content = content.child(button(
                            p,
                            &format!("apply-{key}"),
                            &format!("Use {name}"),
                            move |s, tx| {
                                let Page::Open(session, ..) = &s.page else {
                                    return;
                                };
                                let Ok(fields) = session.spec_fields(id, &item, &key) else {
                                    s.feedback("Unable to load specifications.", tx);
                                    return;
                                };
                                tx.focus_when_shown(
                                    if fields.is_empty() {
                                        "save-specs"
                                    } else {
                                        "spec-0"
                                    },
                                    true,
                                );
                                s.shell.specs = Specifications {
                                    key: Some(key.clone()),
                                    fields: fields
                                        .into_iter()
                                        .map(|(field, required, value)| {
                                            (field, required, TextEdit::new(&value))
                                        })
                                        .collect(),
                                };
                            },
                        ));
                    }
                }
            }
        }
        "help" => content = help::center(content, s, p, page_width - 34.),
        "dashboard" => {
            content =
                inventory::dashboard::view(content, s, p, session, company.id, page_width - 34.);
            for route in ROUTES
                .iter()
                .copied()
                .filter(|r| r.group == Some(4) && allowed(*r))
            {
                content = content.child(
                    button(
                        p,
                        &format!("card-{}", route.slug),
                        route.label,
                        move |s, tx| {
                            s.navigate(&format!("/app/{}", route.slug), tx);
                        },
                    )
                    .w(w.min(page_width - 32.))
                    .hover(p.muted)
                    .press(p.border),
                );
            }
            if let Some(count) = shell.invoices {
                let summary = format!("Invoices: {count}");
                content = content.child(caption(summary.clone()).label(summary));
            } else {
                content = content.child(caption("Refresh to see the invoice count.").wrap());
            }
        }
        _ => {
            content = content.child(
                caption("This workspace is not yet available.")
                    .wrap()
                    .label("This workspace is not yet available."),
            )
        }
    }
    let mut nav = col()
        .key("navigation")
        .absolute(0., 68.)
        .size(rail, (height - 188.).max(1.))
        .scroll(ScrollSpec::default())
        .gap(8.)
        .py(6.)
        .px(if expanded { 8. } else { inset });
    if expanded {
        nav = nav
            .fill(p.sidebar)
            .radius(16.)
            .shadow(2., 6., Color::default().alpha(0.08));
    }
    // The purchasing and administration workspaces use the order clipboard,
    // as do the global search and notification panels. The sales rail uses a cart.
    let order_clipboard = matches!(
        shell.current.slug,
        "purchase-orders" | "settings" | "tally-import"
    ) || shell.planning.open
        || matches!(shell.panel, Some((Panel::Search, _)));
    let mut previous_group = None;
    for route in ROUTES
        .iter()
        .copied()
        .filter(|r| r.visible() && allowed(*r))
    {
        if let Some(group) = route.group.filter(|_| expanded) {
            let label = GROUPS[group];
            if previous_group != Some(group) {
                previous_group = Some(group);
                let verb = if shell.collapsed[group] {
                    "Expand"
                } else {
                    "Collapse"
                };
                nav = nav.child(
                    button(p, &format!("group-{group}"), label, move |s, _| {
                        s.shell.collapsed[group] ^= true;
                    })
                    .label(format!("{verb} {label}"))
                    .w(232.)
                    .py(5.)
                    .hover(p.muted)
                    .press(p.border),
                );
            }
            if shell.collapsed[group] && route.slug != shell.current.slug {
                continue;
            }
        }
        let active = route.slug == shell.current.slug;
        let fg = if active && dark {
            p.primary
        } else if active {
            Color::WHITE
        } else {
            p.sidebar_foreground
        };
        let glyph = if route.slug == "purchase-orders" && order_clipboard {
            &icons::CLIPBOARD
        } else {
            route.glyph()
        };
        let mut item = row().center().gap(10.).child(gestures::draw(
            gesture,
            shell.motion.now,
            route.slug,
            glyph,
            expanded,
            20.,
            fg,
        ));
        if expanded {
            item = item.child(caption(route.label).color(fg));
        }
        let mut link = control(
            p,
            &format!("nav-{}", route.slug),
            route.label,
            move |s, tx| {
                if compact {
                    s.shell.expanded = false;
                }
                if route.slug == "suppliers" && s.shell.current.slug == route.slug
                    && s.progress("suppliers").is_some()
                {
                    s.shell.motion.center_truck(tx.clock());
                    tx.instant();
                    return;
                }
                s.navigate(&format!("/app/{}", route.slug), tx);
            },
        )
        .help(route.label)
        .help_side(rune::Side::Right)
        .size(if expanded { 232. } else { 44. }, 44.)
        .center()
        .radius(22.)
        .shadow(1., 3., Color::default().alpha(0.08))
        .child(item);
        link = if active {
            let selected = link.label(format!("Current page: {}", route.label)).shadow(
                4.,
                12.,
                green.alpha(0.26),
            );
            if dark {
                selected
                    .fill(p.accent)
                    .border(1., p.border)
                    .hover(p.muted)
                    .press(p.sidebar_border)
            } else {
                selected
                    .fill(green)
                    .linear_gradient(
                        135_f32.to_radians(),
                        [
                            (0., rune::oklch_mapped(0.542, 0.123, 162.)),
                            (1., rune::oklch_mapped(0.451, 0.132, 162.)),
                        ],
                    )
                    .hover(rune::oklch_mapped(0.44, 0.13, 162.))
                    .press(rune::oklch_mapped(0.4, 0.12, 162.))
            }
        } else {
            link.fill(p.card)
                .border(1., p.sidebar_border.alpha(0.7))
                .hover(p.sidebar_accent)
                .press(p.sidebar_border)
        };
        nav = nav.child(link);
    }
    // Keep the navigation links next in the tab order after the menu.
    // The expanded compact rail overlays the page and must paint last.
    body = if compact && expanded {
        body.child(page.child(content)).child(nav)
    } else {
        body.child(nav).child(page.child(content))
    };
    if let Some(root) = modal_root {
        body = root.child(body);
    }
    if let Some(layer) = overlay {
        body = body.child(if frame.height > 0. && !active && closing.is_none() {
            col()
                .size(width, panel_height)
                .absolute(0., frame.height)
                .child(layer)
        } else {
            layer
        });
    }
    body
}

fn table_row<const N: usize>(
    p: &theme::Palette,
    width: f32,
    labels: [&str; N],
    values: [String; N],
    fractions: [f32; N],
    numeric: usize,
    header: bool,
) -> El {
    let wide = width >= 794.;
    let mut line = if wide { row() } else { col() };
    let invoices = N == 7 && numeric == 4;
    let catalog = N == 6 && numeric == 4 && labels[0] == "Item Name";
    let ledger = N == 4 && numeric == 1;
    let history = N == 6 && numeric == 4 && labels[0] == "Date";
    if wide && (invoices || catalog || ledger || history || numeric == 3) {
        line = line.center_y();
    }
    let vpad = if ledger || catalog { 8. } else { 12. };
    line = line.w(width).px(12.).py(vpad).gap(8.);
    if header {
        line = line.fill(p.muted.alpha(0.5));
    }
    for (n, value) in values.into_iter().enumerate() {
        let value = if wide || header {
            value
        } else {
            format!("{}   {value}", labels[n])
        };
        let cell_width = (width - 24. - 8. * (N - 1) as f32) * fractions[n];
        if wide && !header && (invoices || catalog || ledger) && value.contains('\n') {
            let (top, second) = value.split_once('\n').unwrap();
            let right = n >= numeric;
            let mut header_font =
                rune::TextStyle::new(14., if ledger { 500. } else { 600. }).lh(20.);
            if right {
                header_font = header_font.mono();
            }
            let align = if right {
                rune::Align::End
            } else {
                rune::Align::Start
            };
            let mut detail = rune::TextStyle::new(11., 400.).lh(15.);
            if invoices || catalog && n == 0 {
                detail = detail.mono();
            }
            line = line.child(
                col()
                    .w(cell_width)
                    .gap(2.)
                    .child(
                        caption(top.to_owned())
                            .font(header_font)
                            .w(cell_width)
                            .align(align)
                            .wrap(),
                    )
                    .child(
                        caption(second.to_owned())
                            .font(detail)
                            .color(p.muted_foreground)
                            .w(cell_width)
                            .align(align)
                            .wrap(),
                    ),
            );
            continue;
        }
        let mut cell = if header && (matches!(numeric, 1 | 7) || catalog || history) {
            caption(value)
                .font(rune::TextStyle::new(14., 500.).lh(20.))
                .color(p.muted_foreground)
        } else if header {
            caption(value.to_uppercase())
                .font(rune::TextStyle::new(12., 600.).lh(16.))
                .color(p.muted_foreground)
        } else if invoices && n == 0 {
            caption(value)
                .font(rune::TextStyle::new(13., 600.).mono())
                .color(p.primary)
        } else if invoices && n == 1
            || catalog && matches!(n, 1 | 5)
            || history && matches!(n, 0 | 2)
        {
            caption(value)
                .font(rune::TextStyle::new(12., 400.).mono())
                .color(p.muted_foreground)
        } else if catalog && n == 3 {
            let ink = if value.contains("Out of stock") || value.contains("Negative") {
                p.destructive
            } else if value.contains("In stock") {
                p.primary
            } else {
                p.foreground
            };
            caption(value)
                .font(rune::TextStyle::new(12., 500.))
                .color(ink)
        } else if numeric == 1 && n == 0 {
            caption(value).font(rune::TextStyle::new(14., 500.).lh(18.))
        } else if numeric == 3 && n == 3 {
            caption(value)
                .font(rune::TextStyle::new(12., 500.).mono())
                .radius(12.)
                .px(8.)
                .py(2.)
                .border(1., p.border)
        } else if numeric == 3 && n == 0 {
            caption(value).font(rune::TextStyle::new(14., 600.).lh(20.))
        } else if numeric == 3 && matches!(n, 1 | 2) {
            caption(value)
                .font(rune::TextStyle::new(12., 400.).lh(16.))
                .color(p.muted_foreground)
        } else if numeric == 5 && n == 2 {
            caption(value).font(rune::TextStyle::new(12., 600.).lh(16.).mono())
        } else if numeric == 5 && n == 4 {
            caption(value)
                .font(rune::TextStyle::new(12., 400.).lh(16.))
                .color(p.muted_foreground)
        } else if numeric == 5 && n == 0 {
            caption(value)
                .font(rune::TextStyle::new(12., 400.).mono())
                .color(p.muted_foreground)
        } else if numeric == 5 && n == 1 {
            let mut badge = caption(value)
                .font(rune::TextStyle::new(12., 500.).mono())
                .radius(12.)
                .px(8.)
                .py(2.)
                .border(1., p.primary.alpha(0.3))
                .fill(p.primary.alpha(0.08))
                .color(p.primary);
            if wide {
                badge = badge.w(78_f32.min((width - 24. - 8. * (N - 1) as f32) * fractions[n]));
            }
            line = line.child(
                col()
                    .w(if wide {
                        (width - 24. - 8. * (N - 1) as f32) * fractions[n]
                    } else {
                        width - 24.
                    })
                    .child(badge.wrap()),
            );
            continue;
        } else if numeric == 7 && matches!(n, 1..=3) {
            caption(value).font(theme::FIGURE).color(p.muted_foreground)
        } else if (numeric == 7 && n == 0) || (numeric == 5 && n == 3) {
            caption(value).font(rune::TextStyle::new(14., 500.).lh(20.))
        } else {
            caption(value).font(theme::BODY.lh(20.))
        }
        .wrap();
        if wide {
            cell = cell.w((width - 24. - 8. * (N - 1) as f32) * fractions[n]);
            if n >= numeric {
                cell = cell.align(rune::Align::End);
                if !header {
                    let small = ledger
                        || history
                        || (numeric == 3 && n != 4)
                        || (catalog && n == 5)
                        || (invoices && n != 6);
                    let bold = (numeric == 3 && n == 4) || (invoices && n == 6);
                    cell = cell.font(
                        rune::TextStyle::new(
                            if small { 12. } else { 14. },
                            if bold { 600. } else { 500. },
                        )
                        .lh(20.)
                        .mono(),
                    );
                }
            }
        }
        line = line.child(cell);
    }
    line
}

fn shortcuts(p: &theme::Palette, width: f32, height: f32) -> El {
    let line = |label: &str, keys: &str| {
        row()
            .center_y()
            .child(caption(label).w(width - 100.).wrap())
            .child(
                caption(keys)
                    .label(keys.to_owned())
                    .px(8.)
                    .py(2.)
                    .fill(p.muted)
                    .radius(5.)
                    .border(1., p.border),
            )
    };
    let heading = |title: &str| caption(title).color(p.muted_foreground).py(4.);
    let mut list = col()
        .w(width)
        .h((height - 160.).clamp(80., 470.))
        .scroll(ScrollSpec::default())
        .gap(5.)
        .child(heading("General"))
        .child(line("Command palette", "Ctrl+K"))
        .child(line("Show this help", "?"))
        .child(
            caption("Tab: move focus · Enter: open · Esc: close")
                .w(width - 12.)
                .wrap(),
        )
        .child(heading("Navigation"));
    for &(key, slug) in GO {
        if let Some(route) = ROUTES.iter().find(|r| r.slug == slug) {
            list = list.child(line(
                route.label,
                &format!("G {}", key.to_ascii_uppercase()),
            ));
        }
    }
    list = list.child(heading("Create"));
    for action in ACTIONS {
        if let Some(key) = action.key {
            list = list.child(line(
                action.label,
                &format!("N {}", key.to_ascii_uppercase()),
            ));
        }
    }
    col()
        .gap(8.)
        .child(text("Keyboard shortcuts").font(theme::TITLE))
        .child(list)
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
    store
        .unlock(owner)?
        .manage(id, StaffChange::Create(clerk, Role::Inventor))?;
    for login in [owner, clerk] {
        let mut session = store.unlock(login)?;
        let page = |input| resolve(&session, id, input).map(|r| r.label);
        for action in ACTIONS {
            let rows = commands(&session, id, action.label);
            assert_eq!(rows.first().map(Command::label), Some(action.label));
            assert!(commands(&session, id.wrapping_add(1), action.label).is_empty());
        }
        // The palette links to dashboard activity without exposing a standalone route.
        let movements = commands(&session, id, "Movements");
        assert!(matches!(
            movements.as_slice(),
            [Command::Page(route)] if route.slug == "movements" && route.allowed(&session, id)
        ));
        assert!(commands(&session, id.wrapping_add(1), "Movements").is_empty());
        assert_eq!(
            commands(&session, id, "Settings").is_empty(),
            login == clerk
        );
        assert_eq!(page("/app"), Some("Dashboard"));
        assert_eq!(page("/app/parties"), Some("Customers"));
        assert_eq!(page("help"), Some("Help & Shortcuts"));
        assert_eq!(page("/app/help"), Some("Help & Shortcuts"));
        assert!(resolve(&session, id.wrapping_add(1), "/app/help").is_none());
        for input in ["analytics", "AI Insights", "/app/movements", "/app/unknown"] {
            assert_eq!(page(input), None, "{input}");
        }
        for input in [
            "Settings",
            "Tally",
            "/app/settings",
            "/app/tally-import",
            "/app/analytics",
            "/app/ai-insights",
        ] {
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

#[test]
fn line_confirmation_survives_focus_and_restarts_without_a_stale_discount() {
    for rate in 1..=4 {
        let mut motion = Motion { rate, ..Motion::default() };
        motion.advance(0.);
        motion.request(Effect::Line { discounted: true });
        motion.advance(0.120 / f64::from(rate));
        motion.request(Effect::Focus(true));
        assert_eq!(motion.progress("discount"), Some(0.5));
        assert_eq!(motion.progress("line"), Some(1. / 3.));
        motion.request(Effect::Line { discounted: false });
        assert_eq!(motion.progress("discount"), None);
        assert_eq!(motion.progress("line"), Some(0.));
        motion.advance(0.481 / f64::from(rate));
        motion.request(Effect::Focus(true));
        assert_eq!(motion.progress("line"), None);
        assert_eq!(motion.progress("focus"), Some(0.));
        motion.request(Effect::Focus(false));
        assert!(!motion.active());
    }
}

#[test]
fn scrolling_and_record_changes_have_distinct_lifetimes() {
    let mut motion = Motion::default();
    motion.advance(0.);
    motion.request("statement");
    motion.request("delivery");
    motion.advance(0.135);
    motion.cancel("statement");
    assert_eq!(motion.progress("statement"), None);
    assert_eq!(motion.progress("delivery"), Some(0.25));
    motion.request("paper");
    motion.cancel("statement");
    assert_eq!(motion.progress("paper"), Some(0.));
    motion.start_gesture("saved");
    motion.leave_record();
    motion.request("fresh");
    for old in ["saved", "paper", "delivery"] {
        assert_eq!(motion.progress(old), None);
    }
    assert_eq!(motion.progress("fresh"), Some(0.));
}

#[test]
fn query_changes_and_navigation_retire_old_feedback() {
    let mut motion = Motion::default();
    motion.start_gesture("curious");
    motion.request("chip");
    motion.request("arrival");
    motion.query_changed();
    assert_eq!(motion.progress("curious"), None);
    assert_eq!(motion.progress("chip"), None);
    assert_eq!(motion.progress("arrival"), Some(0.));
    motion.request("unchip");
    motion.panel(None, 1., 2);
    assert_eq!(motion.progress("arrival"), None);
    assert_eq!(motion.progress("unchip"), None);
}

#[test]
fn last_dismissal_and_period_priority_preserve_unrelated_feedback() {
    let mut motion = Motion::default();
    motion.advance(0.);
    motion.request(Effect::Alert { dismissed: true, last: true, read: false });
    motion.advance(0.108);
    assert_eq!(motion.progress("dismiss"), Some(0.5));
    assert!(motion.progress("last").unwrap() > 0.);
    motion.request("period");
    motion.advance(0.198);
    motion.request("plot");
    assert_eq!(motion.progress("plot"), None);
    assert_eq!(motion.progress("period"), Some(0.25));
    assert!(motion.progress("dismiss").is_some());
}

#[test]
fn suppression_discards_in_flight_feedback_at_every_rate() {
    for rate in 1..=4 {
        let mut motion = Motion { rate, ..Motion::default() };
        motion.advance(0.);
        motion.request(Effect::Line { discounted: true });
        motion.advance(0.060 / f64::from(rate));
        motion.rate = 5 - rate;
        assert_eq!(motion.progress("discount"), Some(0.25));
        motion.advance(0.060 / f64::from(rate) + 0.060 / f64::from(5 - rate));
        assert_eq!(motion.progress("discount"), Some(0.5));
        motion.reset();
        motion.advance(1.);
        motion.request(Effect::Focus(true));
        assert_eq!(motion.progress("discount"), None);
        assert_eq!(motion.progress("line"), None);
        assert_eq!(motion.progress("focus"), Some(0.));
    }
}

#[cfg(test)]
fn delivery_in_progress() -> (Startup, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!("rate-{:x?}", crate::store::uuid().unwrap()));
    let mut s = Startup::launch(Ok(vec![]));
    s.animations = true;
    s.speed = super::speed::Preference::from_path(Some(path.clone()));
    s.shell.motion.advance(0.);
    s.shell.motion.request("delivery");
    (s, path)
}

#[test]
fn delivery_changes_rate_without_jumping() {
    use super::speed::{Action::*, Outcome::*, edit};
    let (mut s, path) = delivery_in_progress();
    edit(&mut s, Activate, 0.);
    edit(&mut s, Last, 0.090);
    edit(&mut s, Slower, 0.180);
    assert_eq!(edit(&mut s, Commit, 0.270), Saved);
    assert_eq!(s.progress("delivery"), Some(0.5));
    s.shell.motion.advance(0.360);
    assert_eq!(s.progress("delivery"), Some(1.));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn failed_and_cancelled_edits_do_not_retime_active_feedback() {
    use super::speed::{Action::*, Outcome::*, Preference, edit};
    let (mut s, _) = delivery_in_progress();
    s.speed = Preference::from_path(None);
    edit(&mut s, Activate, 0.);
    edit(&mut s, Last, 0.030);
    assert_eq!(edit(&mut s, Escape, 0.060), Closed);
    edit(&mut s, Activate, 0.090);
    edit(&mut s, StartDrag(3), 0.120);
    assert_eq!(edit(&mut s, Release(4), 0.135), Failed);
    s.shell.motion.advance(0.270);
    assert_eq!(s.progress("delivery"), Some(0.5));
}

#[test]
fn saving_while_suppressed_resumes_at_the_new_rate_without_stale_feedback() {
    use super::speed::{Action::*, Outcome::*, edit};
    let (mut s, path) = delivery_in_progress();
    s.system_still.set(true);
    edit(&mut s, Activate, 0.);
    edit(&mut s, Last, 0.030);
    assert_eq!(edit(&mut s, Commit, 0.060), Saved);
    assert_eq!(s.progress("delivery"), None);
    s.system_still.set(false);
    assert_eq!(s.progress("delivery"), None);
    s.shell.motion.advance(1.);
    s.shell.motion.request(Effect::Focus(true));
    s.shell.motion.advance(1.015);
    assert_eq!(s.progress("focus"), Some(0.5));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn timed_visuals_preserve_pose_when_speed_changes() {
    let mut motion = Motion::default();
    motion.advance(10.);
    motion.start_gesture("suppliers");
    motion.advance(10.210);
    motion.rate = 3;
    assert!((motion.progress("suppliers").unwrap() - 0.5).abs() < 0.00001);
    motion.advance(10.280);
    assert!((motion.progress("suppliers").unwrap() - 1.).abs() < 0.00001);
}

#[test]
fn visual_durations_scale_once_at_all_four_speeds() {
    for rate in 1..=4 {
        for (name, ms) in [
            ("category", 204.), ("statement", 360.), ("check", 156.), ("uncheck", 132.),
            ("dropdown", 216.), ("collapse", 156.), ("focus", 120.), ("invalid", 288.),
            ("sort", 180.), ("chip", 204.), ("unchip", 180.), ("curious", 432.),
            ("export", 336.), ("import", 456.), ("answer", 240.),
            ("hide-answer", 180.), ("tour-finished", 420.),
            ("demo", 336.), ("cards", 408.), ("plot", 480.), ("period", 360.),
            ("point", 144.), ("switch", 180.), ("arrival", 480.), ("last", 312.),
            ("dismiss", 216.), ("read", 168.), ("scan", 228.), ("reject", 144.),
            ("line", 360.), ("remove", 216.), ("discount", 240.), ("buyer", 300.),
            ("method", 204.), ("paid", 288.), ("paper", 336.), ("fold", 168.), ("fresh", 264.),
            ("shelf", 420.), ("product", 336.), ("restock", 384.), ("reduce", 300.),
            ("empty", 360.), ("restore", 420.), ("adjust", 300.), ("serial", 216.),
            ("label", 336.), ("threshold", 288.), ("created", 336.), ("supplier", 228.),
            ("expected", 276.), ("delivery", 540.), ("cancelled", 240.), ("entry", 264.),
            ("collection", 360.), ("balance", 264.), ("settled", 300.), ("suppliers", 420.),
        ] {
            let mut motion = Motion { rate, ..Motion::default() };
            motion.advance(0.);
            match name {
                "curious" | "suppliers" => motion.start_gesture(name),
                "line" | "discount" => { motion.request(Effect::Line { discounted: true }); }
                "scan" => { motion.request(Effect::Scan { added: true }); }
                "focus" => { motion.request(Effect::Focus(true)); }
                "collection" | "settled" | "balance" => {
                    motion.request(Effect::Collection { remaining: if name == "balance" { 1 } else { 0 } });
                }
                "dismiss" | "last" | "read" => {
                    motion.request(Effect::Alert {
                        dismissed: name != "read", last: name == "last", read: name == "read",
                    });
                }
                _ => { motion.request(name); }
            }
            let duration = ms / 1000. / f64::from(rate);
            motion.advance(duration / 2.);
            assert!((motion.progress(name).unwrap() - 0.5).abs() < 0.00001, "{name}");
            motion.advance(duration + 0.000001);
            assert_eq!(motion.progress(name), Some(1.), "{name}");
            motion.retire_effects();
            assert_eq!(motion.progress(name), None, "{name}");
        }
    }
}
