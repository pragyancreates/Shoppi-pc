use super::{Color, El, Icon, col, icon, icons};
use rune::OwnedIcon;
use std::f32::consts::PI;

#[derive(Clone, Copy)]
pub(super) struct Gesture {
    slug: &'static str,
    start: f64,
    duration: f64,
    returning: Option<(f32, f32)>,
}

impl Gesture {
    pub fn start(slug: &'static str, start: f64) -> Option<Self> {
        let duration = Self::duration(slug)?;
        Some(Self { slug, start, duration, returning: None })
    }

    fn duration(slug: &str) -> Option<f64> {
        Some(match slug {
            "category" => 204.,
            "statement" => 360.,
            "check" | "collapse" => 156.,
            "uncheck" => 132.,
            "dropdown" => 216.,
            "focus" => 120.,
            "invalid" => 288.,
            "chip" => 204.,
            "sort" | "unchip" => 180.,
            "curious" => 432.,
            "export" => 336.,
            "import" => 456.,
            "answer" => 240.,
            "hide-answer" => 180.,
            "tour-finished" => 420.,
            "shelf" | "restore" => 420.,
            "product" | "label" | "created" => 336.,
            "restock" => 384.,
            "reduce" | "adjust" | "settled" => 300.,
            "empty" | "collection" => 360.,
            "serial" => 216.,
            "threshold" => 288.,
            "supplier" => 228.,
            "expected" => 276.,
            "delivery" => 540.,
            "cancelled" => 240.,
            "entry" | "balance" => 264.,
            "plot" => 480.,
            "period" => 360.,
            "point" => 144.,
            "demo" | "paper" => 336.,
            "cards" => 408.,
            "switch" => 180.,
            "scan" => 228.,
            "reject" => 144.,
            "line" | "change" => 360.,
            "remove" | "dismiss" => 216.,
            "discount" => 240.,
            "buyer" => 300.,
            "method" => 204.,
            "paid" => 288.,
            "fresh" => 264.,
            "fold" | "read" => 168.,
            "arrival" | "stock-arrival" => 480.,
            "last" => 312.,
            "menu" => 220.,
            "dashboard" | "tally-import" | "theme" | "access" => 320.,
            "invoices" | "refresh" | "refresh-list" => 360.,
            "customers" | "purchase-orders" => 300.,
            "daybook" | "settings" => 340.,
            "help" => 280.,
            "search" => 240.,
            "quantity" | "eye" => 180.,
            "copy" => 260.,
            "print" => 380.,
            "finish" | "empty-box" => 300.,
            "saved" => 420.,
            "ledgers" => 380.,
            "catalog" => 440.,
            "suppliers" => 420.,
            _ => return None,
        })
    }

    pub fn matches(self, slug: &str) -> bool {
        self.slug == slug
    }

    fn truck(self, now: f64) -> (f32, f32) {
        let t = self.progress(now);
        if let Some((x, angle)) = self.returning {
            let remaining = (1. - t).powi(3);
            return (x * remaining, angle * remaining);
        }
        let x = if t < 0.5 { 34. * (2. * t).powi(2) }
            else { -34. * (2. - 2. * t).powi(3) };
        (x, -6.3 * (t * PI * 2.).sin())
    }

    pub fn center_truck(&mut self, now: f64) {
        if self.returning.is_some() { return; }
        let (x, angle) = self.truck(now);
        // The rail clips a 20px glyph inside a 42px circle.
        self.returning = Some((if x >= 33.6 { -x } else { x }, angle));
        self.start = now;
        self.duration = 144.;
    }

    pub fn reverse(&mut self, now: f64) {
        self.start = now - (1. - f64::from(self.progress(now))) * self.duration / 1000.;
    }

    pub fn progress(self, now: f64) -> f32 {
        ((now - self.start) * 1000. / self.duration).clamp(0., 1.) as f32
    }
}

#[test]
fn repeated_truck_returns_from_visible_pose_without_restarting() {
    for now in [0.090, 0.2099, 0.210, 0.310] {
        let mut g = Gesture::start("suppliers", 0.).unwrap();
        let (x, tilt) = g.truck(now);
        g.center_truck(now);
        let start = g.truck(now);
        assert_eq!(start, (if x >= 33.6 { -x } else { x }, tilt));
        assert!(g.truck(now + 0.072).0.abs() < x.abs());
        g.center_truck(now + 0.080);
        assert_eq!(g.truck(now + 0.144), (0., 0.));
    }
}

