# Tex — plan

Tex is a small, fast macOS text editor built from a hard fork of Zed: one file per window, like TextEdit, with Zed's editor, optional vim mode, `settings.json` and themes.

## Decisions

| Topic | Decision |
|---|---|
| Upstream | Hard fork. Delete code and crates freely. No upstream merges. |
| Targets | Feels instant on an Apple Silicon Mac. We track: stripped binary size, time to first window, RSS for 1 and 20 windows. |
| Windows | One file per window, all in one process. No tabs, panes, docks, project or file tree. |
| Restore | Reopen every window on relaunch, including untitled and unsaved documents. |
| Saving | Zed-style: explicit ⌘S for named files; unsaved edits survive quitting and come back on relaunch. |
| Terminal | `tex <file>…` command: a small wrapper around `open -a Tex`. |
| Keymap | macOS defaults + vim only. No VS Code/Sublime/JetBrains presets. |
| Builds | `script/bundle-tex-mac` works on your Mac; a GitHub Actions macOS arm64 job builds the same `.app` as a downloadable artifact. |
| Highlighting | Plain text, Markdown, JSON/JSONC, YAML, Rust, JavaScript, TypeScript/TSX. |
| Markdown | No separate preview. Inline styling in the editor itself: bold, italic and code-span styling, bold headings, and a hanging indent for wrapped list items. Tables stay as plain highlighted text (column alignment would fight with editing). |
| Editor features kept | Command palette, find/replace (with regex), multi-cursor, go to line, soft wrap, folding, indent guides, vim mode, and the vim `:` command line. |
| Workflow | Each phase: build on `claude/eager-hypatia-8pr1l8` → verification sub-agent checks it against this plan → PR → review sub-agent (Karpathy guidelines) → fixes → merge → next phase. |
| Dropped | Helix mode, LSP, git, terminal, debugger, collab/calls, AI/agent/edit prediction, extensions (and wasmtime), tasks, auto-update, telemetry, crash reporting, settings UI, settings validation, spell check. |
| Config | Its own folder: `~/.config/tex/` (`settings.json`, `keymap.json`, `themes/`). |
| Identity | Name "Tex", Apple Silicon only, ad-hoc signed at first (Developer ID later). |
| Linux | Keeps compiling and the tests run there (for development and CI). It's not shipped. |
| Fonts | Keep the bundled Lilex and IBM Plex. |

## Phases

### Phase 0 — Baseline and guardrails
- Add the `README.md` notice lines required by `AGENTS.md`.
- New crate `crates/tex`, with its binary root named explicitly.
- `script/tex-metrics`: measures binary size, the dependency count and time to first frame (macOS: `--measure-startup` flag).
- `script/tex-check-deps`: fails if forbidden crates (wasmtime, alacritty_terminal, libsqlite3-sys, lsp, git2/gix, reqwest, tokio, livekit, …) show up in `cargo tree -p tex`. Reports only, while Phase 2 is unfinished; enforced from then on.
- Replace Zed's 47 GitHub workflows with a minimal CI (Linux clippy + dependency report for `tex`; macOS arm64 release build + metrics, uploading the bare binary until Phase 1's bundle script produces a `.app`), so PRs don't trigger Zed's pipelines.

### Phase 1 — A working app on the existing crates
Built on Zed's own `Workspace`/`Project`, one workspace per window holding one item, so the existing vim, search, palette and session code work unchanged. Phase 2 shrinks these crates.
- Window: native title bar, `Editor` + buffer search bar + status bar (vim mode, line:column, language) + modals (command palette, go to line, theme and language selectors). No tab bar, toolbar or docks.
- Documents: load and save through Zed's buffers (encoding, line endings, external-change reload, "save changes?" on close); untitled documents; ⌘S saves; unsaved edits survive quitting (Zed's hot exit, with session restore extended to single-file windows).
- Language detection from the file extension, using a trimmed grammar set.
- Markdown inline styling: Tex-level syntax overrides for `emphasis.markup` (italic), `emphasis.strong.markup` and `title.markup` (bold), `text.literal.markup` (code background); `soft_wrap_indent: "hanging"` for wrapped list items. Soft wrap to the window is the default, as in TextEdit.
- Keymap additions (see below).
- App menus (Tex, File incl. Open Recent, Edit, Selection, View, Go, Window with the document list), dock menu, Finder/`open` events (macOS keeps one running instance), new windows cascade from the active one, focus an existing window when its file is opened again.
- Settings and keymap loaded from `~/.config/tex`, with live reload; theme loading; vim mode toggle. Tex's defaults (no tab bar or breadcrumbs, soft wrap, AI/telemetry/auto-update/prettier off) live in `assets/settings/tex.json`, merged over Zed's `default.json` so the library crates' tests keep Zed's defaults.
- `script/bundle-tex-mac`: ad-hoc signed `.app` with `Info.plist` (document types) and the `tex` CLI at `Contents/SharedSupport/bin/tex`; CI uploads it zipped. No custom icon yet (Zed's icon is Zed's brand), so the system default shows.

