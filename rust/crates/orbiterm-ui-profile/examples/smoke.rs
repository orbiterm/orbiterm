#[path = "harness/mod.rs"]
mod harness;
use gpui::*;
fn main() {
    let out = std::env::args().nth(1).expect("out.png");
    harness::run(600.0, 300.0, |_, cx| cx.new(|_| Hello).into(), vec![(out, None)]);
}
struct Hello;
impl Render for Hello {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().p(px(20.0)).child("hello")
    }
}
