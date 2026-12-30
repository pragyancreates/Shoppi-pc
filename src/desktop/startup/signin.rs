use super::{El, Page, ScrollSpec, Startup, TextEdit, Tx, button, col, text, theme};
use rune::{Color, Icon, Shadow, TextStyle, icon, oklch_mapped, row, text_input};

const HEADING: TextStyle = TextStyle::new(24.0, 700.0).lh(32.0).tracking(-0.6);
const LABEL: TextStyle = TextStyle::new(12.0, 600.0).lh(16.0);
const USER: Icon = Icon::svg("user", r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="7" r="4"/><path d="M4 21v-2q0-4 5-4h6q5 0 5 4v2"/></svg>"#);
const LOCK: Icon = Icon::svg("lock", r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="3" y="10" width="18" height="12" rx="2"/><path d="M7 10V7a5 5 0 0 1 10 0v3"/></svg>"#);
const ARROW: Icon = Icon::svg("forward", r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 12h16m-7-7 7 7-7 7"/></svg>"#);

pub(super) fn action_label(p: &theme::Palette, label: &str) -> El {
    row().center().gap(8.)
        .child(text(label.to_owned()).font(TextStyle::new(14., 600.).lh(20.)).color(p.primary_foreground))
        .child(icon(&ARROW, 16.).color(p.primary_foreground))
}

// The web login mixes the light primary and card tokens in OKLCH before mapping to sRGB.
fn mint(primary: f32) -> Color {
    oklch_mapped(0.995 - 0.515 * primary, 0.002 + 0.138 * primary, 160.0 + 2.0 * primary)
}

fn backdrop(p: &theme::Palette, w: f32, h: f32, wide: bool) -> El {
    let (angle, stops) = if wide {
        (142_f32, [(0., 0.76), (0.14, 0.90), (0.26, 0.66), (0.38, 0.40),
                   (0.50, 0.20), (0.62, 0.08), (0.74, 0.), (1., 0.)])
    } else {
        (180_f32, [(0., 0.76), (0.12, 0.88), (0.26, 0.62), (0.40, 0.32),
                   (0.54, 0.16), (0.72, 0.), (1., 0.), (1., 0.)])
    };
    let radius = w.max(h) * 0.35;
    let glow = |x: f32, y: f32, color: Color, alpha: [f32; 7]| {
        let positions = [0., 0.2, 0.45, 0.6, 0.72, 0.85, 1.];
        let stops: [(f32, Color); 7] =
            std::array::from_fn(|i| (positions[i], color.alpha(alpha[i])));
        col().absolute(0., 0.).size(w, h)
            .radial_gradient([x + radius / w, y + radius / h], radius, stops)
    };
    let (ax, ay, bx, by) = if wide { (-0.33, -0.31, 0.07, 0.26) } else { (-0.70, -0.11, 0.22, -0.12) };
    col().w_full().h_full().fill(p.card)
        .linear_gradient(angle.to_radians(), stops.map(|(at, amount)| (at, mint(amount))))
        .child(glow(ax, ay, p.card, [0.20, 0.15, 0.12, 0.07, 0.04, 0.015, 0.]))
        .child(glow(bx, by, mint(0.45), [0.16, 0.12, 0.09, 0.06, 0.03, 0.01, 0.]))
}

pub(super) fn view(s: &Startup, p: &theme::Palette, (w, h): (f32, f32), index: Option<usize>) -> El {
    let wide = w >= 1024.;
    let width = (w - 48.).clamp(1., 420.);
    let left = if wide { w * 0.73 } else { w * 0.5 } - width / 2.;
    let height = if wide { 44. } else { 48. };
    let shadow = Color::default().alpha(0.08);
    let secondary = |el: El| el.w(width).min_h(height).radius(24.).center()
        .hover(p.muted).shadow(1., 2., shadow);
    let mut form = col().w(width).gap(16.);
    if let Some(i) = index {
        let failed = !s.notice.is_empty() && s.notice != super::PASSWORD_CHANGED;
        let input = |edit: &TextEdit, label: &str, font: TextStyle| {
            let ring = if failed { p.destructive } else { p.ring };
            text_input(edit, font).single_line().label(label.to_owned())
                .size(width, height).px(40.).py((height - 16.) / 2.).radius(24.)
                .fill(p.card).color(p.foreground).shadow(1., 2., shadow)
                .border(1., if failed { ring.alpha(0.6) } else { p.input })
                .focus_ring(2., 2., ring)
        };
        let group = |label: &'static str, glyph: &'static Icon, control: El| col().gap(6.)
            .child(text(label).font(LABEL))
            .child(col().child(control).child(icon(glyph, 16.).color(p.muted_foreground)
                .absolute(16., (height - 16.) / 2.)));
        let field = TextStyle::new(12., 400.).lh(16.);
        form = form.child(text("Sign in").font(HEADING))
            .child(text(format!("Sign in to {}", s.companies[i].label))
                .font(theme::BODY.lh(20.)).w(width).wrap());
        if !s.notice.is_empty() {
            let ink = if failed { oklch_mapped(0.496, 0.144, 22.) } else { p.primary };
            form = form.child(col().w(width).padding(14.).radius(16.).fill(p.card)
                .border(1., ink.alpha(0.38))
                .child(text(s.notice).font(LABEL.lh(19.)).color(ink).w(width - 30.).wrap()));
        }
        let visible = s.password.is_revealed();
        let label = if visible { "Hide password" } else { "Show password" };
        let eye = super::control(p, "password-visibility", label, |s, tx| {
            s.password.set_revealed(!s.password.is_revealed());
            s.animate("eye", tx);
            tx.focus("password", true);
        })
        .size(36., 36.).radius(18.).center().hover(p.muted)
        .absolute(width - 40., (height - 36.) / 2.)
        .child(super::shell::gestures::eye(visible, s.progress("eye").unwrap_or(1.), p.foreground));
        form = form
            .child(group("Username", &USER, input(&s.name, "Username", field).key("username")
                .on_edit(|s: &mut Startup| &mut s.name)
                .on_submit(|_: &mut Startup, tx| tx.focus("password", true))))
            .child(group("Password", &LOCK, col()
                .child(input(&s.password, "Password", field.mono())
                    .secure().revealed(visible).key("password")
                    .on_edit(|s: &mut Startup| &mut s.password)
                    .on_submit(Startup::sign_in))
                .child(eye)))
            .child(button(p, "login", "Sign in", Startup::sign_in)
                .size(width, height).radius(24.).center()
                .linear_gradient(135_f32.to_radians(), [
                    (0., mint(0.88)), (1., oklch_mapped(0.4512, 0.1316, 162.))
                ])
                .shadow(1., 2., shadow)
                .box_shadow(Shadow { y: 4., blur: 12., spread: -4., color: p.primary.alpha(0.45),
                    ..Shadow::default() }))
            .child(secondary(button(p, "picker", "Choose another company", |s, tx| {
                s.go(Page::Picker, tx)
            })));
    } else {
        form = form.child(text("Choose a company").font(HEADING))
            .child(text("Local books · Encrypted on this PC. Sign in each time.")
                .font(theme::BODY.lh(20.)).w(width).wrap())
            .children(s.companies.iter().enumerate().map(|(i, company)| {
                secondary(button(p, &format!("company-{i}"), &company.label, move |s, tx| {
                    s.go(Page::Login(i), tx)
                }))
            }))
            .child(secondary(button(p, "create", "Create offline company", |s, tx| {
                s.go(Page::Create, tx)
            })))
            .child(secondary(button(p, "cloud", "Sign in to cloud", |s, tx| {
                s.go(Page::Cloud, tx)
            })));
    }
    if index.is_none() {
        form = s.updates.view(form, p);
    }
    let size = if w >= 1280. { 60. } else if wide { 48. } else { 36. };
    let display = TextStyle { size, ..theme::DISPLAY }.lh(size * 1.03).tracking(-size * 0.035);
    let top = if wide { (h * 0.5 - 240.).max(48.) } else { (h * 0.36).clamp(196., 260.) };
    let brand_left = if wide { 64. } else { 32. };
    let brand_top = if wide { (h - 80. - size * 2.06).max(100.) } else { top - 100. };
    backdrop(p, w.max(1.), h.max(1.), wide)
        .child(col().w_full().h_full().scroll(ScrollSpec::default())
            .child(text("Shoppi").font(TextStyle::new(20., 900.).lh(28.)).color(Color::WHITE)
                .absolute(brand_left, if wide { 48. } else { 24. }))
            .child(col().absolute(brand_left, brand_top)
                .child(text("Organize your").font(display))
                .child(text("shop today.").font(display.italic()).color(p.primary)))
            .child(col().h(if wide { top } else { top + 24. }))
            .child(row().child(col().w(left)).child(form))
            .child(col().h(24.)))
}
