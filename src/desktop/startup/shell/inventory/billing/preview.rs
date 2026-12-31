use super::{
    paper::{Document, Paper, Surface},
    *,
};
use crate::{
    desktop::startup::output,
    store::{Operation, Store},
};
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub(super) enum Source {
    Order(String),
    Reference(String),
    Invoice(String),
    Receipt(String, String),
    Statement(String),
    AfterPayment(String),
    SavedPayment(String, String),
    Daybook,
}

impl Source {
    fn html(&self, s: &Startup, paper: Paper, reviewed: &Document) -> Option<String> {
        if let (Self::Invoice(key), Paper::A4) = (self, paper) {
            let Page::Open(session, i, ..) = &s.page else {
                return None;
            };
            let company = &s.companies[*i];
            session.shortcut(company.id, Operation::Export).ok()?;
            let mut sale = session.invoice(company.id, key).ok()?;
            if sale.seller.is_empty() {
                sale.seller.clone_from(&company.label);
            }
            let bank = session.invoice_bank(company.id).ok()?;
            return Some(documents::a4(&sale, &bank));
        }
        Some(reviewed.html(paper))
    }

    fn surface(&self) -> Surface {
        match self {
            Self::Order(_) => Surface::Order,
            Self::Reference(_) => Surface::Receipt,
            Self::Invoice(_) => Surface::Invoice,
            Self::SavedPayment(..) | Self::Receipt(..) => Surface::Receipt,
            Self::AfterPayment(_) | Self::Statement(_) => Surface::Statement,
            Self::Daybook => Surface::Daybook,
        }
    }
    fn focus(&self) -> String {
        match self {
            Self::Order(_) => "preview-order".into(),
            Self::Reference(key) => format!("reference-{key}"),
            Self::Invoice(_) => "preview-invoice".into(),
            Self::SavedPayment(..) | Self::AfterPayment(_) => "close-payment".into(),
            Self::Receipt(_, key) => format!("receipt-{key}"),
            Self::Statement(key) => format!("statement-{key}"),
            Self::Daybook => "preview-day".into(),
        }
    }
    fn document(&self, s: &Startup, paper: Paper) -> Option<Document> {
        let Page::Open(session, i, ..) = &s.page else {
            return None;
        };
        let id = s.companies[*i].id;
        session.shortcut(id, Operation::Export).ok()?;
        let mut doc = match self {
            Self::Order(key) => documents::order(&session.order(id, key).ok()?),
            Self::Reference(key) => {
                documents::receipt(&session.reference(id, key).ok()?)
            }
            Self::Invoice(key) => documents::invoice(&session.invoice(id, key).ok()?, paper.roll()),
            Self::SavedPayment(buyer, key) | Self::Receipt(buyer, key) => {
                documents::receipt(&session.receipt_document(id, buyer, key).ok()?)
            }
            Self::AfterPayment(key) | Self::Statement(key) => {
                let customer = session.statement_customer(id, key).ok()?;
                documents::statement(&customer, &session.ledger(id, key).ok()?)
            }
            Self::Daybook => documents::daybook(&s.shell.day.load(session, id, true)?),
        };
        if !matches!(self, Self::Invoice(_)) || doc.header.first().is_none_or(String::is_empty) {
            doc.header.insert(0, s.companies[*i].label.clone());
        }
        Some(doc)
    }
}

fn directory() -> Option<PathBuf> {
    Some(Store::local_root().ok()?.join("Shoppi/paper"))
}

use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use std::thread::JoinHandle;

enum Destination {
    File(PathBuf),
    Roll(PathBuf, String, Paper),
}

const UNCONFIRMED: &str = "Print unconfirmed. Check queue and width. Select a printer or retry only if missing.";
const RENDER_ERROR: &str = "Cannot render PDF. Check Chrome, Chromium or Edge and retry.";

impl Destination {
    fn deliver(self, bytes: &[u8]) -> &'static str {
        match self {
            Self::File(path) => {
                if output::save_bytes(&path, bytes).is_ok() {
                    "PDF saved."
                } else {
                    "Cannot save. Choose a new writable .pdf path outside Shoppi."
                }
            }
            Self::Roll(root, queue, paper) => {
                if thermal::send_pdf(&root, &queue, paper, bytes, thermal::spool).is_ok() {
                    "Submitted. Check the selected queue before any retry."
                } else {
                    UNCONFIRMED
                }
            }
        }
    }
}

