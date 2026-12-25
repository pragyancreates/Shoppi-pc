use rune::{AppSpec, Color, Cx, Family, TextStyle, oklch_mapped};
use std::sync::LazyLock;

pub const RADIUS: f32 = 12.0;
pub const BODY: TextStyle = TextStyle::new(14.0, 400.0);
pub const FIGURE: TextStyle = BODY.family(Family::Named("Geist Mono"));
pub const TITLE: TextStyle = TextStyle::new(24.0, 600.0);
pub const DISPLAY: TextStyle = TextStyle::new(36.0, 500.0).family(Family::Named("Fraunces"));
pub const SEARCH: rune::Icon = rune::Icon::svg("search", include_str!("../../assets/search.svg"));

pub fn fonts<S>(spec: &mut AppSpec<S>) {
    spec.fonts = &[
        include_bytes!("../../assets/fonts/Geist.ttf"),
        include_bytes!("../../assets/fonts/GeistMono.ttf"),
        include_bytes!("../../assets/fonts/Fraunces.ttf"),
        include_bytes!("../../assets/fonts/Fraunces-Italic.ttf"),
    ];
    spec.families = ("Geist", "Geist Mono");
}

macro_rules! palette {
    ($($name:ident: $light:expr, $dark:expr;)+) => {
        // Retain the complete website vocabulary, including future chart and stock screens.
        #[allow(dead_code)]
        pub struct Palette { $(pub $name: Color,)+ }

        impl Palette {
            fn new(dark: bool) -> Self {
                Self { $($name: {
                    let (l, c, h) = if dark { $dark } else { $light };
                    oklch_mapped(l, c, h)
                },)+ }
            }
        }

        #[test]
        fn every_semantic_color_is_in_display_gamut() {
            for p in [palette(false), palette(true)] {
                $(for channel in [p.$name.r, p.$name.g, p.$name.b] {
                    assert!((0.0..=1.0).contains(&channel), stringify!($name));
                })+
            }
        }
    };
}

include!("colors.rs");

pub fn palette(dark: bool) -> &'static Palette {
    static LIGHT: LazyLock<Palette> = LazyLock::new(|| Palette::new(false));
    static DARK: LazyLock<Palette> = LazyLock::new(|| Palette::new(true));
    if dark { &DARK } else { &LIGHT }
}

pub fn apply<S>(cx: &mut Cx<S>, dark: bool) -> &'static Palette {
    let p = palette(dark);
    cx.foreground(p.foreground);
    cx.focus_ring(2.0, 2.0, p.ring);
    p
}
