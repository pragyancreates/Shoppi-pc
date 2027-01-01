use super::*;
use rune::{Curve, Easing, Key};
mod preference;
pub(super) use preference::{Action, Outcome, Preference};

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

const TRIGGER: &str = "animation-speed";
const SLIDER: &str = "speed-slider";

pub(super) fn edit(s: &mut Startup, action: Action, wall: f64) -> Outcome {
    let outcome = s.speed.apply(action);
    if outcome == Outcome::Saved {
        s.change_rate(wall);
    }
    outcome
}

fn apply(s: &mut Startup, tx: &mut Tx, action: Action, after: &'static str) -> bool {
    let restore_focus = matches!(action, Action::Activate | Action::Escape | Action::CancelDrag);
    let outcome = edit(s, action, tx.clock());
    // Rune still cross-fades removed children under reduced motion. Settle
    // the whole edit, including the slider's exit and the hint moving up.
    if outcome != Outcome::Ignored && (s.system_still.get() || !s.animations) {
        tx.settle();
    }
    let focus = match outcome {
        Outcome::Ignored => return false,
        Outcome::Editing if !restore_focus => return true,
        Outcome::Editing => {
            s.editor.speed_error = false;
            SLIDER
        }
        Outcome::Closed | Outcome::Saved => after,
        Outcome::Failed => {
            s.editor.speed_error = true;
            after
        }
    };
    tx.focus_when_shown(focus, true);
    tx.scroll_into_view(focus);
    true
}

// Capture traversal before Rune moves focus. Handle the other slider keys
// here too so a single key never reaches a second completion handler.
pub(super) fn key(s: &mut Startup, event: &rune::KeyEvent, tx: &mut Tx) -> bool {
    if s.speed.pending().is_none() { return false; }
    let action = match event.key {
        Key::Escape => Action::Escape,
        _ if tx.focused() != Some(SLIDER) => return false,
        Key::Left | Key::Down => Action::Slower,
        Key::Right | Key::Up => Action::Faster,
        Key::Home => Action::First,
        Key::End => Action::Last,
        Key::Enter | Key::Tab => Action::Commit,
        _ => return false,
    };
    let after = if event.key == Key::Tab && !event.mods.shift { "idle-5" } else { TRIGGER };
    apply(s, tx, action, after)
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
    let rate = s.speed.pending().unwrap_or(s.speed.rate());
    let open = s.speed.pending().is_some();
    let label = format!("Animation speed · {rate} {}", if rate == 1 { "time" } else { "times" });
    let width = (width - 48.).clamp(160., 340.);
    let trigger = control(p, TRIGGER, &label, |s, tx| {
        apply(s, tx, Action::Activate, TRIGGER);
    }).w(width).min_h(32.).py(6.).hover(p.muted).radius(6.)
        .child(caption(format!("Animation speed · {rate}× ▾")).color(p.primary));
    content = content.child(trigger);
    if open {
        let step = width / 4.;
        let mut slider = col().key(SLIDER).role("slider").label(label)
            .size(width, 60.).focusable(true).focus_ring(2., 2., p.ring)
            .on_drag(|s: &mut Startup, drag, tx| {
                let rate = 1 + (drag.x * 4. / drag.w).floor().clamp(0., 3.) as u8;
                let action = match drag.phase {
                    _ if drag.cancelled() || drag.escaped => Action::CancelDrag,
                    rune::Phase::Down => Action::StartDrag(rate),
                    rune::Phase::Move => Action::Drag(rate),
                    rune::Phase::Up => Action::Release(rate),
                };
                apply(s, tx, action, TRIGGER);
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
    // The workspace status can be above the viewport when System is scrolled.
    let hint = if s.editor.speed_error {
        let message = "Unable to save animation speed.";
        caption(message).role("status").label(message).color(p.destructive)
    } else {
        caption("Higher speeds shorten animations. 4× takes a quarter of the time.")
            .color(p.muted_foreground)
    };
    content.child(hint.font(rune::TextStyle::new(12., 400.).lh(16.)).wrap())
}
