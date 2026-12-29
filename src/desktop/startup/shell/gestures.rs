use super::{Color, El, Icon, col, icon, icons};
use rune::OwnedIcon;
use std::f32::consts::PI;

#[derive(Clone, Copy)]
pub(super) struct Gesture {
    slug: &'static str,
    start: f64,
    duration: f64,
}

impl Gesture {
    pub fn start(slug: &'static str, start: f64) -> Option<Self> {
        let duration = match slug {
            "menu" => 220.,
            "dashboard" => 320.,
            "invoices" => 360.,
            "customers" | "purchase-orders" => 300.,
            "daybook" => 340.,
            "ledgers" => 380.,
            "catalog" => 440.,
            "suppliers" => 420.,
            _ => return None,
        };
        Some(Self {
            slug,
            start,
            duration,
        })
    }

    pub fn progress(self, now: f64) -> f32 {
        ((now - self.start) * 1000. / self.duration).clamp(0., 1.) as f32
    }
}

fn stroke(d: String, size: f32, fg: Color) -> El {
    let body = format!(
        r#"<path fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" stroke-linecap="round" d="{d}"/>"#
    );
    icon(OwnedIcon::from_parts("rail", 24., body), size).color(fg)
}

fn smooth(t: f32) -> f32 {
    let x = t.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

pub(super) fn draw(
    active: Option<Gesture>,
    now: f64,
    slug: &str,
    glyph: &'static Icon,
    expanded: bool,
    size: f32,
    fg: Color,
) -> El {
    let Some(g) = active.filter(|g| g.slug == slug) else {
        return icon(glyph, size).color(fg);
    };
    let t = g.progress(now);
    if t <= 0. || t >= 1. {
        return icon(glyph, size).color(fg);
    }
    let beat = (PI * t).sin().powi(2);
    let line = |d: String| stroke(d, size, fg);
    let layer = |e: El| col().size(size, size).child(e.absolute(0., 0.));
    let k = size / 24.;
    match slug {
        "menu" => {
            let x = 9. + (if expanded { 5. } else { -4. }) * beat;
            line(format!("M3 4h18v16H3zM{x} 4v16"))
        }
        "dashboard" => {
            let mut d = String::new();
            for (i, (x, y, h)) in [(3., 3., 9.), (14., 3., 5.), (14., 12., 9.), (3., 16., 5.)]
                .into_iter()
                .enumerate()
            {
                let dx = if x < 12. { 1. } else { -1. };
                let dy = if y < 12. { 1. } else { -1. };
                let wave = (t * 2. * PI - i as f32 * PI / 2.).sin();
                let x = x + dx * beat * 1.2;
                let y = y + dy * beat + beat * wave * 1.8;
                d += &format!("M{x} {y}h7v{h}h-7z");
            }
            line(d)
        }
        "invoices" => {
            let feed = 2.8 * beat;
            let first = 6. * smooth((t - 0.16) * 3.);
            let second = 4. * smooth((t - 0.34) * 3.);
            line(format!(
                "M5 22V2l3 2 4-2 4 2 3-2v20l-3-2-4 2-4-2zM9 9h{first}M9 14h{second}"
            ))
            .transform_matrix([1., 0., 0., 1., 0., feed * k])
        }
        "customers" => {
            let person = line("M12 8a4 4 0 1 1-8 0 4 4 0 1 1 8 0M2 21v-2q0-4 6-4t6 4v2".into());
            let friend = line("M16 4a4 4 0 0 1 0 8m1 3q5 0 5 6".into());
            layer(person.origin(0.33, 0.88).rotate(0.095 * beat)).child(
                friend
                    .origin(0.8, 0.88)
                    .rotate(-0.085 * beat)
                    .absolute(0., 0.),
            )
        }
        "daybook" => {
            let y = 11. + 10. * smooth(t);
            layer(icon(glyph, size).color(fg)).child(
                line(format!("M4 11L6 {y}H18L20 11"))
                    .opacity(beat)
                    .absolute(0., 0.),
            )
        }
        "ledgers" => {
            let x = 19. - 15. * smooth(t);
            let y = 6. - 3. * beat;
            layer(icon(glyph, size).color(fg)).child(
                line(format!("M5 6Q9 {y} {x} 4v13Q9 {} 5 19", 18. - beat * 3.))
                    .opacity(beat)
                    .absolute(0., 0.),
            )
        }
        "catalog" => {
            let open = smooth(t * 4.) - smooth(t * 4. - 3.);
            let lift = ((t - 0.25) * 2. * PI).sin().max(0.);
            let edge = 12. - 10. * open;
            let height = 2. - open;
            let mut d = format!(
                "M3 7v10l9 5 9-5V7M3 7l9 5 9-5M12 12v10M3 7L{edge} {height}M21 7L{} {height}",
                24. - edge
            );
            if open < 0.5 {
                d += "M8 5l8 4";
            }
            if lift > 0. {
                let y = 8. - 7. * lift;
                d += &format!("M7 {y}h2v2H7zM15 {}a1.4 1.4 0 1 0 0.01 0", 9. - 5. * lift);
            }
            line(d)
                .origin(0.5, 0.9)
                .scale_xy(1., 1. - 0.08 * (smooth(t * 8.) - smooth((t - 0.125) * 8.)))
        }
        "suppliers" => {
            let dx = if t < 0.5 {
                34. * (2. * t).powi(2)
            } else {
                -34. * (2. - 2. * t).powi(3)
            };
            let angle = dx / 3.;
            let mut d = String::from(
                "M3 17V5h12v12H9m6-9h4l3 5v4h-1M9 18a3 3 0 1 1-6 0 3 3 0 1 1 6 0m12 0a3 3 0 1 1-6 0 3 3 0 1 1 6 0",
            );
            for axle in [6, 18] {
                d += &format!("M{axle} 18l{} {}", angle.cos() * 2., angle.sin() * 2.);
            }
            let truck = line(d).rotate(-0.11 * (t * PI * 2.).sin());
            col().size(size, size).child(
                col()
                    .size(42., 42.)
                    .clip_rounded(21.)
                    .absolute(size / 2. - 21., size / 2. - 21.)
                    .child(truck.absolute(21. - size / 2. + dx * k, 21. - size / 2.)),
            )
        }
        "purchase-orders" if glyph.name == icons::CLIPBOARD.name => {
            let mut d = String::from(
                "M9 5H6a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2h-3M9 2h6v4H9z",
            );
            if t < 0.15 || t > 0.85 {
                d += "M8 11h.1M12 11h4M8 16h.1M12 16h4";
            } else {
                let a = 3. * smooth((t - 0.15) * 5.);
                let b = 6. * smooth((t - 0.35) * 4.);
                d += &format!("M8 13l{a} {a} {b} -{b}");
            }
            line(d)
        }
        _ => layer(icon(glyph, size).color(fg)).child(
            line(format!("M11 {}h5v4h-5z", 1. + 8. * smooth(t * 1.6)))
                .opacity(beat)
                .absolute(0., 0.),
        ),
    }
}