// Local confirmation glyphs use the shared visual clock, in 1x milliseconds.
pub(super) fn outcome(name: &str, progress: f32, ink: Color) -> El {
    let duration = Gesture::duration(name).unwrap_or_default() as f32;
    let ms = progress * duration;
    let phase = |start: f32, end: f32| ((ms - start) / (end - start)).clamp(0., 1.);
    let arrive = |a, b| 1. - (1. - phase(a, b)).powi(3);
    let line = |d| stroke(d, 24., ink);
    let canvas = col().size(24., 24.);
    let parcel = |y: f32| format!("M6 {y}h12v7H6zM12 {y}v3");
    let clipboard = "M8 5H4v17h16V5h-4M8 3h8v4H8z";
    match name {
        "export" => {
            let y = 7. - 5. * arrive(0., 240.) + 5. * smooth(phase(240., 336.));
            canvas.child(line(format!("M6 {y}h12v10H6zM9 {}h6", y + 4.)).absolute(0., 0.))
                .child(line("M3 15v6h18v-6".into()).absolute(0., 0.))
        }
        "import" => {
            let mut stack = canvas;
            for i in 0..3 {
                let delay = i as f32 * 48.;
                let offset = (i as f32 - 1.) * (1. - arrive(delay, delay + 360.));
                stack = stack.child(line("M6 5h12v14H6z".into())
                    .absolute(5. * offset + i as f32 * 2. - 2., 2. - 2. * i as f32));
            }
            stack
        }
        "tour-finished" => {
            let t = phase(0., 276.) * 2. * PI;
            let (x, y) = (12. + 10. * t.sin(), 12. - 10. * t.cos());
            let ring = if ms >= 276. { "M12 2a10 10 0 1 1 0 20a10 10 0 1 1 0-20".to_owned() }
                else { format!("M12 2A10 10 0 {} 1 {x} {y}", u8::from(t > PI)) };
            let a = 3. * phase(276., 324.);
            let b = 6. * phase(324., 420.);
            line(format!("{ring}M7 12l{a} {a}l{b} {}", -b))
        }
        "shelf" => {
            let x = 8. * arrive(0., 240.) - 8.;
            let y = 1. - smooth(phase(240., 324.));
            canvas.opacity(1. - phase(324., 420.))
                .child(line("M2 21h20".into()).absolute(0., 0.))
                .child(line("M6 8l6-3 6 3v9l-6 3-6-3zM6 8l6 3 6-3M12 11v9".into()).absolute(x, -y))
        }
        "product" | "empty" | "restore" => {
            let (left, right) = match name {
                "product" => (smooth(phase(0.,240.)), smooth(phase(72.,336.))),
                "empty" => (1. - smooth(phase(216.,360.)), 1. - smooth(phase(216.,360.))),
                _ => (smooth(phase(252.,420.)), smooth(phase(252.,420.))),
            };
            let mut d = format!("M6 11l6 3 6-3v8l-6 3-6-3zM12 14v8M6 11l{} -4 6 3M18 11l{} -4 -6 3",
                9.*left-3., 3.-9.*right);
            if name == "empty" && ms < 216. {
                d += &format!("M9 7h{}", 6.*(1.-phase(0.,216.)));
            } else if name == "restore" && ms < 252. {
                d += &format!("M10 {}h4v4h-4z", 2.+7.*arrive(0.,252.));
            }
            line(d)
        }
        "restock" | "reduce" => {
            let (dy, alpha) = if name == "restock" {
                (6.*(arrive(0.,264.)-1.) + smooth(phase(264.,300.))-smooth(phase(300.,384.)), 1.)
            } else { (-5.*arrive(0.,300.), 1.-phase(120.,300.)) };
            canvas.child(line(parcel(15.)).absolute(0.,0.))
                .child(line(parcel(7.)).opacity(alpha).absolute(0.,dy))
        }
        "adjust" => line(format!("M{} 8l4 4-4 4", 7.+6.*arrive(0.,300.))),
        "serial" => {
            let a = 3.+2.*(smooth(phase(0.,120.))-smooth(phase(120.,216.)));
            let b = 24.-a;
            line(format!("M{a} {a}h5M{a} {a}v5M{b} {a}h-5M{b} {a}v5M{a} {b}h5M{a} {b}v-5M{b} {b}h-5M{b} {b}v-5"))
        }
        "label" => {
            let y = 18.-2.*smooth(phase(0.,120.));
            canvas.child(line("M4 8v13h15".into()).absolute(0.,0.))
                .child(line(format!("M6 6h15v8l-4 {}H6zM17 {y}v-4h4",y-14.))
                    .absolute(0.,-4.*arrive(120.,336.)))
        }
        "created" => {
            let y = 3.-smooth(phase(0.,72.))+smooth(phase(264.,336.));
            let paper = 11.-4.*arrive(72.,264.);
            line(format!("M8 5H4v17h16V5h-4M8 {y}h8v4H8zM7 {paper}v9h10v-9"))
        }
        "supplier" => line(format!("M4 12h.1M20 12h.1M5 12h{}",14.*progress)),
        "expected" => {
            let y = 8.+12.*smooth(progress);
            line(format!("M3 5h18v16H3zM7 3v4M17 3v4M3 9h18M4 {y}h16"))
        }
        "delivery" => {
            let x = 4.*(arrive(0.,120.)-smooth(phase(420.,540.)));
            let door = 8.*(smooth(phase(120.,204.))-smooth(phase(420.,540.)));
            let truck = line(format!("M4 6h9v10H4M13 9h4l3 4v3h-7M6 18a2 2 0 1 0 4 0a2 2 0 1 0-4 0M15 18a2 2 0 1 0 4 0a2 2 0 1 0-4 0M4 6l{} {}",-door*0.375,10.-door));
            let mut el = canvas.child(truck.absolute(x,0.));
            if (204.0..540.0).contains(&ms) {
                el = el.child(line("M1 10l3-1 3 1v4l-3 1-3-1zM1 10l3 1 3-1M4 11v4".into()).opacity(1.-phase(420.,540.))
                    .absolute(6.*(1.-arrive(204.,348.)),smooth(phase(348.,420.))));
            }
            el
        }
        "cancelled" => line(format!("{clipboard}M4 21l{} {}",16.*progress,-16.*progress)),
        "settled" => {
            let a = phase(0.,108.);
            let b = phase(108.,300.);
            line(format!("M4 12l{} {} {} {}",5.*a,5.*a,11.*b,-11.*b))
        }
        "entry" => {
            let blend = phase(192.,264.);
            canvas.child(line("M4 3h16v18H4zM8 8h8M8 12h8".into()).absolute(0.,0.))
                .child(line(format!("M8 16h{}",8.*phase(0.,192.))).opacity(1.-0.5*blend).absolute(0.,0.))
        }
        "collection" => canvas
            .child(col().size(24., 9.+smooth(phase(252.,360.))).clip_rounded(0.)
                .child(line("M7 1h11v10l-3-2-2 2-3-2-3 2zM10 4h5M10 7h5".into()).absolute(0.,6.*arrive(0.,252.))))
            .child(col().size(16., 11.).fill(ink).opacity(0.12).absolute(4., 9.+smooth(phase(252.,360.))))
            .child(line("M4 10h16v11H4zM8 10v11".into()).absolute(0.,smooth(phase(252.,360.))-1.)),
        _ => canvas,
    }
}