### Phase 2 — Dependency surgery (biggest payoff first; tests must stay green after each step)
1. Done: tree-sitter is built without `wasm` (WASM grammars fail to load with an error), so wasmtime is gone, tests included; `grammars/load-grammars` builds only Tex's grammars, the rest sit behind `extra-grammars` for the `languages` crate.
2. `editor`: remove LSP features (completions, hover, code actions, inlays, semantic tokens, signature help, document links/colors/symbols, code lens, runnables), git/diff, debugger hover, edit prediction, breadcrumbs, client/rpc/telemetry, `db` persistence, split diff view.
   - Done: edit prediction; LSP features (completions, hover, code actions, inlay hints, semantic tokens, signature help, rename, go to definition/references, document highlights/links/colors/symbols, code lens, runnables, linked editing, on-type formatting, diagnostics); debugger hover and breakpoints; the `dap` and `task` dependencies. The editor no longer starts language servers for its buffers. ⌘-click still opens URLs and file paths; format-on-save whitespace cleanup and snippet tabstops are kept (snippet choice menus are gone with the completions menu). The gutter context menu and hover button are gone; bookmarks remain reachable through their actions.
   - Left: git/diff, split diff view, breadcrumbs, bookmarks, client/rpc/telemetry, `db` persistence; then the `lsp`, `git`, `buffer_diff` dependencies (`lsp` stays until `project` drops it; `EditorLspTestContext` registers its buffer with the fake server itself until then). The scrollbar's diagnostics and selected-symbol markers go with their settings in step 5. Nothing creates inlays or semantic-token highlights any more, so the display map's inlay layer and that highlight plumbing go in Phase 4.
3. `workspace`: shrink in place to a single-item window that keeps the API used by vim/search/picker/command palette (`register_action`, `active_item_as`, `toggle_modal`, …). Remove project, panes, docks, notifications→minimal, remote, session db.
4. `language`: remove lsp, task, http_client, toolchains. `fs`: remove git, trash and the tar/archive code.
5. `settings_content`/`settings`: remove agent, language_model, terminal, project, extension, title bar, etc.; remove the migrator if it becomes unused.
6. `vim`, `search`, `picker`, `command_palette`, `markdown_preview`: remove the project/workspace-heavy paths (project search, neovim test backend stays test-only, helix).
7. Delete all crates that are no longer used, plus Zed's CI workflows, collab, docs, and extensions. First pass done: crates outside the dependency closure of `tex` (all dependency kinds, so remaining tests still build) are deleted, along with Zed's release/deploy scripts, Docker, Nix and docs; `default-members` is `crates/tex`. Repeat after steps 2–6.
8. Minimal CI: Linux build + tests + clippy + dependency check; macOS arm64 job that builds the `.app` and uploads it as an artifact.

### Phase 3 — TextEdit behaviour
- State in `~/Library/Application Support/Tex/`: window list, frames, cursor/scroll, and the contents of unsaved and untitled documents (plain files + a JSON index, no SQLite).
- Restore on launch; write state with a debounce while editing and on quit.
- ⌘P Open Recent picker (Phase 1 has the File > Open Recent menu, persisted in `recent_documents.json`).
- `tex` CLI wrapper installed from the app menu (symlink into `/usr/local/bin` or `~/.local/bin`).

### Phase 4 — Performance
- Profile startup: open the first window before loading themes/keymaps/grammars that aren't needed yet; parse grammars lazily.
- Measure memory per window; share language registry, theme and fonts across windows.
- Release profile: `lto = "fat"`, `codegen-units = 1`, `strip`, `panic` behaviour reviewed, `debug = false`; try `opt-level = "s"` for cold crates.

## Keymap: macOS conventions Zed's keymap lacks or uses differently

| Shortcut | macOS / TextEdit meaning | In Zed today | Tex |
|---|---|---|---|
| ⌘N | New window | New tab | New untitled window |
| ⌘O | Open | Open files or folders | Open files, each in its own window |
| ⌘W | Close window | Close tab | Close the window (asks to save) |
| ⌘\` / ⇧⌘\` | Cycle windows | Unbound | Cycle through Tex windows |
| ⇧⌘T | — (Safari: reopen closed) | Reopen closed tab | Reopen last closed window |
| ⌘P | Print | File finder | Open Recent picker, Phase 3 (no printing) |
| ⌘B / ⌘I | Bold / italic | Left dock / signature help | In Markdown: wrap selection in `**`/`_` |
| ⌘J | Jump to selection | Bottom dock | Scroll cursor to centre |
| ⌘R, ⌘T | — | Right dock, symbols | Unbound (freed) |
| ⌥⌘F | Find and replace | Keymap editor only | Open find with replace |
| ⌃⌘F | Full screen | Bound | Kept |
| ⌘, | Settings | Settings UI | Open `settings.json` |
