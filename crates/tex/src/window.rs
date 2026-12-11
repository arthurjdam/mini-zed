use std::sync::Arc;

use gpui::{
    App, AppContext as _, Context, Entity, TitlebarOptions, Window, WindowKind, WindowOptions,
    actions, px,
};
use language::LanguageRegistry;
use settings::Settings as _;
use theme::ActiveTheme as _;
use uuid::Uuid;
use workspace::{CloseWindow, MultiWorkspace, Pane, Workspace, WorkspaceSettings, pane};

actions!(
    tex,
    [
        /// Minimizes the current window.
        Minimize,
        /// Zooms the current window.
        Zoom,
        /// Toggles full screen for the current window.
        ToggleFullScreen,
    ]
);

pub fn build_window_options(display_uuid: Option<Uuid>, cx: &mut App) -> WindowOptions {
    let display = display_uuid.and_then(|uuid| {
        cx.displays()
            .into_iter()
            .find(|display| display.uuid().ok() == Some(uuid))
    });
    let window_decorations = match WorkspaceSettings::get_global(cx).window_decorations {
        settings::WindowDecorations::Server => gpui::WindowDecorations::Server,
        settings::WindowDecorations::Client => gpui::WindowDecorations::Client,
    };

    WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: None,
            appears_transparent: false,
            traffic_light_position: None,
        }),
        window_bounds: None,
        focus: false,
        show: false,
        kind: WindowKind::Normal,
        is_movable: true,
        display_id: display.map(|display| display.id()),
        window_background: cx.theme().window_background_appearance(),
        app_id: Some("dev.tex.Tex".to_owned()),
        window_decorations: Some(window_decorations),
        window_min_size: Some(gpui::Size {
            width: px(240.0),
            height: px(160.0),
        }),
        use_display_p3: WorkspaceSettings::get_global(cx).use_display_p3,
        ..Default::default()
    }
}

pub fn init(cx: &mut App) {
    cx.observe_new(|_: &mut MultiWorkspace, window, cx| {
        let Some(window) = window else {
            return;
        };
        let multi_workspace = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            multi_workspace
                .update(cx, |multi_workspace, cx| {
                    // Closing is asynchronous so unsaved documents can prompt first.
                    multi_workspace.close_window(&CloseWindow, window, cx);
                    false
                })
                .unwrap_or(true)
        });
    })
    .detach();

    cx.observe_new(|workspace: &mut Workspace, window, cx| {
        let Some(window) = window else {
            return;
        };

        let languages = workspace.app_state().languages.clone();
        let center_pane = workspace.active_pane().clone();
        initialize_pane(&center_pane, languages.clone(), window, cx);
        let workspace_handle = cx.entity();
        cx.subscribe_in(&workspace_handle, window, move |_, _, event, window, cx| {
            if let workspace::Event::PaneAdded(pane) = event {
                initialize_pane(pane, languages.clone(), window, cx);
            }
        })
        .detach();

        let cursor_position =
            cx.new(|_| go_to_line::cursor_position::CursorPosition::new(workspace));
        let active_buffer_language =
            cx.new(|_| language_selector::ActiveBufferLanguage::new(workspace));
        let vim_mode_indicator = cx.new(|cx| vim::ModeIndicator::new(window, cx));
        workspace.status_bar().update(cx, |status_bar, cx| {
            status_bar.add_right_item(active_buffer_language, window, cx);
            status_bar.add_right_item(cursor_position, window, cx);
            status_bar.add_right_item(vim_mode_indicator, window, cx);
        });

        workspace
            .register_action(|_, _: &Minimize, window, _| window.minimize_window())
            .register_action(|_, _: &Zoom, window, _| window.zoom_window())
            .register_action(|_, _: &ToggleFullScreen, window, _| window.toggle_fullscreen());
    })
    .detach();
}

fn initialize_pane(
    pane: &Entity<Pane>,
    languages: Arc<LanguageRegistry>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    pane.update(cx, |pane, cx| {
        pane.toolbar().update(cx, |toolbar, cx| {
            let buffer_search_bar =
                cx.new(|cx| search::BufferSearchBar::new(Some(languages), window, cx));
            toolbar.add_item(buffer_search_bar, window, cx);
        });
    });
    // A Tex window shows one document, so closing it (⌘W on the item, vim's `:q`)
    // closes the window instead of leaving it empty.
    cx.subscribe_in(pane, window, |_, pane, event, window, cx| {
        if matches!(event, pane::Event::RemovedItem { .. }) {
            let pane = pane.downgrade();
            window.defer(cx, move |window, cx| {
                let is_empty = pane
                    .read_with(cx, |pane, _| pane.items_len() == 0)
                    .unwrap_or(false);
                if is_empty {
                    window.dispatch_action(Box::new(CloseWindow), cx);
                }
            });
        }
    })
    .detach();
}
