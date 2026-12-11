mod keymaps;
mod languages;
mod menus;
mod recent_documents;
mod window;

use std::{
    borrow::Cow,
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Instant,
};

use anyhow::Context as _;
use assets::Assets;
use client::{Client, UserStore};
use db::kvp::KeyValueStore;
use editor::Editor;
use fs::{Fs, RealFs};
use futures::{StreamExt as _, channel::mpsc};
use gpui::{
    Action, App, AppContext as _, AsyncApp, PromptLevel, Task, TaskExt as _, UpdateGlobal as _,
    WindowHandle, actions,
};
use language::LanguageRegistry;
use schemars::JsonSchema;
use serde::Deserialize;
use session::{AppSession, Session};
use settings::{Settings as _, SettingsStore};
use theme::{ActiveTheme as _, GlobalTheme, ThemeRegistry};
use util::ResultExt as _;
use workspace::{
    AppState, MultiWorkspace, OpenMode, OpenOptions, WorkspaceMatching, WorkspaceSettings,
    WorkspaceStore,
};

actions!(
    tex,
    [
        /// Opens a new window with an untitled document.
        NewDocument,
        /// Chooses files with the system dialog and opens each in its own window.
        Open,
        /// Empties the File > Open Recent menu.
        ClearRecentDocuments,
        /// Opens the user settings file in its own window.
        OpenSettings,
        /// Opens the user key bindings file in its own window.
        OpenKeymap,
        /// Shows the default settings.
        OpenDefaultSettings,
        /// Shows the default key bindings.
        OpenDefaultKeymap,
        /// Activates the next document window.
        CycleWindows,
        /// Activates the previous document window.
        CycleWindowsBackward,
        /// Reopens the most recently closed document.
        ReopenClosedWindow,
        /// Hides Tex.
        Hide,
        /// Hides all other applications.
        HideOthers,
        /// Shows all applications.
        ShowAll,
    ]
);

/// Brings the document window with the given id to the front.
#[derive(Clone, PartialEq, Deserialize, JsonSchema, Action)]
#[action(namespace = tex)]
#[serde(deny_unknown_fields)]
pub struct ActivateWindow {
    pub window_id: u64,
}

/// Opens a recently used document, or brings its window forward.
#[derive(Clone, PartialEq, Deserialize, JsonSchema, Action)]
#[action(namespace = tex)]
#[serde(deny_unknown_fields)]
pub struct OpenRecentDocument {
    pub path: PathBuf,
}

/// Paths of closed documents, most recent last.
#[derive(Default)]
struct ClosedDocuments(Vec<PathBuf>);

impl gpui::Global for ClosedDocuments {}

struct Args {
    measure_startup: bool,
    /// Project code captures a login shell's environment by running this binary with
    /// `--printenv` inside that shell.
    print_environment: bool,
    paths: Vec<PathBuf>,
}

impl Args {
    fn parse() -> Self {
        let mut measure_startup = false;
        let mut print_environment = false;
        let mut paths = Vec::new();
        for argument in std::env::args_os().skip(1) {
            if argument == "--measure-startup" {
                measure_startup = true;
            } else if argument == "--printenv" {
                print_environment = true;
            } else {
                paths.push(PathBuf::from(argument));
            }
        }
        Self {
            measure_startup,
            print_environment,
            paths,
        }
    }
}

