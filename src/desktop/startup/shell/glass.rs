//! Shoppi web src/styles.css — app-canvas, glass-card and primary buttons.
use super::{El, col, theme::Palette};
use rune::{BackdropBlur, Color, Shadow};

pub(super) fn canvas(mut root: El, p: &Palette, w: f32, h: f32) -> El {
    if p.background.r < p.foreground.r {
        return root.fill(p.background);
    }
    root = root.fill(p.background).linear_gradient(
        165_f32.to_radians(),
        [
            (0., p.background.mix(p.card, 0.84)),
            (1., p.background.mix(p.primary, 0.05)),
        ],
    );
    let wide = [
        ([0.52, 0.38], [760., 520.], 0.06, 0.70),
        ([0.94, 0.02], [1020., 620.], 0.14, 0.68),
        ([0.08, -0.06], [920., 560.], 0.18, 0.68),
    ];
    let small = [
        ([0.96, 0.02], [620., 420.], 0.09, 0.68),
        ([0.10, -0.04], [560., 380.], 0.12, 0.68),
    ];
    for &(center, radius, alpha, end) in if w > 640. { &wide[..] } else { &small[..] } {
        root = root.child(col().absolute(0., 0.).size(w, h).inert().radial_gradient(
            center,
            radius,
            [(0., p.primary.alpha(alpha)), (end, p.primary.alpha(0.))],
        ));
    }
    root
}

pub(in crate::desktop::startup) fn card(el: El, p: &Palette) -> El {
    let dark = p.background.r < p.foreground.r;
    let el = el.radius(20.).box_shadow(Shadow {
        inset: true,
        y: 1.,
        color: Color::WHITE.alpha(if dark { 0.04 } else { 0.65 }),
        ..Shadow::default()
    });
    if dark {
        return el
            .fill(p.card)
            .border(1., p.border)
            .shadow(1., 2., Color::default().alpha(0.25));
    }
    // CSS rgb(21 61 45), decoded into Rune's linear sRGB.
    let ink = Color {
        r: 0.0075,
        g: 0.0467,
        b: 0.0262,
        a: 1.,
    };
    el.fill(p.card.alpha(0.60))
        .border(1., p.border.mix(p.card, 0.62))
        .backdrop_blur(BackdropBlur::new(14.).saturate(1.35))
        .shadow(1., 2., ink.alpha(0.06))
        .box_shadow(Shadow {
            y: 6.,
            blur: 16.,
            spread: -6.,
            color: ink.alpha(0.10),
            ..Shadow::default()
        })
        .box_shadow(Shadow {
            y: 28.,
            blur: 56.,
            spread: -20.,
            color: ink.alpha(0.28),
            ..Shadow::default()
        })
}

pub(in crate::desktop::startup) fn primary(el: El, p: &Palette) -> El {
    let dark = p.background.r < p.foreground.r;
    let ends = if dark {
        [p.primary, p.primary.mix(p.card, 0.16)]
    } else {
        [
            rune::oklch_mapped(0.5418, 0.12344, 161.76),
            rune::oklch_mapped(0.4512, 0.1316, 162.),
        ]
    };
    el.radius(20.)
        .linear_gradient(135_f32.to_radians(), [(0., ends[0]), (1., ends[1])])
        .box_shadow(Shadow {
            y: 4.,
            blur: 12.,
            spread: -4.,
            color: p.primary.alpha(if dark { 0.14 } else { 0.45 }),
            ..Shadow::default()
        })
}
