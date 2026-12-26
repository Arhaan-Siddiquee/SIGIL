use gpui::{App, AppContext, Context, Window, WindowOptions, div, prelude::*};
struct Probe;
impl Render for Probe {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child("Latin • العربية • नमस्ते • 🦀")
    }
}
fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        cx.open_window(WindowOptions::default(), |_,cx| cx.new(|_| Probe)).detach_and_log_err(cx);
        cx.activate(true);
    });
}