pub(super) fn question(t: f32, ink: Color) -> El {
    let y = 19. - 3. * t;
    let arm = 5. * t;
    stroke(format!("M8 8a4 4 0 1 1 6 3l-2 1v1M12 {y}h0.1M12 {y}h{arm}M12 {y}h{}", -arm), 18., ink)
}

pub(super) fn tick_mark(arms: f32, ink: Color) -> El {
    let short = arms.min(1.) * 5.;
    let long = (arms - 1.).max(0.) * 11.;
    stroke(format!("M4 12l{short} {short}l{long} {}", -long), 12., ink)
}

fn stroke(d: String, size: f32, fg: Color) -> El {
    let body = format!(
        r#"<path fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" stroke-linecap="round" d="{d}"/>"#
    );
    icon(OwnedIcon::from_parts("rail", 24., body), size).color(fg)
}

// Rotate the actual SVG strokes. Rune's offline renderer can leave a rotated
// icon layer upright. Pad the viewBox so the key tip clears the edge mid-turn.
fn turned(path: &str, degrees: f32, pivot: (f32, f32), size: f32, ink: Color) -> El {
    let (x, y) = pivot;
    let body = format!(
        r#"<path transform="translate(4 4) rotate({degrees} {x} {y})" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" stroke-linecap="round" d="{path}"/>"#
    );
    let margin = size / 6.;
    col().size(size, size).child(
        icon(OwnedIcon::from_parts("turn", 32., body), size + 2. * margin)
            .color(ink).absolute(-margin, -margin),
    )
}

