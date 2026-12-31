use super::*;
use rune::{Curve, Easing, Key};

// Rune builds controls synchronously on the window's render thread. Refresh the
// style context on every view, including sign-in and setup.
thread_local! {
    static FOCUS: std::cell::Cell<f32> = const { std::cell::Cell::new(1.) };
    static RATE: std::cell::Cell<u8> = const { std::cell::Cell::new(1) };
}

pub(in crate::desktop) fn field_ring(p: &theme::Palette) -> rune::Color {
    let remaining = 1. - FOCUS.get();
    if remaining == 0. { p.ring } else { p.ring.mix(p.foreground, 0.25 * remaining) }
}

pub(super) fn configure_buttons(rate: u8, reduced: bool, focus: f32) {
    FOCUS.set(focus);
    RATE.set(if reduced { 0 } else { rate });
}

pub(super) fn surface(el: El, key: &str) -> El {
    if key.starts_with("nav-") || key.starts_with("pref-") || key.contains("switch-")
        || key.starts_with("template-toggle-")
        || matches!(key, "interactive-animations" | "theme" | "menu" | "print-document"
            | "refresh" | "notifications" | "open-search" | "settings") {
        return el;
    }
    let rate = RATE.get();
    if rate == 0 { return el; }
    let curve = |seconds: f32| Curve::tween(seconds / f32::from(rate), Easing::EASE_OUT);
    el.hover_motion(curve(0.120), curve(0.120))
        .press_scale(0.98)
        .press_motion(curve(0.096), curve(0.144))
}

pub(super) struct Preference {
    pub rate: u8,
    pub pending: Option<u8>,
}

impl Preference {
    pub fn load() -> Self {
        let rate = Store::local_root().ok()
            .and_then(|root| fs::read(root.join("Shoppi/motion-speed")).ok())
            .and_then(|bytes| match bytes.as_slice() {
                [digit @ b'1'..=b'4'] => Some(*digit - b'0'),
                _ => None,
            }).unwrap_or(1);
        Self { rate, pending: None }
    }
}

pub(super) fn commit(s: &mut Startup, tx: &mut Tx, focus: bool) {
    if let Some(rate) = s.speed.pending.take() && rate != s.speed.rate {
        if Store::local_root().is_ok_and(|root|
            fs::write(root.join("Shoppi/motion-speed"), [b'0' + rate]).is_ok()) {
            s.change_rate(rate, tx);
        } else {
            s.feedback("Unable to save animation speed.", tx);
        }
    }
    if focus { tx.focus_when_shown("animation-speed", true); }
}

pub(super) fn demo(s: &Startup, p: &theme::Palette) -> El {
    let t = s.progress("demo").unwrap_or(1.);
    let delta = 1. - (std::f32::consts::TAU * t).cos();
    let mut icon = col().size(20., 20.);
    for (x, y) in [(4. + delta, 6.), (10. - delta, 14.)] {
        icon = icon.child(col().absolute(1., y).size(18., 1.).fill(p.foreground))
            .child(col().absolute(x, y - 2.5).size(6., 6.).radius(3.).fill(p.primary));
    }
    icon
}

pub(super) fn picker(s: &Startup, p: &theme::Palette, width: f32) -> El {
    let mut content = col().gap(6.).w_full();
    if s.system_still.get() {
        content = content.child(caption("System settings suppress motion. Your preferences are saved.").wrap());
    }
    if !s.animations { return content; }
    let rate = s.speed.pending.unwrap_or(s.speed.rate);
    let open = s.speed.pending.is_some();
    let label = format!("Animation speed · {rate} {}", if rate == 1 { "time" } else { "times" });
    let width = (width - 48.).clamp(160., 340.);
    let trigger = control(p, "animation-speed", &label, |s, tx| {
        if s.speed.pending.is_some() {
            commit(s, tx, true);
        } else {
            s.speed.pending = Some(s.speed.rate);
            tx.focus_when_shown("speed-slider", true);
            tx.scroll_into_view("speed-slider");
        }
    }).w(width).min_h(32.).py(6.).hover(p.muted).radius(6.)
        .child(caption(format!("Animation speed · {rate}× ▾")).color(p.primary));
    content = content.child(trigger);
    if open {
        let step = width / 4.;
        let mut slider = col().key("speed-slider").role("slider").label(label)
            .size(width, 60.).focusable(true).focus_ring(2., 2., p.ring)
            .on_key(|s: &mut Startup, event, tx| {
                let Some(value) = s.speed.pending else { return false };
                match event.key {
                    Key::Left | Key::Down => s.speed.pending = Some((value - 1).max(1)),
                    Key::Right | Key::Up => s.speed.pending = Some((value + 1).min(4)),
                    Key::Home => s.speed.pending = Some(1),
                    Key::End => s.speed.pending = Some(4),
                    Key::Enter => commit(s, tx, true),
                    Key::Escape => {
                        s.speed.pending = None;
                        tx.focus_when_shown("animation-speed", true);
                    }
                    _ => return false,
                }
                true
            })
            .on_drag(|s: &mut Startup, drag, tx| {
                let Some(previous) = s.speed.pending else { return };
                if matches!(drag.phase, rune::Phase::Down) { drag.data = f32::from(previous); }
                if drag.cancelled() || drag.escaped {
                    s.speed.pending = Some(drag.data as u8);
                    return;
                }
                s.speed.pending = Some(1 + (drag.x * 4. / drag.w).floor().clamp(0., 3.) as u8);
                if matches!(drag.phase, rune::Phase::Up) { commit(s, tx, true); }
            })
            .child(col().absolute(step / 2., 11.).size(step * 3., 2.).fill(p.muted_foreground.alpha(0.65)));
        for n in 1..=4u8 {
            let x = step * (f32::from(n) - 0.5);
            let ink = if n == rate { p.primary } else { p.muted_foreground };
            let size = if n == rate { 14. } else { 8. };
            let label = if n == 1 { "1× Default".into() } else { format!("{n}×") };
            slider = slider.child(col().absolute(x - size / 2., 12. - size / 2.)
                .size(size, size).radius(size / 2.).fill(ink))
                .child(col().absolute(x - step / 2., 24.).w(step).center()
                    .child(caption(label).font(rune::TextStyle::new(12., 500.)).color(ink).wrap()));
        }
        content = content.child(slider);
    }
    content.child(caption("Higher speeds shorten animations. 4× takes a quarter of the time.")
        .font(rune::TextStyle::new(12., 400.).lh(16.)).color(p.muted_foreground).wrap())
}
