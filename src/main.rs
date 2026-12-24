use rune::{AppSpec, Cx, El, col, text, tok};

fn view(_: &(), _: &mut Cx<()>) -> El {
    let theme = tok::theme(false);
    col()
        .w_full()
        .h_full()
        .center()
        .fill(theme.bg)
        .child(text("Shoppi").font(tok::type_::TITLE).color(theme.text))
}

fn main() {
    rune::run(AppSpec::new("Shoppi", (640.0, 400.0), || (), view));
}