fn main() {
    // Measured from `main`, so process launch and dynamic loading are not included.
    let started_at = Instant::now();
    let args = Args::parse();
    if args.print_environment {
        util::shell_env::print_env();
        return;
    }

    for directory in [
        paths::config_dir(),
        paths::database_dir(),
        paths::logs_dir(),
    ] {
        if let Err(error) = std::fs::create_dir_all(directory) {
            eprintln!("Tex could not create {}: {error}", directory.display());
            std::process::exit(1);
        }
    }

    zlog::init();
    if std::io::IsTerminal::is_terminal(&std::io::stdout()) {
        zlog::init_output_stdout();
    } else if let Err(error) =
        zlog::init_output_file(paths::log_file(), Some(paths::old_log_file()))
    {
        eprintln!("Could not open log file: {error}");
        zlog::init_output_stdout();
    }

    let app = gpui_platform::application().with_assets(Assets);
    let fs: Arc<dyn Fs> = RealFs::new(None, app.background_executor());
    let (user_keymap_rx, user_keymap_watcher) = settings::watch_config_file(
        &app.background_executor(),
        fs.clone(),
        paths::keymap_file().clone(),
    );

    let app_db = db::AppDatabase::new();
    let session = app.background_executor().spawn(Session::new(
        uuid::Uuid::new_v4().to_string(),
        KeyValueStore::from_app_db(&app_db),
    ));

    let (open_paths_tx, mut open_paths_rx) = mpsc::unbounded::<Vec<PathBuf>>();
    app.on_open_urls(move |urls| {
        let paths = urls
            .iter()
            .filter_map(|url| url::Url::parse(url).ok()?.to_file_path().ok())
            .collect::<Vec<_>>();
        open_paths_tx.unbounded_send(paths).log_err();
    });
    app.on_reopen(|cx| {
        if cx.windows().is_empty() {
            new_document(cx).detach_and_log_err(cx);
        }
    });

    app.run(move |cx| {
        cx.set_global(app_db);
        menu::init();
        zed_actions::init();
        release_channel::init(
            semver::Version::parse(env!("CARGO_PKG_VERSION"))
                .unwrap_or(semver::Version::new(0, 0, 0)),
            cx,
        );

        settings::init(cx);
        SettingsStore::update_global(cx, |store, cx| {
            store
                .set_default_settings_with_overrides(
                    &settings::default_settings(),
                    &settings::tex_default_settings(),
                    cx,
                )
                .context("failed to load Tex's default settings")
                .log_err();
            store.watch_settings_files(fs.clone(), cx, |_, result, _| {
                if let settings::ParseStatus::Failed { error } = result.parse_status {
                    log::error!("failed to load settings: {error}");
                }
            });
        });
        <dyn Fs>::set_global(fs.clone(), cx);

        let client = Client::production(cx);
        let languages = Arc::new(LanguageRegistry::new(cx.background_executor().clone()));
        languages::init(&languages);
        let user_store = cx.new(|cx| UserStore::new(client.clone(), cx));
        let workspace_store = cx.new(|cx| WorkspaceStore::new(client.clone(), cx));
        Client::set_global(client.clone(), cx);
        project::Project::init(&client, cx);

        let session = cx.foreground_executor().block_on(session);
        let app_session = cx.new(|cx| AppSession::new(session, cx));
        let app_state = Arc::new(AppState {
            managed_resources: AppState::create_managed_resources(fs.clone(), cx),
            languages: languages.clone(),
            client,
            user_store,
            workspace_store,
            fs: fs.clone(),
            build_window_options: window::build_window_options,
            session: app_session,
        });
        AppState::set_global(app_state.clone(), cx);

        theme_settings::init(theme::LoadThemes::All(Box::new(Assets)), cx);
        load_embedded_fonts(cx);
        load_user_themes(fs.clone(), cx);

        editor::init(cx);
        workspace::init(app_state.clone(), cx);
        go_to_line::init(cx);
        search::init(cx);
        vim::init(cx);
        command_palette::init(cx);
        theme_selector::init(cx);
        language_selector::init(cx);

        languages.set_theme(cx.theme().clone());
        cx.observe_global::<GlobalTheme>(move |cx| languages.set_theme(cx.theme().clone()))
            .detach();

        keymaps::init(user_keymap_rx, user_keymap_watcher, cx);
        window::init(cx);
        register_app_actions(cx);
        recent_documents::init(cx);
        watch_windows(cx);
        menus::set_menus(cx);
        cx.activate(true);

        cx.spawn({
            let paths = args.paths;
            async move |cx| {
                let mut paths = paths;
                // On macOS, files that launched Tex arrive as an open request instead of arguments.
                if let Ok(requested_paths) = open_paths_rx.try_recv() {
                    paths.extend(requested_paths);
                }
                // Startup measurements time a fresh document, not the previous session.
                let restored = !args.measure_startup
                    && restore_last_session(app_state.clone(), cx)
                        .await
                        .log_err()
                        .unwrap_or(false);
                if !paths.is_empty() {
                    open_documents(paths, app_state.clone(), cx).await.log_err();
                } else if !restored {
                    cx.update(new_document).await.log_err();
                }
                if args.measure_startup {
                    report_first_frame(started_at, cx);
                }
                while let Some(paths) = open_paths_rx.next().await {
                    open_documents(paths, app_state.clone(), cx).await.log_err();
                }
            }
        })
        .detach();
    });
}

