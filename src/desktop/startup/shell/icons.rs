use rune::Icon;

macro_rules! glyph {
    ($name:ident, $data:ident, $path:literal) => {
        pub(super) const $data: &str = $path;
        glyph!($name, $path);
    };
    ($name:ident, $path:literal) => {
        pub(in crate::desktop::startup) const $name: Icon = Icon::svg(stringify!($name), concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" stroke="currentColor" fill="none" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"><path d=""#,
            $path, r#""/></svg>"#
        ));
    };
}

glyph!(CROSS, "M6 6l12 12M18 6L6 18");
glyph!(DOWN, "M6 9l6 6 6-6");
glyph!(PLUS, "M5 12h14M12 5v14");
glyph!(TICK, "M4 12l5 5L20 6");
glyph!(
    CAMERA,
    "M3 6h4l2-3h6l2 3h4v14H3zM16 13a4 4 0 1 1-8 0 4 4 0 1 1 8 0"
);
glyph!(PRINT, "M6 8V3h12v5M6 17H3V8h18v9h-3M6 14h12v7H6zM17 11h1");
glyph!(CHAT, "M3 3h18v15H8l-5 4z");
glyph!(INCOMING, "M19 5L5 19M5 7v12h12");
glyph!(OUTGOING, "M5 19L19 5M7 5h12v12");
glyph!(EDIT, "M4 16l12-12 4 4-12 12-5 1zM13 7l4 4");
glyph!(ARCHIVE, "M3 3h18v5H3zM5 8v12h14V8M10 12h4");
glyph!(
    EMPTY,
    "M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0M9 9l6 6M9 15l6-6"
);
glyph!(
    CHECK,
    "M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0M7 12l3 3 7-7"
);
glyph!(ALERT, "M12 3L2 21h20L12 3M12 10v4M12 17v1");
glyph!(
    MODE,
    "M12 2a10 10 0 1 0 0 20a10 10 0 1 0 0-20M12 2v20M12 6l4 4M12 11l5 5M12 16l2 2"
);
glyph!(HOME, "M3 3h7v9H3zM14 3h7v5h-7zM3 16h7v5H3zM14 12h7v9h-7z");
glyph!(
    RECEIPT,
    "M5 22V2l3 2 4-2 4 2 3-2v20l-3-2-4 2-4-2zM9 9h6M9 14h4"
);
glyph!(
    PEOPLE,
    "M12 8a4 4 0 1 1-8 0 4 4 0 1 1 8 0M2 21v-2q0-4 6-4t6 4v2M16 4a4 4 0 0 1 0 8m1 3q5 0 5 6"
);
glyph!(CALENDAR, "M4 5h16v16H4zM8 3v4m8-4v4M4 11h16m-12 5h2");
glyph!(BOOK, "M20 3H7Q4 3 4 6v13q0-2 3-2h13zM4 19q0 2 3 2h13M9 8h6");
glyph!(BOX, "M12 2l9 5v10l-9 5-9-5V7zM3 7l9 5 9-5M12 12v10M8 5l8 4");
glyph!(
    TRUCK,
    "M3 17V5h12v12H9m6-9h4l3 5v4h-1M9 18a3 3 0 1 1-6 0 3 3 0 1 1 6 0m12 0a3 3 0 1 1-6 0 3 3 0 1 1 6 0"
);
glyph!(
    CART,
    "M2 3h3l3 12h11l3-9H6M10 20a1 1 0 1 1-2 0 1 1 0 1 1 2 0m9 0a1 1 0 1 1-2 0 1 1 0 1 1 2 0"
);
glyph!(UPLOAD, "M12 16V3m-5 5 5-5 5 5M3 15v6h18v-6");
glyph!(
    SETTINGS,
    "M3 7h4m4 0h10M3 17h10m4 0h4M7 5h4v4H7zM13 15h4v4h-4z"
);
glyph!(
    HELP,
    "M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M9 9a3 3 0 1 1 4 3q-1 0-1 2m0 3h.01"
);
glyph!(EXIT, "M10 3H4v18h6m-1-9h12m-5-5 5 5-5 5");
glyph!(KEY, KEY_PATH, "M12 14a5 5 0 1 1-2-2L20 2l2 2-3 3 1 1-3 3-1-1z");
glyph!(MENU, "M3 4h18v16H3zM9 4v16");
glyph!(BELL, "M3 17q3-3 3-8a6 6 0 0 1 12 0q0 5 3 8zM10 21h4");
glyph!(REFRESH, REFRESH_PATH, "M20 10a8 8 0 1 0 0 5M20 4v6h-6");
glyph!(
    CLIPBOARD,
    "M9 5H6a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2h-3M9 2h6v4H9zM8 11h.1M12 11h4M8 16h.1M12 16h4"
);
glyph!(
    XML,
    "M14 2H6a2 2 0 0 0-2 2v9m0 7v1m10-19 6 6v12a2 2 0 0 1-2 2h-4M14 2v6h6M6 15l-3 3 3 3m4-6 3 3-3 3"
);
glyph!(
    COMBINE,
    "M3 3h7v7H3zM14 14h7v7h-7zM14 3h2v7h-2m5-7h2v7h-2M6 14v3h5m-3-3 3 3-3 3"
);
glyph!(PLAY, "M5 3l15 9-15 9z");
glyph!(
    STORE,
    "M3 10v10h18V10M2 9l3-6h14l3 6q-2 5-5 1-3 4-5 0-3 4-5 0-3 4-5-1M9 20v-6h6v6"
);
glyph!(CARD, "M2 5h20v14H2zM2 10h20");
glyph!(SAVE, "M4 3h13l4 4v14H3V3zM8 3v6h8V3M8 21v-8h8v8");
glyph!(TRASH, "M3 6h18M9 6V3h6v3m-10 0 1 15h12l1-15M10 10v7m4-7v7");
glyph!(
    DATABASE,
    "M3 6a9 3 0 1 0 18 0 9 3 0 1 0-18 0v12a9 3 0 0 0 18 0V6M3 12a9 3 0 0 0 18 0"
);
glyph!(LENS, "M18 10a8 8 0 1 1-16 0 8 8 0 1 1 16 0M16 16l6 6");
glyph!(
    SLIDERS,
    "M3 7h1m6 0h11M3 17h11m6 0h1M10 7a3 3 0 1 1-6 0 3 3 0 1 1 6 0M20 17a3 3 0 1 1-6 0 3 3 0 1 1 6 0"
);
glyph!(ARROWS, "M4 6h16m-4-4 4 4-4 4M20 18H4m4 4-4-4 4-4");
// Lucide Settings (ISC), as used in the command palette.
glyph!(
    GEAR,
    "M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915 M15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0"
);
glyph!(
    USER_PLUS,
    "M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2 M13 7a4 4 0 1 1-8 0 4 4 0 1 1 8 0M19 8v6M16 11h6"
);
glyph!(
    SHIELD_CHECK,
    "M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z M9 12l2 2 4-4"
);