// The preview owns its completion channel. Closing or replacing it cancels
// rendering and drops stale results. A submitted job is never retried.
struct CancelRender(Arc<AtomicBool>);

impl Drop for CancelRender {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

struct Render {
    _cancel: CancelRender,
    worker: JoinHandle<std::io::Result<Vec<u8>>>,
}

enum Delivery {
    Rendering(Render, Destination),
    Submitted(JoinHandle<&'static str>),
}

impl Delivery {
    fn start(html: String, target: Destination) -> std::io::Result<Self> {
        let cancelled = Arc::new(AtomicBool::new(false));
        let flag = cancelled.clone();
        let worker = std::thread::Builder::new().spawn(move || {
            paper::render_pdf(&html, || flag.load(Ordering::Acquire))
        })?;
        Ok(Self::Rendering(Render { _cancel: CancelRender(cancelled), worker }, target))
    }

    fn ready(&self) -> bool {
        match self {
            Self::Rendering(render, _) => render.worker.is_finished(),
            Self::Submitted(worker) => worker.is_finished(),
        }
    }
}

#[test]
fn closing_a_pending_preview_cancels_before_submission() {
    let flag = Arc::new(AtomicBool::new(false));
    let (resume, wait) = std::sync::mpsc::channel();
    let (done, finished) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        wait.recv().unwrap();
        done.send(()).unwrap();
        Ok(Vec::new())
    });
    let pending = Delivery::Rendering(
        Render { _cancel: CancelRender(flag.clone()), worker },
        Destination::File(PathBuf::new()),
    );
    assert!(!pending.ready());
    drop(pending);
    assert!(flag.load(Ordering::Acquire));
    resume.send(()).unwrap();
    finished.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    assert!(paper::render_pdf("", || true).is_err());
}

type Revision = (u64, i64, String);

fn revision(s: &Startup) -> Option<Revision> {
    let Page::Open(session, i, ..) = &s.page else { return None };
    session.display_revision(s.companies[*i].id, Operation::Export).ok()
}

struct Reviewed {
    stamp: std::cell::RefCell<Revision>,
    doc: Document,
}

pub(super) struct Preview {
    pub(super) paid: bool,
    hover: bool,
    focus: bool,
    fold_from: f32,
    activated: bool,
    reviewed: std::cell::OnceCell<Reviewed>,
    delivery: Option<Delivery>,
    source: Source,
    paper: Paper,
    settings: bool,
    formats: bool,
    exporting: bool,
}

pub(super) fn open(p: &theme::Palette, source: Source, label: &str) -> El {
    button(p, &source.focus(), label, move |s, tx| {
        s.preview_document(source.clone(), tx)
    })
}

impl Startup {
    pub(super) fn preview_document(&mut self, source: Source, tx: &mut Tx) {
        let Some(dir) = directory() else {
            return self.feedback("Local preferences unavailable.", tx);
        };
        let paper = source.surface().read(&dir);
        self.shell.motion.effects = Default::default();
        if source.surface() == Surface::Statement {
            self.shell.statement_height = 0.;
            self.effect(0, "statement", tx);
        }
        if source.surface() == Surface::Invoice {
            self.shell.motion.page = None;
            self.effect(0, "paper", tx);
        }
        self.shell.bill.preview = Some(Preview {
            paid: false,
            hover: false,
            focus: false,
            fold_from: 0.,
            activated: false,
            source,
            reviewed: Default::default(),
            delivery: None,
            paper,
            settings: false,
            formats: false,
            exporting: false,
        });
        self.shell.bill.queue =
            TextEdit::new(&thermal::read(&dir).map(|v| v.0).unwrap_or_default());
        self.shell.bill.path = TextEdit::new("");
        tx.scroll_to(
            if matches!(self.shell.current.slug, "ledgers" | "customers") || self.shell.bill.receipt
            {
                "billing-body"
            } else {
                "workspace"
            },
            0.,
            0.,
        );
        tx.focus_when_shown("close-preview", true);
    }
    pub(super) fn close_preview(&mut self, tx: &mut Tx) {
        if let Some(preview) = self.shell.bill.preview.take() {
            self.shell.motion.gesture = None;
            self.shell.motion.effects = Default::default();
            self.shell.bill.path = TextEdit::new("");
            tx.focus_when_shown(preview.source.focus(), true);
            tx.scroll_center(preview.source.focus());
        }
    }
    pub(in crate::desktop::startup::shell) fn poll_delivery(&mut self, tx: &mut Tx) -> bool {
        let Some(preview) = self.shell.bill.preview.as_mut() else { return false };
        let Some(job) = &preview.delivery else { return false };
        if !job.ready() {
            tx.wake_at(tx.clock() + 0.05);
            return false;
        }
        let message = match preview.delivery.take().expect("ready job") {
            Delivery::Rendering(render, target) => {
                let authorized = matches!(&self.page, Page::Open(session, i, ..)
                    if preview.reviewed.get().is_some_and(|review|
                        session.display_revision(self.companies[*i].id, Operation::Export).as_ref().ok()
                            == Some(&*review.stamp.borrow())));
                if !authorized {
                    "Document unavailable. Check access."
                } else if let Ok(Ok(bytes)) = render.worker.join() {
                    match std::thread::Builder::new().spawn(move || target.deliver(&bytes)) {
                        Ok(worker) => {
                            preview.delivery = Some(Delivery::Submitted(worker));
                            tx.wake_at(tx.clock() + 0.05);
                            return false;
                        }
                        Err(_) => "Cannot start document output.",
                    }
                } else {
                    RENDER_ERROR
                }
            }
            Delivery::Submitted(worker) => worker.join().unwrap_or(UNCONFIRMED),
        };
        if message == "PDF saved." { self.exported(message, tx); }
        else { self.feedback(message, tx); }
        true
    }