fn report_first_frame(started_at: Instant, cx: &mut AsyncApp) {
    cx.update(|cx| {
        let Some(window) = cx.active_window().or_else(|| cx.windows().first().copied()) else {
            log::error!("no window to measure startup with");
            cx.quit();
            return;
        };
        window
            .update(cx, |_, window, _| {
                window.on_next_frame(move |_, cx| {
                    println!("first_frame_ms={}", started_at.elapsed().as_millis());
                    cx.quit();
                });
            })
            .log_err();
    });
}

fn register_app_actions(cx: &mut App) {
    cx.on_action(|_: &NewDocument, cx| new_document(cx).detach_and_log_err(cx))
        .on_action(|_: &Open, cx| {
            let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: true,
                prompt: None,
            });
            let app_state = AppState::global(cx);
            cx.spawn(async move |cx| {
                let Some(paths) = paths
                    .await
                    .context("open dialog closed without an answer")??
                else {
                    return Ok(());
                };
                open_documents(paths, app_state, cx).await
            })
            .detach_and_log_err(cx);
        })
        .on_action(|_: &OpenSettings, cx| {
            open_config_file(
                paths::settings_file(),
                settings::initial_user_settings_content(),
                cx,
            )
        })
        .on_action(|_: &OpenKeymap, cx| {
            open_config_file(paths::keymap_file(), settings::initial_keymap_content(), cx)
        })
        .on_action(|_: &OpenDefaultSettings, cx| {
            open_read_only_document(default_settings_document(), "Default Settings", "JSONC", cx)
        })
        .on_action(|_: &OpenDefaultKeymap, cx| {
            open_read_only_document(
                settings::default_keymap().into_owned(),
                "Default Key Bindings",
                "JSONC",
                cx,
            )
        })
        .on_action(|_: &CycleWindows, cx| cycle_windows(true, cx))
        .on_action(|_: &CycleWindowsBackward, cx| cycle_windows(false, cx))
        .on_action(|action: &ActivateWindow, cx| {
            let window_id = gpui::WindowId::from(action.window_id);
            if let Some(window) = cx
                .windows()
                .into_iter()
                .find(|window| window.window_id() == window_id)
            {
                window
                    .update(cx, |_, window, _| window.activate_window())
                    .log_err();
            }
        })
        .on_action(|action: &OpenRecentDocument, cx| {
            let app_state = AppState::global(cx);
            let path = action.path.clone();
            cx.spawn(async move |cx| open_documents(vec![path], app_state, cx).await)
                .detach_and_log_err(cx);
        })
        .on_action(|_: &ClearRecentDocuments, cx| recent_documents::clear(cx))
        .on_action(|_: &ReopenClosedWindow, cx| {
            let Some(path) = cx.default_global::<ClosedDocuments>().0.pop() else {
                return;
            };
            let app_state = AppState::global(cx);
            cx.spawn(async move |cx| open_documents(vec![path], app_state, cx).await)
                .detach_and_log_err(cx);
        })
        .on_action(|_: &zed_actions::Quit, cx| quit(cx))
        .on_action(|_: &zed_actions::IncreaseBufferFontSize, cx| {
            theme_settings::increase_buffer_font_size(cx)
        })
        .on_action(|_: &zed_actions::DecreaseBufferFontSize, cx| {
            theme_settings::decrease_buffer_font_size(cx)
        })
        .on_action(|_: &zed_actions::ResetBufferFontSize, cx| {
            theme_settings::reset_buffer_font_size(cx)
        });

    #[cfg(target_os = "macos")]
    cx.on_action(|_: &Hide, cx| cx.hide())
        .on_action(|_: &HideOthers, cx| cx.hide_other_apps())
        .on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
}

