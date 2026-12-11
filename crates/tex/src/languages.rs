use std::sync::Arc;

use futures::FutureExt as _;
use language::{LanguageRegistry, LoadedLanguage};

// A grammar missing from `grammars`' `load-grammars` feature leaves its language unhighlighted without an error.
const LANGUAGES: &[&str] = &[
    "javascript",
    "jsdoc",
    "json",
    "jsonc",
    "markdown",
    "markdown-inline",
    "regex",
    "rust",
    "tsx",
    "typescript",
    "yaml",
];

pub fn init(languages: &LanguageRegistry) {
    languages.register_native_grammars(
        grammars::native_grammars()
            .into_iter()
            .filter(|(name, _)| LANGUAGES.contains(name)),
    );

    for name in LANGUAGES {
        let name = *name;
        let config = grammars::load_config(name);
        languages.register_language(
            config.name.clone(),
            config.grammar.clone(),
            config.matcher.clone(),
            config.hidden,
            None,
            Arc::new(move || {
                let config = config.clone();
                async move {
                    Ok(LoadedLanguage {
                        config,
                        queries: grammars::load_queries(name),
                        context_provider: None,
                        toolchain_provider: None,
                        manifest_name: None,
                    })
                }
                .boxed()
            }),
        );
    }
}