pub(in crate::desktop::startup) fn access_key(t: f32, ink: Color) -> El {
    let advance = smooth(t / 0.3) - smooth((t - 0.7) / 0.3);
    let turn = smooth((t - 0.25) / 0.25) - smooth((t - 0.5) / 0.25);
    col().key("access-glyph").size(36., 36.).child(
        turned(icons::KEY_PATH, turn * 30., (12., 12.), 20., ink)
            .absolute(8. + 4. * advance, 8. - 4. * advance)
    )
}

pub(in crate::desktop::startup) fn eye(visible: bool, t: f32, ink: Color) -> El {
    let open = smooth(if visible { t } else { 1. - t });
    let top = 16. - 16. * open;
    let bottom = 16. + 6. * open;
    let mut path = format!("M2 12 Q12 {top} 22 12 Q12 {bottom} 2 12");
    if open > 0.35 {
        let r = 3. * (open - 0.35) / 0.65;
        let y = 14. - 2. * open;
        path += &format!(" M{} {y} a{r} {r} 0 1 0 {} 0 a{r} {r} 0 1 0 {} 0",
                         12. - r, 2. * r, -2. * r);
    } else {
        let length = 3. * (1. - open / 0.35);
        path += &format!(" M6 13.3 l{} {length} M12 14 v{length} M18 13.3 l{} {length}", -length / 3., length / 3.);
    }
    stroke(path, 20., ink)
}

pub(super) fn sheets(t: f32, ink: Color) -> El {
    let d = 2. * (PI * t).sin().max(0.);
    let back = 4. - d;
    let front = 9. + d;
    // Keep both visible edges of the rear sheet aligned with the moving front sheet.
    let edge = front - 2.;
    let far = back + 12.;
    stroke(format!("M{edge} {far} H{back} V{back} H{far} V{edge} M{front} {front} h12 v12 h-12 Z"), 20., ink)
}