    fn deliver_document(&mut self, tx: &mut Tx, action: Action) {
        let Some(preview) = &self.shell.bill.preview else {
            return;
        };
        if preview.delivery.is_some() {
            return self.feedback("Document output in progress.", tx);
        }
        let Some(doc) = preview.review(self) else {
            return self.feedback("Document changed or unavailable. Reopen to review.", tx);
        };
        let path = Path::new(self.shell.bill.path.text.trim());
        if let Action::Csv = action {
            let Page::Open(session, i, ..) = &self.page else {
                return;
            };
            let company = &self.companies[*i];
            let saved = matches!(preview.source, Source::Daybook)
                && path.extension().is_some_and(|x| x == "csv")
                && self.shell.day.load(session, company.id, true).is_some_and(|book| {
                    // Compare the exact authorized rows we will encode. The
                    // ledger read itself can advance SQLite's change counter.
                    let mut candidate = documents::daybook(&book);
                    candidate.header.insert(0, company.label.clone());
                    candidate == *doc && book.csv().is_ok_and(|bytes| {
                        session.shortcut(company.id, Operation::Export).is_ok()
                            && output::save_bytes(path, &bytes).is_ok()
                    })
                });
            if saved { return self.exported("Daybook CSV saved.", tx); }
            return self.feedback("Cannot export. Enter a new absolute .csv path outside Shoppi.", tx);
        }
        let Some(html) = preview.source.html(self, preview.paper, doc).filter(|_| preview.review(self).is_some()) else {
            return self.feedback("Document unavailable. Check access.", tx);
        };
        let target = match action {
            Action::Direct => {
                let Some(root) = directory() else { return self.feedback(UNCONFIRMED, tx) };
                if !matches!(preview.source, Source::Invoice(_)) {
                    return self.feedback(UNCONFIRMED, tx);
                }
                Destination::Roll(root, self.shell.bill.queue.text.trim().to_owned(), preview.paper)
            }
            Action::Print => {
                let invoice = matches!(preview.source, Source::Invoice(_));
                self.shell.motion.gesture = None;
                let message = match paper::print(&html) {
                    Ok(()) => {
                        if invoice {
                            self.animate("print", tx);
                        }
                        "Print dialog requested. Check printer status before retrying."
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => "Print cancelled.",
                    Err(_) => "Cannot open print dialog. Check Chrome, Chromium or Edge and retry.",
                };
                return self.feedback(message, tx);
            }
            _ if path.extension().is_none_or(|x| x != "pdf") || !path.is_absolute() => {
                return self.feedback("Enter a new absolute .pdf path outside Shoppi.", tx);
            }
            _ => Destination::File(path.to_owned()),
        };
        match Delivery::start(html, target) {
            Ok(job) => {
                self.shell.bill.preview.as_mut().unwrap().delivery = Some(job);
                tx.wake_at(tx.clock() + 0.05);
                self.feedback("Document output in progress.", tx);
            }
            Err(_) => self.feedback(RENDER_ERROR, tx),
        }
    }
}

enum Action {
    Direct,
    Print,
    Pdf,
    Csv,
}

fn choices(mut el: El, p: &theme::Palette, surface: Surface, current: Paper) -> El {
    for paper in Paper::ALL {
        let name = paper.name();
        let key = format!("{}-{name}", surface.name());
        let label = if paper == current {
            format!("{name} · selected")
        } else {
            name.into()
        };
        el = el.child(button(p, &key.clone(), &label, move |s, tx| {
            if !directory().is_some_and(|d| surface.save(&d, paper).is_ok()) {
                return s.feedback("Cannot save paper size.", tx);
            }
            if let Some(preview) = &mut s.shell.bill.preview
                && preview.source.surface() == surface
            {
                if preview.paper != paper {
                    preview.reviewed.take();
                    preview.paper = paper;
                }
                if surface == Surface::Statement {
                    preview.formats = false;
                    tx.focus_when_shown("statement-size", true);
                    return;
                }
            }
            tx.focus_when_shown(key.clone(), true);
        }));
    }
    el
}

impl Preview {
    fn corner(&self, t: f32) -> f32 {
        if self.activated { return 0.; }
        let end = if self.hover || self.focus { 1. } else { 0. };
        self.fold_from + (end - self.fold_from) * t * t * (3. - 2. * t)
    }

