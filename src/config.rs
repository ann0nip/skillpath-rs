//! Runtime configuration. Every environment variable the app reads is read here, once, at startup.

use std::fmt;
use std::num::NonZeroU16;
use std::time::Duration;
use thiserror::Error;

pub const LLM_API_KEY: &str = "LLM_API_KEY";
pub const LLM_BASE_URL: &str = "LLM_BASE_URL";
pub const LLM_MODEL: &str = "LLM_MODEL";
pub const LLM_TIMEOUT_MS: &str = "LLM_TIMEOUT_MS";
pub const LLM_TEMPERATURE: &str = "LLM_TEMPERATURE";
pub const LLM_JSON_MODE: &str = "LLM_JSON_MODE";
pub const SKILLPATH_BLOCK_MINUTES: &str = "SKILLPATH_BLOCK_MINUTES";
pub const SKILLPATH_SEED: &str = "SKILLPATH_SEED";

pub const DEFAULT_BASE_URL: &str = "https://api.x.ai/v1";
/// A dated xAI release, so the model does not change under the app.
pub const DEFAULT_MODEL: &str = "grok-4.20-0309-non-reasoning";
pub const DEFAULT_TIMEOUT_MS: u64 = 8000;
pub const DEFAULT_TEMPERATURE: f32 = 0.0;
pub const DEFAULT_BLOCK_MINUTES: NonZeroU16 = match NonZeroU16::new(20) {
    Some(minutes) => minutes,
    None => panic!("the default block length must not be zero"),
};

const MAX_TEMPERATURE: f32 = 2.0;

#[derive(Debug, Error, PartialEq)]
pub enum ConfigError {
    #[error("{name} must be {expected}, got {value:?}")]
    Invalid {
        name: &'static str,
        value: String,
        expected: &'static str,
    },
}

/// What to do with saved state at startup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seed {
    /// Load the directory the store was given.
    Load,
    /// Replace saved state with the TypeScript-developer demo.
    Demo,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub llm: LlmConfig,
    /// The longest study block. A longer step is split into parts.
    pub block_minutes: NonZeroU16,
    pub seed: Seed,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LlmConfig {
    /// `None` means the LLM is not configured and the app runs on rules only.
    pub api_key: Option<ApiKey>,
    /// No trailing slash.
    pub base_url: String,
    pub model: String,
    /// Per attempt.
    pub timeout: Duration,
    pub temperature: f32,
    pub json_mode: JsonMode,
}

impl LlmConfig {
    pub fn is_configured(&self) -> bool {
        self.api_key.is_some()
    }
}

/// The LLM API key. `Debug` never prints it, and there is no `Display`.
#[derive(Clone, PartialEq)]
pub struct ApiKey(String);

impl ApiKey {
    /// The raw key, for the request header only. Never log it.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey(<redacted>)")
    }
}

/// How the request asks the provider for JSON. Replies are parsed and validated either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonMode {
    None,
    JsonObject,
    JsonSchema,
}

impl JsonMode {
    fn from_name(name: &str) -> Option<Self> {
        match name {
            "none" => Some(Self::None),
            "json_object" => Some(Self::JsonObject),
            "json_schema" => Some(Self::JsonSchema),
            _ => None,
        }
    }
}

impl Config {
    /// Reads the process environment.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Reads values through `lookup`, so tests never touch the process environment.
    /// An unset or blank value means the default. Every variable is looked up on every
    /// call, even when an earlier one is unset: the README test relies on it.
    pub fn from_lookup<F>(lookup: F) -> Result<Self, ConfigError>
    where
        F: Fn(&str) -> Option<String>,
    {
        let get = |name: &str| {
            lookup(name)
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        };

        // Looked up on every call, including when an earlier value is rejected.
        let seed_raw = get(SKILLPATH_SEED);

        let api_key = get(LLM_API_KEY).map(ApiKey);

        let base_url = match get(LLM_BASE_URL) {
            None => DEFAULT_BASE_URL.to_owned(),
            Some(value) if value.starts_with("http://") || value.starts_with("https://") => {
                value.trim_end_matches('/').to_owned()
            }
            Some(value) => return Err(invalid(LLM_BASE_URL, value, "an http or https URL")),
        };

        let model = get(LLM_MODEL).unwrap_or_else(|| DEFAULT_MODEL.to_owned());

        let timeout_ms = match get(LLM_TIMEOUT_MS) {
            None => DEFAULT_TIMEOUT_MS,
            Some(value) => match value.parse::<u64>() {
                Ok(ms) if ms > 0 => ms,
                _ => return Err(invalid(LLM_TIMEOUT_MS, value, "a positive whole number")),
            },
        };

        let temperature = match get(LLM_TEMPERATURE) {
            None => DEFAULT_TEMPERATURE,
            Some(value) => match value.parse::<f32>() {
                Ok(t) if (0.0..=MAX_TEMPERATURE).contains(&t) => t,
                _ => return Err(invalid(LLM_TEMPERATURE, value, "a number from 0 to 2")),
            },
        };

        let json_mode = match get(LLM_JSON_MODE) {
            None => JsonMode::JsonObject,
            Some(value) => match JsonMode::from_name(&value) {
                Some(mode) => mode,
                None => {
                    return Err(invalid(
                        LLM_JSON_MODE,
                        value,
                        "none, json_object or json_schema",
                    ))
                }
            },
        };

        let block_minutes = match get(SKILLPATH_BLOCK_MINUTES) {
            None => DEFAULT_BLOCK_MINUTES,
            Some(value) => match value.parse::<NonZeroU16>() {
                Ok(minutes) => minutes,
                Err(_) => {
                    return Err(invalid(
                        SKILLPATH_BLOCK_MINUTES,
                        value,
                        "a whole number of minutes from 1 to 65535",
                    ))
                }
            },
        };

        let seed = match seed_raw {
            None => Seed::Load,
            Some(value) if value == "demo" => Seed::Demo,
            Some(value) => return Err(invalid(SKILLPATH_SEED, value, "unset or demo")),
        };

        Ok(Self {
            llm: LlmConfig {
                api_key,
                base_url,
                model,
                timeout: Duration::from_millis(timeout_ms),
                temperature,
                json_mode,
            },
            block_minutes,
            seed,
        })
    }
}