fn smooth(t: f32) -> f32 {
    let x = t.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

// The glyph names the destination. A system-following theme keeps the split disc.
pub(super) fn theme(dark: bool, t: f32, size: f32, fg: Color) -> El {
    let sun = smooth(if dark { t } else { 1. - t });
    let r = 9. - 4. * sun;
    let top = 12. - r;
    let bottom = 12. + r;
    let x = 12. + r * (1.25 * sun - 0.25);
    let k = r * 0.5523;
    let handle = 12. + (x - 12.) * 0.5523;
    let mut d = format!("M12 {top}a{r} {r} 0 0 0 0 {}C{handle} {bottom} {x} {} {x} 12S{handle} {top} 12 {top}Z", 2. * r, 12. + k);
    if sun > 0. {
        for i in 0..8 {
            let (a, b) = (i as f32 * PI / 4.).sin_cos();
            let len = 2.5 * sun;
            d += &format!("M{} {}l{} {}", 12. + a * 8., 12. + b * 8., a * len, b * len);
        }
    }
    stroke(d, size, fg).rotate((sun - 1.) * 0.65)
}

pub(in crate::desktop::startup) fn check(t: f32, fg: Color) -> El {
    let a = smooth(t * 3.);
    let b = smooth((t - 0.3) * 1.8);
    stroke(format!("M4 12l{} {}l{} {}", 5. * a, 5. * a, 11. * b, -11. * b), 22., fg)
}

pub(super) fn open_box(t: f32, fg: Color) -> El {
    let lift = smooth(t);
    let x = 6. - 9. * lift;
    let y = 3. + 2. * lift;
    stroke(format!("M6 9l6 3 6-3v9l-6 3-6-3zM12 12v9M6 9l{x} -{y} 6 3L12 12l{} -{y} 6-3L18 9", -x), 36., fg)
}

pub(super) fn receipt(t: f32, fg: Color, corner: f32) -> El {
    if corner > 0. {
        let lift = 2.4 * corner;
        let x = 18. - lift;
        let y = 14. + lift;
        return stroke(format!("M6 8V7h12V8M6 17H3V8h18v9h-3M6 14H{x}L18 {y}V22H6zM{x} 14V{y}H18M17 11h1"), 20., fg);
    }
    let feed = smooth(t);
    stroke(format!("M6 8V{}h12V8M6 17H3V8h18v9h-3M6 14h12v{}H6zM17 11h1",
        2. + feed * 5., 1. + feed * 7.), 20., fg)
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
    if (t <= 0. && g.returning.is_none()) || t >= 1. {
        return icon(glyph, size).color(fg);
    }
    let beat = (PI * t).sin().powi(2);
    let line = |d: String| stroke(d, size, fg);
    let layer = |e: El| col().size(size, size).child(e.absolute(0., 0.));
    let k = size / 24.;
    match slug {
        "tally-import" => {
            let y = 3. - 1.9 * beat;
            line(format!("M12 {y}v13m-5-8 5-5 5 5M3 15v6h18v-6"))
        }
        "settings" => {
            let travel = 6. * smooth(t.min(1. - t) / 0.4);
            let (a, b) = (7. + travel, 13. - travel);
            let (c, d) = (a + 4., b + 4.);
            line(format!("M3 7H{a}M{c} 7H21M3 17H{b}M{d} 17H21M{a} 5h4v4h-4zM{b} 15h4v4h-4z"))
        }
        "help" => layer(line("M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M12 17h.01".into()))
            .child(turned("M9 9a3 3 0 1 1 4 3q-1 0-1 2", 18. * beat, (12., 17.), size, fg)
                .absolute(0., 0.)),
        "refresh" | "refresh-list" => turned(icons::REFRESH_PATH, 360. * smooth(t), (12., 12.), size, fg),
        "search" => col().size(size, size).child(
            icon(glyph, size).color(fg).absolute(3. * beat, -beat),
        ),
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
            col().size(size, size).child(line(format!(
                "M5 22V2l3 2 4-2 4 2 3-2v20l-3-2-4 2-4-2zM9 9h{first}M9 14h{second}"
            )).absolute(0., feed * k))
        }
        "customers" => {
            let person = turned("M12 8a4 4 0 1 1-8 0 4 4 0 1 1 8 0M2 21v-2q0-4 6-4t6 4v2",
                                5.4 * beat, (8., 21.), size, fg);
            let friend = turned("M16 4a4 4 0 0 1 0 8m1 3q5 0 5 6",
                                -4.9 * beat, (19., 21.), size, fg);
            layer(person).child(friend.absolute(0., 0.))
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
            let (dx, tilt) = g.truck(now);
            let angle = dx / 3.;
            let mut d = String::from(
                "M3 17V5h12v12H9m6-9h4l3 5v4h-1M9 18a3 3 0 1 1-6 0 3 3 0 1 1 6 0m12 0a3 3 0 1 1-6 0 3 3 0 1 1 6 0",
            );
            for axle in [6, 18] {
                d += &format!("M{axle} 18l{} {}", angle.cos() * 2., angle.sin() * 2.);
            }
            let truck = turned(&d, tilt, (12., 12.), size, fg);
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

pub(super) fn sort_arrow(degrees: f32, ink: Color) -> El {
    turned("M12 21V3M5 10l7-7 7 7", degrees, (12., 12.), 18., ink)
}

pub(super) fn chevron(t: f32, size: f32, ink: Color) -> El {
    if t == 0. { return icon(&icons::DOWN, size).color(ink); }
    turned("M6 9l6 6 6-6", 180. * t, (12., 12.), size, ink)
}

pub(super) fn curious(t: f32, ink: Color) -> El {
    let tilt = angle(432. * t, &[(0., 0.), (120., -9.), (276., 7.), (432., 0.)]);
    turned("M18 10a8 8 0 1 1-16 0 8 8 0 1 1 16 0M16 16l6 6", tilt, (12., 12.), 20., ink)
}

fn angle(ms: f32, keys: &[(f32, f32)]) -> f32 {
    for pair in keys.windows(2) {
        let [(a, left), (b, right)] = [pair[0], pair[1]];
        if ms <= b { return left + (right - left) * smooth((ms - a) / (b - a)); }
    }
    0.
}

pub(super) fn bell(s: &super::Startup, size: f32, ink: Color) -> El {
    let rotation = if let Some(t) = s.progress("last") {
        angle(312. * t, &[(0.,0.), (168.,0.), (228.,4.), (312.,0.)])
    } else if let Some(t) = s.progress("arrival").or_else(|| s.progress("stock-arrival")) {
        angle(480. * t, &[(0.,0.), (80.,10.), (180.,-8.), (280.,5.), (380.,-3.), (480.,0.)])
    } else { return icon(&icons::BELL, size).color(ink); };
    let bell = turned("M3 17q3-3 3-8a6 6 0 0 1 12 0q0 5 3 8zM10 21h4", rotation, (12.,3.), size, ink);
    if let Some(t) = s.progress("stock-arrival").filter(|t| *t < 0.75) {
        let tilt = angle(t * 480., &[(0.,0.), (100.,-7.), (220.,4.), (360.,0.)]);
        return bell.child(turned("M12 3L2 21h20L12 3M12 10v4M12 17v1", tilt,
            (12.,12.), 12., ink).absolute(-8., -4.));
    }
    bell
}