    fn fold(s: &mut Startup, pointer: bool, active: bool, tx: &mut Tx) {
        let t = s.progress("fold").unwrap_or(1.);
        let Some(view) = &mut s.shell.bill.preview else { return };
        let before = view.hover || view.focus;
        let from = view.corner(t);
        if pointer { view.hover = active; } else { view.focus = active; }
        if before != (view.hover || view.focus) {
            view.fold_from = from;
            view.activated = false;
            if s.progress("print").is_none() { s.effect(0, "fold", tx); }
        }
    }

    // A changed book must be reviewed explicitly. Never substitute a new
    // document during scrolling or between the preview and delivery.
    fn review(&self, s: &Startup) -> Option<&Document> {
        let current = revision(s)?;
        if let Some(review) = self.reviewed.get() {
            let stamp = review.stamp.borrow();
            if *stamp == current {
                return Some(&review.doc);
            }
            // A4 invoices include bank details outside the on-screen table.
            // A changed invoice revision therefore requires a new review.
            if matches!(self.source, Source::Invoice(_)) {
                return None;
            }
        }
        // The ledger read runs in its own transaction. Temporary schema
        // initialization and rollback can advance SQLite's change indicators.
        // Capture the version after that read. If it moved during the read,
        // require the exact same document from a second authorized read.
        let doc = self.source.document(s, self.paper)?;
        let mut after = revision(s)?;
        if after != current {
            if self.source.document(s, self.paper)? != doc { return None; }
            after = revision(s)?;
        }
        if let Some(review) = self.reviewed.get() {
            // Another local read may have initialized the same temporary
            // schema. Keep the original only if every displayed field agrees.
            if doc != review.doc { return None; }
            *review.stamp.borrow_mut() = after;
            return Some(&review.doc);
        }
        self.reviewed.set(Reviewed { stamp: after.into(), doc }).ok()?;
        self.reviewed.get().map(|review| &review.doc)
    }

