use super::*;
use gpui_component::{
    Disableable, Sizable,
    button::{Button, ButtonVariants},
    input::Input,
};

const BASE: u32 = 0x101419;
const PANEL: u32 = 0x171d24;
const EDGE: u32 = 0x2a333f;
const INK: u32 = 0xe6edf4;
const MUTED: u32 = 0x9caec2;
const MINT: u32 = 0x70e2bf;

fn row() -> Div {
    div().flex().items_center().gap_2()
}
fn column() -> Div {
    div().flex().flex_col().min_h_0().min_w_0()
}
fn muted(label: impl Into<SharedString>) -> Div {
    div().text_color(rgb(MUTED)).text_xs().child(label.into())
}
fn title(label: impl Into<SharedString>) -> Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_lg()
        .child(label.into())
}
fn fill() -> Div {
    div().flex_1().min_w_0()
}
fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    cx: &Context<Knife>,
    action: impl Fn(&mut Knife, &mut Window, &mut Context<Knife>) + 'static,
) -> Button {
    Button::new(id)
        .small()
        .label(label)
        .on_click(cx.listener(move |s, _, w, cx| {
            if !s.busy {
                action(s, w, cx);
                cx.notify()
            }
        }))
}
impl Knife {
    fn banner(&self, cx: &Context<Self>) -> Div {
        row()
            .h(px(66.))
            .flex_shrink_0()
            .px_5()
            .bg(rgb(PANEL))
            .border_b_1()
            .border_color(rgb(EDGE))
            .child(
                div()
                    .rounded_md()
                    .px_2()
                    .py_1()
                    .bg(rgb(MINT))
                    .text_color(rgb(BASE))
                    .font_weight(FontWeight::BOLD)
                    .child("K/"),
            )
            .child(title("git-knife").mr_5())
            .child(fill().child(Input::new(&self.path).disabled(self.busy)))
            .child(button("browse", "Browse…", cx, Self::browse).disabled(self.busy))
            .child(
                button("open", "Open", cx, |s, w, cx| {
                    s.open(s.path.read(cx).value().to_string(), None, false, w, cx)
                })
                .primary()
                .disabled(self.busy),
            )
    }
}
impl Render for Knife {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = if self.busy {
            column()
                .flex_1()
                .justify_center()
                .items_center()
                .child(title(self.status.clone()))
        } else if let Some(h) = &self.history {
            column()
                .p_4()
                .gap_2()
                .child(title(h.repo.branch.clone()))
                .child(muted(h.repo.path.clone()))
                .child(format!("Commits loaded: {}", h.rows.len()))
        } else {
            column()
                .flex_1()
                .justify_center()
                .items_center()
                .gap_4()
                .child(
                    div()
                        .text_3xl()
                        .font_weight(FontWeight::BOLD)
                        .child("Commit history"),
                )
                .child(muted("Select a folder to view the history."))
                .child(button("choose", "Select folder", cx, Self::browse).primary())
        };
        column()
            .size_full()
            .text_sm()
            .text_color(rgb(INK))
            .bg(rgb(BASE))
            .child(self.banner(cx))
            .child(body)
            .child(
                row()
                    .min_h(px(38.))
                    .px_4()
                    .py_2()
                    .bg(rgb(PANEL))
                    .border_t_1()
                    .border_color(rgb(EDGE))
                    .child(
                        muted(self.status.clone())
                            .flex_1()
                            .text_color(rgb(if self.error { 0xff9999 } else { MUTED })),
                    )
                    .child(muted("LOCAL").text_color(rgb(MINT))),
            )
    }
}