/// Keeps the Window menu's document list, the closed-document history and the
/// system's recent documents current.
fn watch_windows(cx: &mut App) {
    cx.observe_new(|_: &mut workspace::Workspace, window, cx| {
        let Some(window) = window else {
            return;
        };
        cx.defer(menus::set_menus);
        let workspace_handle = cx.entity();
        // Remembered here because the document's item is already gone when a window
        // closes after its document was closed.
        let document = Rc::new(RefCell::new(None::<PathBuf>));
        cx.subscribe_in(&workspace_handle, window, {
            let document = document.clone();
            move |workspace, _, event, _, cx| {
                if matches!(
                    event,
                    workspace::Event::ItemAdded { .. }
                        | workspace::Event::ActiveItemChanged
                        | workspace::Event::UserSavedItem { .. }
                ) {
                    if let Some(path) = document_path(workspace, cx) {
                        recent_documents::add(&path, cx);
                        document.replace(Some(path));
                    }
                    cx.defer(menus::set_menus);
                }
            }
        })
        .detach();
        cx.on_release(move |_, cx| {
            if let Some(path) = document.take() {
                let closed = &mut cx.default_global::<ClosedDocuments>().0;
                closed.retain(|closed_path| closed_path != &path);
                closed.push(path);
            }
        })
        .detach();
    })
    .detach();

    cx.on_window_closed(|cx, _| menus::set_menus(cx)).detach();
}

fn document_path(workspace: &workspace::Workspace, cx: &App) -> Option<PathBuf> {
    let item = workspace.active_item(cx)?;
    let project_path = item.project_path(cx)?;
    workspace
        .project()
        .read(cx)
        .absolute_path(&project_path, cx)
}

fn cycle_windows(forward: bool, cx: &mut App) {
    let mut windows = cx
        .windows()
        .into_iter()
        .filter(|window| window.downcast::<MultiWorkspace>().is_some())
        .collect::<Vec<_>>();
    windows.sort_by_key(|window| window.window_id().as_u64());
    let Some(active_index) = cx
        .active_window()
        .and_then(|active| windows.iter().position(|window| *window == active))
    else {
        return;
    };
    let count = windows.len();
    let next_index = if forward {
        (active_index + 1) % count
    } else {
        (active_index + count - 1) % count
    };
    if let Some(window) = windows.get(next_index) {
        window
            .update(cx, |_, window, _| window.activate_window())
            .log_err();
    }
}

fn new_document(cx: &mut App) -> Task<anyhow::Result<()>> {
    let app_state = AppState::global(cx);
    workspace::open_new(
        new_window_options(),
        app_state,
        cx,
        |workspace, window, cx| Editor::new_file(workspace, &Default::default(), window, cx),
    )
}

/// Zed's defaults, preceded by Tex's overrides as comments since Tex's take precedence.
fn default_settings_document() -> String {
    let mut document = String::new();
    for line in settings::tex_default_settings().lines() {
        document.push_str("// ");
        document.push_str(line);
        document.push('\n');
    }
    document.push('\n');
    document.push_str(&settings::default_settings());
    document
}

fn new_window_options() -> OpenOptions {
    OpenOptions {
        open_mode: OpenMode::NewWindow,
        add_dirs_to_sidebar: false,
        ..OpenOptions::default()
    }
}

