use gpui::{
    App, Bounds, Context, TitlebarOptions, Window, WindowBounds, WindowOptions, div, prelude::*,
    px, rgb, size,
};
use prometheia_library::{Library, Snapshot};
use std::path::PathBuf;

struct LibraryView {
    snapshot: Snapshot,
}

impl Render for LibraryView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let sidebar = div()
            .w(px(215.))
            .p_5()
            .flex_none()
            .bg(rgb(0xeff1f7))
            .child(div().text_lg().child("Prometheia"))
            .child(div().mt_5().text_color(rgb(0x2948b7)).child("Library"))
            .children(
                self.snapshot
                    .collections
                    .iter()
                    .map(|collection| div().mt_2().text_sm().child(collection.name.clone())),
            );
        let list = div()
            .id("catalog")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .children(self.snapshot.references.iter().take(150).map(|reference| {
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .py_2()
                    .border_b_1()
                    .border_color(rgb(0xeceef4))
                    .child(div().child(reference.title.clone()))
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(0x4d5364))
                            .child(reference.authors.join(", ")),
                    )
            }));
        let contents = div()
            .flex_grow(1.)
            .flex()
            .flex_col()
            .p_6()
            .child(
                div()
                    .flex_none()
                    .mb_5()
                    .child(div().text_xl().child("Library"))
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(0x4d5364))
                            .child(format!("{} references", self.snapshot.references.len())),
                    ),
            )
            .child(list);
        div()
            .w(px(1360.))
            .h(px(900.))
            .flex()
            .bg(rgb(0xffffff))
            .text_color(rgb(0x161923))
            .font_family("DejaVu Sans")
            .child(sidebar)
            .child(contents)
    }
}

fn main() {
    env_logger::init();
    let source = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .expect("A fixture library directory is required"),
    );
    let snapshot = Library::open(source).unwrap().snapshot().unwrap();
    println!("Loaded {} references", snapshot.references.len());
    gpui_platform::application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1360.), px(900.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Prometheia library probe".into()),
                    ..Default::default()
                }),
                is_resizable: false,
                ..Default::default()
            },
            |_, cx| cx.new(|_| LibraryView { snapshot }),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