fn invalid(name: &'static str, value: String, expected: &'static str) -> ConfigError {
    ConfigError::Invalid {
        name,
        value,
        expected,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    fn config_from(pairs: &[(&str, &str)]) -> Result<Config, ConfigError> {
        let vars: HashMap<String, String> = pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        Config::from_lookup(|name| vars.get(name).cloned())
    }

    #[test]
    fn defaults_when_nothing_is_set() {
        let config = config_from(&[]).unwrap();
        assert!(!config.llm.is_configured());
        assert_eq!(config.llm.base_url, DEFAULT_BASE_URL);
        assert_eq!(config.llm.model, DEFAULT_MODEL);
        assert_eq!(config.llm.timeout, Duration::from_millis(8000));
        assert_eq!(config.llm.temperature, 0.0);
        assert_eq!(config.llm.json_mode, JsonMode::JsonObject);
        assert_eq!(config.block_minutes.get(), 20);
        assert_eq!(config.seed, Seed::Load);
    }

    #[test]
    fn demo_seed_is_trimmed() {
        let config = config_from(&[(SKILLPATH_SEED, " demo ")]).unwrap();
        assert_eq!(config.seed, Seed::Demo);
    }

    #[test]
    fn blank_key_means_not_configured() {
        let config = config_from(&[(LLM_API_KEY, "  ")]).unwrap();
        assert!(!config.llm.is_configured());
    }

    #[test]
    fn key_is_kept_but_never_printed() {
        let config = config_from(&[(LLM_API_KEY, "test-key-123")]).unwrap();
        assert!(config.llm.is_configured());
        assert_eq!(
            config.llm.api_key.as_ref().map(ApiKey::expose),
            Some("test-key-123")
        );
        assert!(!format!("{config:?}").contains("test-key-123"));
    }

    #[test]
    fn values_are_read_and_trimmed() {
        let config = config_from(&[
            (LLM_BASE_URL, " http://localhost:11434/v1/ "),
            (LLM_MODEL, "some-model"),
            (LLM_TIMEOUT_MS, "60000"),
            (LLM_TEMPERATURE, "0.5"),
            (LLM_JSON_MODE, "none"),
            (SKILLPATH_BLOCK_MINUTES, "25"),
        ])
        .unwrap();
        assert_eq!(config.llm.base_url, "http://localhost:11434/v1");
        assert_eq!(config.llm.model, "some-model");
        assert_eq!(config.llm.timeout, Duration::from_secs(60));
        assert_eq!(config.llm.temperature, 0.5);
        assert_eq!(config.llm.json_mode, JsonMode::None);
        assert_eq!(config.block_minutes.get(), 25);
    }

    #[test]
    fn every_variable_read_is_documented() {
        let read = RefCell::new(Vec::new());
        config_from_recorded(&read);
        let read = read.into_inner();
        assert!(!read.is_empty());

        let readme = include_str!("../README.md");
        let env_example = include_str!("../.env.example");
        for name in &read {
            assert!(
                readme.contains(&format!("| `{name}` |")),
                "README.md has no table row for {name}"
            );
            assert!(
                env_example.contains(&format!("{name}=")),
                ".env.example does not list {name}"
            );
        }
    }

    fn config_from_recorded(read: &RefCell<Vec<String>>) {
        Config::from_lookup(|name| {
            read.borrow_mut().push(name.to_owned());
            None
        })
        .unwrap();
    }

    #[test]
    fn invalid_values_name_the_variable() {
        let cases = [
            (LLM_BASE_URL, "api.x.ai"),
            (LLM_TIMEOUT_MS, "0"),
            (LLM_TIMEOUT_MS, "8s"),
            (LLM_TEMPERATURE, "3"),
            (LLM_TEMPERATURE, "NaN"),
            (LLM_JSON_MODE, "json"),
            (SKILLPATH_BLOCK_MINUTES, "0"),
            (SKILLPATH_BLOCK_MINUTES, "-5"),
            (SKILLPATH_SEED, "Demo"),
            (SKILLPATH_SEED, "yes"),
        ];
        for (name, value) in cases {
            match config_from(&[(name, value)]) {
                Err(ConfigError::Invalid { name: got, .. }) => assert_eq!(got, name, "{value}"),
                Ok(_) => panic!("{name}={value} should be rejected"),
            }
        }
    }
}
