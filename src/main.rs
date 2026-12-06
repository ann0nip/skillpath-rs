#![warn(clippy::unwrap_used, clippy::expect_used)]

use anyhow::Context;
use learning_path_service::config::{Config, Seed, LLM_API_KEY};
use learning_path_service::domain::{Catalog, SystemClock};
use learning_path_service::llm::LlmStack;
use learning_path_service::web::{router, AppState, Store};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const ADDR: &str = "127.0.0.1:3000";
const MALFORMED_DOTENV: &str = "ignoring malformed .env";

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt::init();

    // `./.env` only, in the process current directory. A missing file is an empty
    // map. Process variables are never written; one already set wins, even when blank.
    let file = read_dotenv(Path::new(".env"));
    let config = Config::from_lookup(|name| overlay(std::env::var(name).ok(), file.get(name)))
        .context("invalid configuration")?;
    if config.llm.is_configured() {
        tracing::info!(model = %config.llm.model, "LLM configured");
    } else {
        tracing::warn!("LLM not configured ({LLM_API_KEY} is not set), running on rules");
    }

    let catalog = Catalog::from_embedded().context("the skill catalog is invalid")?;
    tracing::info!(
        skills = catalog.skill_count(),
        goals = catalog.goals().len(),
        "validated the skill catalog"
    );
    let catalog = Arc::new(catalog);
    let clock = Arc::new(SystemClock);
    let store = Store::open(PathBuf::from("var")).context("could not open stored state")?;

    // Bind first. A busy port must not replace the saved profile.
    let listener = tokio::net::TcpListener::bind(ADDR)
        .await
        .with_context(|| format!("failed to bind to {ADDR}"))?;
    if config.seed == Seed::Demo {
        store
            .seed_demo(catalog.as_ref(), config.block_minutes, clock.as_ref())
            .context("could not seed the demo")?;
        tracing::info!("seeded the demo profile and an initial plan");
    }

    let llm = LlmStack::from_config(&config).context("could not prepare the LLM")?;
    let app = router(AppState::new(config, catalog, clock, store, llm));

    tracing::info!("Server listening on {ADDR}");
    axum::serve(listener, app).await.context("server failed")?;
    Ok(())
}

/// Reads `path` with `dotenvy::from_path_iter`. `NotFound` is an empty map and
/// no warning. Any other read or parse error logs one static warning and
/// returns an empty map. Nothing is applied until every line parses.
fn read_dotenv(path: &Path) -> HashMap<String, String> {
    match dotenvy::from_path_iter(path) {
        Ok(pairs) => collect_dotenv(pairs),
        Err(err) if err.not_found() => HashMap::new(),
        Err(_) => {
            warn_malformed_dotenv();
            HashMap::new()
        }
    }
}

fn collect_dotenv<I>(pairs: I) -> HashMap<String, String>
where
    I: IntoIterator<Item = Result<(String, String), dotenvy::Error>>,
{
    let mut map = HashMap::new();
    for pair in pairs {
        match pair {
            Ok((key, value)) => {
                map.entry(key).or_insert(value);
            }
            Err(_) => {
                warn_malformed_dotenv();
                return HashMap::new();
            }
        }
    }
    map
}

/// A process value wins, including a blank one. `None` means the variable is unset.
fn overlay(process: Option<String>, from_file: Option<&String>) -> Option<String> {
    process.or_else(|| from_file.cloned())
}

