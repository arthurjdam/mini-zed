> [!IMPORTANT]
> Remove this line to confirm you've reviewed this PR before submitting.
# Tex

Tex is a small, TextEdit-like plain text editor for macOS: one document per window, no tabs, fast startup. It is a hard fork of [Zed](https://github.com/zed-industries/zed), keeping Zed's editor, vim mode, themes and JSON settings and leaving out projects, git, language servers, collaboration and AI. See [PLAN.md](./PLAN.md) for the design and the roadmap.

### Building

- Run: `cargo run -p tex -- <file>…`
- macOS app bundle: `script/bundle-tex-mac` builds an ad-hoc signed `target/release/Tex.app`, with the `tex` command-line tool at `Tex.app/Contents/SharedSupport/bin/tex`.
- Linux build dependencies: `script/linux`.
- Checks: `script/clippy` and `script/tex-check-deps`.

Settings and keymaps live in `~/.config/tex/`.

### Licensing

Tex, like Zed, is licensed primarily under GPL-3.0-or-later, with Apache-2.0 components where marked.

License information for third party dependencies is checked with [`cargo-about`](https://github.com/EmbarkStudios/cargo-about) (`script/generate-licenses`). If it reports `no license specified` for a new crate, add `publish = false` under `[package]` in its Cargo.toml. If a dependency's license isn't accepted, check that it is compatible before adding its SPDX identifier to the `accepted` array in `script/licenses/zed-licenses.toml`.