    pub(super) fn statement(&self) -> bool {
        self.source.surface() == Surface::Statement && !self.settings
    }
    fn statement_view(
        &self,
        mut el: El,
        s: &Startup,
        p: &theme::Palette,
        width: f32,
        doc: &Document,
    ) -> El {
        use super::super::super::{control, icons};
        use rune::{Align, TextStyle as Font, col, row};
        let wide = width >= 680.;
        let buyer = doc.header.get(1).cloned().unwrap_or_default();
        let close = control(p, "close-preview", "Close preview", Startup::close_preview)
            .size(24., 24.)
            .center()
            .radius(8.)
            .hover(p.muted)
            .child(rune::icon(&icons::CROSS, 16.).color(p.muted_foreground));
        let title = col()
            .w(if wide { width - 416. } else { width - 30. })
            .gap(2.)
            .child(caption("Statement of Account").font(Font::new(16., 700.).lh(22.)))
            .child(
                caption(buyer.split(" · ").next().unwrap_or("").to_owned())
                    .font(Font::new(12., 400.))
                    .color(p.muted_foreground)
                    .wrap(),
            );
        let mut bar = if wide {
            row().center_y().gap(8.).child(title)
        } else {
            el = el.child(title);
            row().center_y().gap(6.)
        };
        let pdf = if wide { "↓  Download PDF" } else { "PDF" };
        bar = bar
            .child(
                button(
                    p,
                    "statement-size",
                    &format!("{}  ⌄", self.paper.name()),
                    |s, _| {
                        if let Some(v) = &mut s.shell.bill.preview {
                            v.formats ^= true
                        }
                    },
                )
                .w(if wide { 86. } else { 84. })
                .px(6.)
                .radius(12.),
            )
            .child(
                button(p, "print-document", "Print", |s, tx| {
                    s.deliver_document(tx, Action::Print)
                })
                .w(if wide { 86. } else { 68. })
                .px(6.)
                .radius(12.),
            )
            .child(
                button(p, "save", pdf, |s, tx| {
                    if let Some(v) = &mut s.shell.bill.preview {
                        v.exporting ^= true;
                        if v.exporting {
                            tx.focus_when_shown("export-path", true);
                        }
                    }
                })
                .key("pdf-options")
                .w(if wide { 180. } else { 68. })
                .radius(12.),
            )
            .child(close);
        el = el.child(bar).child(col().h(1.).w_full().fill(p.border));
        if self.formats {
            el = choices(el, p, Surface::Statement, self.paper);
        }
        if self.exporting {
            el = el
                .child(
                    inventory_field(p, &s.shell.bill.path, "Export file path".into())
                        .key("export-path")
                        .w_full()
                        .placeholder("New PDF file · absolute path", p.muted_foreground)
                        .on_edit(|s: &mut Startup| &mut s.shell.bill.path),
                )
                .child(button(p, "save-pdf", "Save PDF", |s, tx| {
                    s.deliver_document(tx, Action::Pdf)
                }));
        }
        let paper = width.min(match self.paper {
            Paper::A4 => 850.,
            Paper::A5 => 605.,
            Paper::Narrow => 248.,
            Paper::Wide => 360.,
        });
        let pad = if paper >= 580. { 32. } else { 12. };
        let inner = paper - 2. * pad;
        let line = || col().h(1.).w_full().fill(p.foreground.alpha(0.65));
        let mut sheet = col()
            .w(paper)
            .padding(pad)
            .gap(14.)
            .fill(p.card)
            .border(1., p.border)
            .shadow(2., 6., rune::Color::default().alpha(0.12));
        let seller = doc.header.first().cloned().unwrap_or_default();
        let mut shop = col()
            .w(if paper >= 580. { inner * 0.58 } else { inner })
            .gap(4.)
            .child(
                caption(seller.to_uppercase())
                    .font(Font::new(15., 700.))
                    .wrap(),
            );
        if let Page::Open(session, i, ..) = &s.page
            && let Ok(info) = session.settings(s.companies[*i].id)
        {
            for value in [info.address, info.address_line2, info.city, info.gstin] {
                if !value.is_empty() {
                    shop = shop.child(caption(value).font(Font::new(11., 400.)).wrap());
                }
            }
        }
        let head = if paper >= 580. { row() } else { col() };
        sheet = sheet
            .child(
                head.child(shop).child(
                    caption("STATEMENT OF ACCOUNT")
                        .w(if paper >= 580. { inner * 0.42 } else { inner })
                        .align(Align::End)
                        .font(Font::new(16., 700.))
                        .wrap(),
                ),
            )
            .child(line())
            .child(
                caption("TO")
                    .font(Font::new(11., 500.))
                    .color(p.muted_foreground),
            )
            .child(
                caption(buyer.replace(" · ", "\n"))
                    .font(Font::new(13., 600.))
                    .wrap(),
            )
            .child(
                caption("OUTSTANDING INVOICES")
                    .font(Font::new(12., 700.))
                    .py(6.),
            );
        let cells = |values: &[String], header: bool| {
            let mut group = if paper >= 580. { row() } else { col() };
            for (n, v) in values.iter().enumerate() {
                let value = if paper >= 580. {
                    v.clone()
                } else {
                    format!("{}   {v}", doc.columns[n])
                };
                group = group.child(
                    caption(value)
                        .w(if paper >= 580. {
                            inner * [0.14, 0.30, 0.18, 0.16, 0.22][n]
                        } else {
                            inner
                        })
                        .align(if n >= 2 && paper >= 580. {
                            Align::End
                        } else {
                            Align::Start
                        })
                        .font(Font::new(12., if header { 600. } else { 400. }))
                        .wrap(),
                );
            }
            group
        };
        if paper >= 580. {
            sheet = sheet
                .child(line())
                .child(cells(&doc.columns, true))
                .child(line());
        }
        if doc.rows.is_empty() {
            sheet = sheet.child(caption("No outstanding invoices.").color(p.muted_foreground));
        }
        for values in &doc.rows {
            sheet = sheet.child(cells(values, false));
        }
        sheet = sheet.child(line());
        for (n, value) in doc.footer.iter().cloned().enumerate() {
            sheet = sheet.child(
                caption(value)
                    .w(inner)
                    .align(Align::End)
                    .font(if n == 0 {
                        Font::new(15., 700.)
                    } else {
                        Font::new(11., 400.)
                    })
                    .wrap(),
            );
        }
        sheet = sheet.child(line()).child(
            caption("This is a statement of outstanding dues, not a tax invoice.")
                .font(Font::new(11., 400.))
                .wrap(),
        );
        // Remove the temporary clip at rest so it cannot crop the paper shadow.
        let sheet = if let Some(t) = s.progress("statement") {
            let content = sheet.shrink_by(0.).on_layout(|s: &mut Startup, [_, _, _, h]| {
                s.shell.statement_height = h;
            });
            col().w(paper).clip_rounded(0.)
                .max_h(s.shell.statement_height * (1. - (1. - t).powi(3)))
                .child(content)
        } else { sheet };
        el.child(col().w(width).px((width - paper) / 2.).py(12.).child(sheet))
    }