/// Opens each file in its own window, or brings its window forward if it is already open.
/// Files that can't be opened are reported together, without stopping the others.
async fn open_documents(
    paths: Vec<PathBuf>,
    app_state: Arc<AppState>,
    cx: &mut AsyncApp,
) -> anyhow::Result<()> {
    let mut failures = Vec::new();
    for path in paths {
        if let Err(error) = open_document(&path, &app_state, cx).await {
            failures.push(format!("{}: {error:#}", path.display()));
        }
    }
    if failures.is_empty() {
        return Ok(());
    }
    let message = failures.join("\n");
    show_error("Tex couldn't open some files", message.clone(), cx);
    Err(anyhow::anyhow!(message))
}

async fn open_document(
    path: &Path,
    app_state: &Arc<AppState>,
    cx: &mut AsyncApp,
) -> anyhow::Result<()> {
    let path = std::path::absolute(path)?;
    if app_state.fs.is_dir(&path).await {
        anyhow::bail!("Tex opens files, not folders");
    }
    let result = cx
        .update(|cx| {
            workspace::open_paths(
                std::slice::from_ref(&path),
                app_state.clone(),
                OpenOptions {
                    workspace_matching: WorkspaceMatching::MatchExact,
                    ..new_window_options()
                },
                cx,
            )
        })
        .await?;
    result
        .window
        .update(cx, |_, window, _| window.activate_window())
        .log_err();
    Ok(())
}

/// Shows an alert on the active window, or logs the error when there is no window.
fn show_error(title: &'static str, detail: String, cx: &mut AsyncApp) {
    cx.update(|cx| {
        let Some(window) = cx
            .active_window()
            .or_else(|| cx.windows().into_iter().next())
        else {
            log::error!("{title}: {detail}");
            return;
        };
        window
            .update(cx, |_, window, cx| {
                let answer = window.prompt(PromptLevel::Warning, title, Some(&detail), &["OK"], cx);
                cx.background_spawn(async move { answer.await.ok() })
                    .detach();
            })
            .log_err();
    });
}

async fn restore_last_session(app_state: Arc<AppState>, cx: &mut AsyncApp) -> anyhow::Result<bool> {
    let (restore_on_startup, db) = cx.update(|cx| {
        (
            WorkspaceSettings::get_global(cx).restore_on_startup,
            workspace::WorkspaceDb::global(cx),
        )
    });
    if !matches!(
        restore_on_startup,
        workspace::RestoreOnStartupBehavior::LastSession
    ) {
        return Ok(false);
    }
    let (last_session_id, window_stack) = cx.update(|cx| {
        let session = app_state.session.read(cx);
        (
            session.last_session_id().map(|id| id.to_string()),
            session.last_session_window_stack(),
        )
    });
    let Some(last_session_id) = last_session_id else {
        return Ok(false);
    };
    let ordered = window_stack.is_some();
    let Some(mut locations) = workspace::last_session_workspace_locations(
        &db,
        &last_session_id,
        window_stack,
        app_state.fs.as_ref(),
    )
    .await
    .filter(|locations| !locations.is_empty()) else {
        return Ok(false);
    };
    // Windows are listed front to back, so open the frontmost one last.
    if ordered {
        locations.reverse();
    }

    let multi_workspaces =
        cx.update(|cx| workspace::read_serialized_multi_workspaces(locations, cx));
    let mut restored_any = false;
    for multi_workspace in multi_workspaces {
        match workspace::restore_multiworkspace(multi_workspace, app_state.clone(), cx).await {
            Ok(window) => {
                restored_any = true;
                // An untitled document that was never edited isn't saved with the session,
                // so its window comes back without one.
                window
                    .update(cx, |multi_workspace, window, cx| {
                        multi_workspace.workspace().update(cx, |workspace, cx| {
                            if workspace.active_pane().read(cx).items_len() == 0 {
                                Editor::new_file(workspace, &Default::default(), window, cx);
                            }
                        })
                    })
                    .log_err();
            }
            Err(error) => log::error!("failed to restore a window: {error:#}"),
        }
    }
    Ok(restored_any && cx.update(|cx| !cx.windows().is_empty()))
}

