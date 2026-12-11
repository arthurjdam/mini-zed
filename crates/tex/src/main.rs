use std::time::Instant;

use gpui::{
    App, Bounds, Context, Render, Window, WindowBounds, WindowOptions, div, prelude::*, px, size,
};

struct DocumentWindow;

impl Render for DocumentWindow {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child("Tex")
    }
}

fn main() {
    let started_at = Instant::now();
    let measure_startup = std::env::args().any(|argument| argument == "--measure-startup");

    gpui_platform::application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(720.), px(540.)), cx);
        let open_window = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..WindowOptions::default()
            },
            |_, cx| cx.new(|_| DocumentWindow),
        );
        cx.spawn(async move |cx| {
            let result = open_window.await.and_then(|window| {
                window.update(cx, |_, window, _| {
                    if measure_startup {
                        window.on_next_frame(move |_, cx| {
                            println!("first_frame_ms={}", started_at.elapsed().as_millis());
                            cx.quit();
                        });
                    }
                })
            });
            if let Err(error) = result {
                eprintln!("failed to open window: {error:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.activate(true);
    });
}