fn warn_malformed_dotenv() {
    tracing::warn!("{MALFORMED_DOTENV}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use learning_path_service::config::{
        ApiKey, ConfigError, DEFAULT_MODEL, LLM_API_KEY, LLM_MODEL, LLM_TIMEOUT_MS,
    };
    use std::io::Write;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    #[test]
    fn missing_dotenv_file_is_an_empty_map_with_no_warning() {
        let log = capture(|| {
            let map = read_dotenv(Path::new("dotenv-file-that-is-not-there"));
            assert!(map.is_empty());
        });
        assert!(
            !log.contains("ignoring malformed .env"),
            "a missing file must not warn"
        );
    }

    #[test]
    fn a_set_variable_wins_over_dotenv_including_a_blank_one() {
        let file = collect_dotenv(dotenvy::from_read_iter(
            &b"LLM_MODEL=from-file\nLLM_API_KEY=from-file\nLLM_TIMEOUT_MS=20000\n"[..],
        ));
        assert_eq!(file.get(LLM_MODEL).map(String::as_str), Some("from-file"));
        let config = Config::from_lookup(|name| {
            let process = match name {
                LLM_MODEL => Some(String::new()),
                LLM_API_KEY => Some("from-process".to_owned()),
                _ => None,
            };
            overlay(process, file.get(name))
        })
        .unwrap();
        assert_eq!(config.llm.model, DEFAULT_MODEL);
        assert_eq!(
            config.llm.api_key.as_ref().map(ApiKey::expose),
            Some("from-process")
        );
        assert_eq!(config.llm.timeout, Duration::from_millis(20_000));
    }

    #[test]
    fn a_variable_only_in_dotenv_is_used() {
        let file = collect_dotenv(dotenvy::from_read_iter(
            &b"LLM_MODEL=qwen2.5:7b\nLLM_API_KEY=local\n"[..],
        ));
        let config = Config::from_lookup(|name| overlay(None, file.get(name))).unwrap();
        assert_eq!(config.llm.model, "qwen2.5:7b");
        assert_eq!(
            config.llm.api_key.as_ref().map(ApiKey::expose),
            Some("local")
        );
    }

    #[test]
    fn malformed_dotenv_drops_every_value_and_the_warning_has_no_value() {
        let secret = "skillpath-dotenv-secret";
        let raw = format!("LLM_MODEL=from-file\nBAD {secret}\nLLM_TIMEOUT_MS=1000\n");
        let log = capture(|| {
            let map = collect_dotenv(dotenvy::from_read_iter(raw.as_bytes()));
            assert!(map.is_empty(), "a bad line must not keep earlier keys");
        });
        assert_eq!(log.matches("ignoring malformed .env").count(), 1);
        assert!(!log.contains(secret));
        assert!(!log.contains("from-file"));
        assert!(!log.contains("LLM_MODEL"));
        assert!(!log.contains("LLM_TIMEOUT_MS"));
    }

    #[test]
    fn the_first_dotenv_line_for_a_name_wins() {
        let file = collect_dotenv(dotenvy::from_read_iter(
            &b"LLM_API_KEY=\nLLM_API_KEY=later-key\nLLM_MODEL=first-model\nLLM_MODEL=second-model\n"[..],
        ));
        assert_eq!(file.get(LLM_API_KEY).map(String::as_str), Some(""));
        assert_eq!(file.get(LLM_MODEL).map(String::as_str), Some("first-model"));
        let config = Config::from_lookup(|name| overlay(None, file.get(name))).unwrap();
        assert!(!config.llm.is_configured());
        assert_eq!(config.llm.model, "first-model");
    }

    #[test]
    fn a_bad_value_in_dotenv_still_fails_configuration() {
        let file = collect_dotenv(dotenvy::from_read_iter(&b"LLM_TIMEOUT_MS=0\n"[..]));
        let err = Config::from_lookup(|name| overlay(None, file.get(name))).unwrap_err();
        assert!(matches!(
            err,
            ConfigError::Invalid {
                name: LLM_TIMEOUT_MS,
                ..
            }
        ));
    }

    fn capture(run: impl FnOnce()) -> String {
        let buf = Arc::new(Mutex::new(Vec::<u8>::new()));
        let shared = Arc::clone(&buf);
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .without_time()
            .with_max_level(tracing_subscriber::filter::LevelFilter::WARN)
            .with_writer(move || SharedWriter(Arc::clone(&shared)))
            .finish();
        tracing::subscriber::with_default(subscriber, run);
        let bytes = match buf.lock() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        };
        String::from_utf8(bytes).unwrap_or_default()
    }

    struct SharedWriter(Arc<Mutex<Vec<u8>>>);

    impl Write for SharedWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            let mut guard = match self.0.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
}