    pub(super) fn view(&self, mut el: El, s: &Startup, p: &theme::Palette, width: f32) -> El {
        if self.statement()
            && let Some(doc) = self.review(s)
        {
            return self.statement_view(el, s, p, width, doc);
        }
        el = el.child(button(
            p,
            "close-preview",
            "Close preview",
            Startup::close_preview,
        ));
        let surface = self.source.surface();
        if self.settings {
            el = el.child(button(p, "paper-settings", "Back to preview", |s, tx| {
                if let Some(v) = &mut s.shell.bill.preview {
                    v.settings = false;
                }
                tx.focus_when_shown("paper-settings", true);
            }));
            if let Some(dir) = directory() {
                for item in Surface::CHOICES {
                    el = choices(el.child(caption(item.name())), p, item, item.read(&dir));
                }
            }
            return el;
        }
        if surface != Surface::Daybook {
            el = choices(el, p, surface, self.paper);
        }
        let Some(doc) = self.review(s) else {
            let source = self.source.clone();
            return el.child(caption("Document unavailable.")).child(button(
                p,
                "retry-document",
                "Retry original document",
                move |s, tx| s.preview_document(source.clone(), tx),
            ));
        };
        let mut sheet = rune::col().w_full().gap(8.);
        let statement = surface == Surface::Statement;
        let width = if statement {
            sheet = sheet.padding(18.).border(1., p.border).fill(p.card).shadow(
                2.,
                8.,
                rune::Color::default().alpha(0.08),
            );
            width - 40.
        } else {
            width
        };
        sheet = sheet.child(
            caption(format!("{} · {}", doc.title, self.paper.name()))
                .wrap()
                .font(rune::TextStyle::new(18., 600.)),
        );
        for value in &doc.header {
            sheet = sheet.child(caption(value.clone()).wrap());
        }
        let table = width >= doc.columns.len() as f32 * 88. && !self.paper.roll();
        let line_view = |cells: &[String]| {
            let share = width / (cells.len() + 1) as f32;
            let mut line = rune::row().w_full();
            for (n, value) in cells.iter().enumerate() {
                line = line.child(
                    caption(value.clone())
                        .w(if n == 0 { share * 2. } else { share })
                        .wrap(),
                );
            }
            line
        };
        if table {
            sheet = sheet.child(line_view(&doc.columns).fill(p.muted).py(6.));
        }
        for row in &doc.rows {
            if table {
                sheet = sheet.child(line_view(row));
                continue;
            }
            let line = doc
                .columns
                .iter()
                .zip(row)
                .filter(|(_, v)| !v.is_empty())
                .map(|(k, v)| format!("{k} {v}"))
                .collect::<Vec<_>>()
                .join(" · ");
            sheet = sheet.child(caption(line).wrap());
        }
        for value in doc.footer.iter().cloned() {
            sheet = sheet.child(caption(value).wrap());
        }
        let mut print = button(p, "print-document", "System print…", |s, tx| {
            if let Some(v) = &mut s.shell.bill.preview { v.activated = true; }
            s.deliver_document(tx, Action::Print)
        });
        if surface == Surface::Invoice {
            let feed = s.progress("print").unwrap_or(1.);
            let corner = if s.animations && !s.system_still.get() && feed == 1. {
                self.corner(s.progress("fold").unwrap_or(1.))
            } else { 0. };
            print = print
                .on_hover_change(|s: &mut Startup, on, tx| Self::fold(s, true, on, tx))
                .on_focus_change(|s: &mut Startup, on, tx| Self::fold(s, false, on, tx))
                .child(super::super::super::gestures::receipt(feed, p.foreground, corner)
                    .absolute(12., 8.).inert());
            if self.paid {
                let ms = s.progress("paid").unwrap_or(1.) * 288.;
                let scale = if ms < 180. { 0.98 + 0.14 * (1. - ms / 180.).powi(2) }
                    else { 1. - 0.02 * ((288. - ms) / 108.).powi(2) };
                let angle = (-6_f32).to_radians();
                let (sin, cos) = (angle.sin() * scale, angle.cos() * scale);
                sheet = sheet.child(caption("PAID").color(p.stock_healthy).padding(5.)
                    .border(2., p.stock_healthy).radius(4.).absolute((width - 84.).max(0.), 6.)
                    .transform_matrix([cos, sin, -sin, cos, 0., 0.]).inert());
            }
            let dy = -12. * (1. - s.progress("paper").unwrap_or(1.)).powi(3);
            sheet = rune::col().w_full().clip_rounded(0.)
                .child(sheet.transform_matrix([1., 0., 0., 1., 0., dy]));
        }
        el = el
            .child(sheet)
            .child(print)
            .child(caption("New file · full local path including extension").wrap())
            .child(
                inventory_field(p, &s.shell.bill.path, "Export file path".into())
                    .key("export-path")
                    .w_full()
                    .on_edit(|s: &mut Startup| &mut s.shell.bill.path),
            )
            .child(button(p, "save-pdf", "Save PDF", |s, tx| {
                s.deliver_document(tx, Action::Pdf)
            }));
        if surface == Surface::Daybook {
            el = el.child(button(p, "save-csv", "Save CSV", |s, tx| {
                s.deliver_document(tx, Action::Csv)
            }));
        }
        if surface == Surface::Invoice && self.paper.roll() {
            let width = self.paper;
            el = el
                .child(caption("Thermal printer · exact system queue name").wrap())
                .child(
                    inventory_field(p, &s.shell.bill.queue, "Thermal printer name".into())
                        .key("thermal-name")
                        .w_full()
                        .on_edit(|s: &mut Startup| &mut s.shell.bill.queue),
                )
                .child(button(
                    p,
                    "set-queue",
                    &format!("Remember printer · {}", width.name()),
                    move |s, tx| {
                        let ok = directory().is_some_and(|d| {
                            thermal::configure(&d, &s.shell.bill.queue.text, width).is_ok()
                        });
                        s.feedback(
                            if ok {
                                "Printer saved on this PC."
                            } else {
                                "Enter a named printer."
                            },
                            tx,
                        )
                    },
                ));
            if let Some((queue, w)) = directory().and_then(|d| thermal::read(&d))
                && w == width
                && s.shell.bill.queue.text.trim() == queue
            {
                el = el.child(button(
                    p,
                    "direct-print",
                    &format!("Print directly · {queue} · {}", width.name()),
                    |s, tx| s.deliver_document(tx, Action::Direct),
                ));
            }
        }
        el.child(button(
            p,
            "paper-settings",
            "Paper preferences on this PC",
            |s, tx| {
                if let Some(v) = &mut s.shell.bill.preview {
                    v.settings = true;
                }
                tx.focus_when_shown("paper-settings", true);
                tx.scroll_to("workspace", 0., 0.);
            },
        ))
    }
}