fn quit(cx: &mut App) {
    cx.spawn(async move |cx| {
        let windows: Vec<WindowHandle<MultiWorkspace>> = cx.update(|cx| {
            cx.windows()
                .into_iter()
                .filter_map(|window| window.downcast::<MultiWorkspace>())
                .collect()
        });
        if workspace::prepare_windows_to_quit(&windows, cx).await {
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
}

fn open_config_file(path: &'static Path, initial_content: Cow<'static, str>, cx: &mut App) {
    let app_state = AppState::global(cx);
    cx.spawn(async move |cx| {
        let fs = app_state.fs.clone();
        if !fs.is_file(path).await {
            if let Some(parent) = path.parent() {
                fs.create_dir(parent).await?;
            }
            fs.atomic_write(path.to_path_buf(), initial_content.into_owned())
                .await
                .with_context(|| format!("creating {}", path.display()))?;
        }
        open_documents(vec![path.to_path_buf()], app_state, cx).await
    })
    .detach_and_log_err(cx);
}

fn open_read_only_document(
    text: String,
    title: &'static str,
    language: &'static str,
    cx: &mut App,
) {
    let app_state = AppState::global(cx);
    let language = app_state.languages.language_for_name(language);
    workspace::open_new(
        new_window_options(),
        app_state,
        cx,
        move |workspace, window, cx| {
            workspace.disable_serialization();
            let project = workspace.project().clone();
            cx.spawn_in(window, async move |workspace, cx| {
                let language = language.await.log_err();
                let buffer = project
                    .update(cx, |project, cx| project.create_buffer(language, false, cx))
                    .await?;
                buffer.update(cx, |buffer, cx| {
                    buffer.set_text(text, cx);
                    buffer.set_capability(language::Capability::ReadOnly, cx);
                });
                let buffer = cx.new(|cx| {
                    multi_buffer::MultiBuffer::singleton(buffer, cx).with_title(title.into())
                });
                workspace.update_in(cx, |workspace, window, cx| {
                    let editor = cx.new(|cx| {
                        let mut editor =
                            Editor::for_multibuffer(buffer, Some(project.clone()), window, cx);
                        editor.set_read_only(true);
                        editor
                    });
                    workspace.add_item_to_active_pane(Box::new(editor), None, true, window, cx);
                })
            })
            .detach_and_log_err(cx);
        },
    )
    .detach_and_log_err(cx);
}

fn load_embedded_fonts(cx: &App) {
    let asset_source = cx.asset_source();
    let fonts = asset_source
        .list("fonts")
        .log_err()
        .unwrap_or_default()
        .into_iter()
        .filter(|path| path.ends_with(".ttf"))
        .filter_map(|path| asset_source.load(&path).log_err().flatten())
        .collect();
    cx.text_system().add_fonts(fonts).log_err();
}

fn load_user_themes(fs: Arc<dyn Fs>, cx: &mut App) {
    cx.spawn(async move |cx| {
        let themes_dir = paths::themes_dir();
        if !fs.is_dir(themes_dir).await {
            return anyhow::Ok(());
        }
        let theme_registry = cx.update(|cx| ThemeRegistry::global(cx));
        let mut theme_paths = fs
            .read_dir(themes_dir)
            .await
            .with_context(|| format!("reading themes from {}", themes_dir.display()))?;
        while let Some(theme_path) = theme_paths.next().await {
            let Some(theme_path) = theme_path.log_err() else {
                continue;
            };
            if let Some(bytes) = fs.load_bytes(&theme_path).await.log_err() {
                theme_settings::load_user_theme(&theme_registry, &bytes).log_err();
            }
        }
        cx.update(theme_settings::reload_theme);
        anyhow::Ok(())
    })
    .detach_and_log_err(cx);
}
