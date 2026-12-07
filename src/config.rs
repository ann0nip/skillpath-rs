//! Runtime configuration. `main` reads the environment and `./.env` once at startup; this module parses the values.

use std::fmt;
use std::num::NonZeroU16;
use std::str::FromStr;
use std::time::Duration;
use thiserror::Error;

pub const LLM_API_KEY: &str = "LLM_API_KEY";
pub const LLM_BASE_URL: &str = "LLM_BASE_URL";
pub const LLM_MODEL: &str = "LLM_MODEL";
pub const LLM_TIMEOUT_MS: &str = "LLM_TIMEOUT_MS";
pub const LLM_ACTION_TIMEOUT_MS: &str = "LLM_ACTION_TIMEOUT_MS";
pub const LLM_TEMPERATURE: &str = "LLM_TEMPERATURE";
pub const LLM_JSON_MODE: &str = "LLM_JSON_MODE";
pub const LLM_RETRIES: &str = "LLM_RETRIES";
pub const LLM_BREAKER_THRESHOLD: &str = "LLM_BREAKER_THRESHOLD";
pub const LLM_BREAKER_COOLDOWN_S: &str = "LLM_BREAKER_COOLDOWN_S";
pub const LLM_CHAOS: &str = "LLM_CHAOS";
pub const SKILLPATH_BLOCK_MINUTES: &str = "SKILLPATH_BLOCK_MINUTES";
pub const SKILLPATH_SEED: &str = "SKILLPATH_SEED";

pub const DEFAULT_BASE_URL: &str = "https://api.x.ai/v1";
/// A dated xAI release, so the model does not change under the app.
pub const DEFAULT_MODEL: &str = "grok-4.20-0309-non-reasoning";
/// Room for a cold first call to local `qwen2.5:7b`, which took about 9 s.
pub const DEFAULT_TIMEOUT_MS: u64 = 15_000;
/// Above the per-call limit times the default two tries (30 s), so a hung first
/// call reports its own timeout. A slow first call and then a hung repair can
/// still reach this cap. A whole coach action took about 8 s warm, 13 s cold.
pub const DEFAULT_ACTION_TIMEOUT_MS: u64 = 40_000;
pub const DEFAULT_TEMPERATURE: f32 = 0.0;
pub const DEFAULT_RETRIES: u32 = 1;
pub const DEFAULT_BREAKER_THRESHOLD: u32 = 2;
pub const DEFAULT_BREAKER_COOLDOWN_S: u64 = 30;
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
    /// One coach action, including retries and the repair.
    pub action_timeout: Duration,
    pub temperature: f32,
    pub json_mode: JsonMode,
    /// Extra attempts after a timeout, HTTP 429 or HTTP 5xx.
    pub retries: u32,
    /// Consecutive transport failures before the breaker opens.
    pub breaker_threshold: u32,
    /// How long the breaker stays open before one trial call.
    pub breaker_cooldown: Duration,
    /// Initial fault-injection mode. The running mode is shared state and can change.
    pub chaos: ChaosMode,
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

/// A name that is not one of the values a mode accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("not a known mode name")]
pub struct UnknownName;

impl FromStr for JsonMode {
    type Err = UnknownName;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        match name {
            "none" => Ok(Self::None),
            "json_object" => Ok(Self::JsonObject),
            "json_schema" => Ok(Self::JsonSchema),
            _ => Err(UnknownName),
        }
    }
}

/// Faults injected in front of the provider. `Ok` calls the provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ChaosMode {
    Ok = 0,
    Timeout = 1,
    Error = 2,
    Garbage = 3,
    BadIds = 4,
    Slow = 5,
    Unauthorized = 6,
}

impl ChaosMode {
    /// Every mode, in the order the Demo controls list them.
    pub const ALL: [Self; 7] = [
        Self::Ok,
        Self::Timeout,
        Self::Error,
        Self::Garbage,
        Self::BadIds,
        Self::Slow,
        Self::Unauthorized,
    ];

    /// The name `LLM_CHAOS` and `POST /dev/chaos` accept.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Timeout => "timeout",
            Self::Error => "error",
            Self::Garbage => "garbage",
            Self::BadIds => "bad_ids",
            Self::Slow => "slow",
            Self::Unauthorized => "unauthorized",
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    /// Unknown values read as `Ok`, so a bad byte cannot panic the process.
    pub fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::Timeout,
            2 => Self::Error,
            3 => Self::Garbage,
            4 => Self::BadIds,
            5 => Self::Slow,
            6 => Self::Unauthorized,
            _ => Self::Ok,
        }
    }
}

impl FromStr for ChaosMode {
    type Err = UnknownName;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|mode| mode.as_str() == name)
            .ok_or(UnknownName)
    }
}

impl Config {
    /// Reads values through `lookup`, so tests never touch the process environment.
    /// An unset or blank value means the default. Every variable is looked up on every
    /// call, even when an earlier value is invalid: the README test relies on it.
    pub fn from_lookup<F>(lookup: F) -> Result<Self, ConfigError>
    where
        F: Fn(&str) -> Option<String>,
    {
        let get = |name: &str| {
            lookup(name)
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        };

        // Every variable is read before any value is rejected.
        let api_key_raw = get(LLM_API_KEY);
        let base_url_raw = get(LLM_BASE_URL);
        let model_raw = get(LLM_MODEL);
        let timeout_raw = get(LLM_TIMEOUT_MS);
        let action_timeout_raw = get(LLM_ACTION_TIMEOUT_MS);
        let temperature_raw = get(LLM_TEMPERATURE);
        let json_mode_raw = get(LLM_JSON_MODE);
        let block_raw = get(SKILLPATH_BLOCK_MINUTES);
        let retries_raw = get(LLM_RETRIES);
        let threshold_raw = get(LLM_BREAKER_THRESHOLD);
        let cooldown_raw = get(LLM_BREAKER_COOLDOWN_S);
        let chaos_raw = get(LLM_CHAOS);
        let seed_raw = get(SKILLPATH_SEED);

        let api_key = api_key_raw.map(ApiKey);

        let base_url = match base_url_raw {
            None => DEFAULT_BASE_URL.to_owned(),
            Some(value) if value.starts_with("http://") || value.starts_with("https://") => {
                value.trim_end_matches('/').to_owned()
            }
            Some(value) => return Err(invalid(LLM_BASE_URL, value, "an http or https URL")),
        };

        let model = model_raw.unwrap_or_else(|| DEFAULT_MODEL.to_owned());

        let timeout_ms = match timeout_raw {
            None => DEFAULT_TIMEOUT_MS,
            Some(value) => match value.parse::<u64>() {
                Ok(ms) if ms > 0 => ms,
                _ => return Err(invalid(LLM_TIMEOUT_MS, value, "a positive whole number")),
            },
        };

        let action_timeout_ms = match action_timeout_raw {
            None => DEFAULT_ACTION_TIMEOUT_MS,
            Some(value) => match value.parse::<u64>() {
                Ok(ms) if ms > 0 => ms,
                _ => {
                    return Err(invalid(
                        LLM_ACTION_TIMEOUT_MS,
                        value,
                        "a positive whole number",
                    ))
                }
            },
        };

        let temperature = match temperature_raw {
            None => DEFAULT_TEMPERATURE,
            Some(value) => match value.parse::<f32>() {
                Ok(t) if (0.0..=MAX_TEMPERATURE).contains(&t) => t,
                _ => return Err(invalid(LLM_TEMPERATURE, value, "a number from 0 to 2")),
            },
        };

        let json_mode = match json_mode_raw {
            None => JsonMode::JsonObject,
            Some(value) => match value.parse::<JsonMode>() {
                Ok(mode) => mode,
                Err(_) => {
                    return Err(invalid(
                        LLM_JSON_MODE,
                        value,
                        "none, json_object or json_schema",
                    ))
                }
            },
        };

        let block_minutes = match block_raw {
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

        let retries = match retries_raw {
            None => DEFAULT_RETRIES,
            Some(value) => match value.parse::<u32>() {
                Ok(retries) if retries <= 5 => retries,
                _ => return Err(invalid(LLM_RETRIES, value, "a whole number from 0 to 5")),
            },
        };

        let breaker_threshold = match threshold_raw {
            None => DEFAULT_BREAKER_THRESHOLD,
            Some(value) => match value.parse::<u32>() {
                Ok(threshold) if threshold > 0 => threshold,
                _ => {
                    return Err(invalid(
                        LLM_BREAKER_THRESHOLD,
                        value,
                        "a positive whole number",
                    ))
                }
            },
        };

        let breaker_cooldown_s = match cooldown_raw {
            None => DEFAULT_BREAKER_COOLDOWN_S,
            Some(value) => match value.parse::<u64>() {
                Ok(seconds) => seconds,
                Err(_) => {
                    return Err(invalid(
                        LLM_BREAKER_COOLDOWN_S,
                        value,
                        "a whole number of seconds",
                    ))
                }
            },
        };

        let chaos = match chaos_raw {
            None => ChaosMode::Ok,
            Some(value) => match value.parse::<ChaosMode>() {
                Ok(mode) => mode,
                Err(_) => {
                    return Err(invalid(
                        LLM_CHAOS,
                        value,
                        "ok, timeout, error, garbage, bad_ids, slow or unauthorized",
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
                action_timeout: Duration::from_millis(action_timeout_ms),
                temperature,
                json_mode,
                retries,
                breaker_threshold,
                breaker_cooldown: Duration::from_secs(breaker_cooldown_s),
                chaos,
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
        assert_eq!(config.llm.timeout, Duration::from_millis(15_000));
        assert_eq!(
            config.llm.action_timeout,
            Duration::from_millis(DEFAULT_ACTION_TIMEOUT_MS)
        );
        assert_eq!(config.llm.temperature, 0.0);
        assert_eq!(config.llm.json_mode, JsonMode::JsonObject);
        assert_eq!(config.llm.retries, DEFAULT_RETRIES);
        assert_eq!(config.llm.breaker_threshold, DEFAULT_BREAKER_THRESHOLD);
        assert_eq!(
            config.llm.breaker_cooldown,
            Duration::from_secs(DEFAULT_BREAKER_COOLDOWN_S)
        );
        assert_eq!(config.llm.chaos, ChaosMode::Ok);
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
            (LLM_ACTION_TIMEOUT_MS, "8000"),
            (LLM_TEMPERATURE, "0.5"),
            (LLM_JSON_MODE, "none"),
            (SKILLPATH_BLOCK_MINUTES, "25"),
            (LLM_RETRIES, "0"),
            (LLM_BREAKER_THRESHOLD, "4"),
            (LLM_BREAKER_COOLDOWN_S, "0"),
            (LLM_CHAOS, " unauthorized "),
        ])
        .unwrap();
        assert_eq!(config.llm.base_url, "http://localhost:11434/v1");
        assert_eq!(config.llm.model, "some-model");
        assert_eq!(config.llm.timeout, Duration::from_secs(60));
        assert_eq!(config.llm.action_timeout, Duration::from_secs(8));
        assert_eq!(config.llm.temperature, 0.5);
        assert_eq!(config.llm.json_mode, JsonMode::None);
        assert_eq!(config.block_minutes.get(), 25);
        assert_eq!(config.llm.retries, 0);
        assert_eq!(config.llm.breaker_threshold, 4);
        assert_eq!(config.llm.breaker_cooldown, Duration::from_secs(0));
        assert_eq!(config.llm.chaos, ChaosMode::Unauthorized);
    }

    #[test]
    fn every_chaos_mode_name_parses_back_to_its_mode() {
        for (index, mode) in ChaosMode::ALL.into_iter().enumerate() {
            assert_eq!(mode.as_str().parse::<ChaosMode>(), Ok(mode));
            assert_eq!(usize::from(mode.as_u8()), index);
            assert_eq!(ChaosMode::from_u8(mode.as_u8()), mode);
        }
        assert_eq!("Slow".parse::<ChaosMode>(), Err(UnknownName));
    }

    #[test]
    fn the_default_action_cap_outlasts_every_default_try() {
        let config = config_from(&[]).unwrap();
        let tries = config.llm.retries + 1;
        assert!(config.llm.action_timeout > config.llm.timeout * tries);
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
    fn every_variable_is_looked_up_even_when_one_is_invalid() {
        let read = RefCell::new(Vec::new());
        let result = Config::from_lookup(|name| {
            read.borrow_mut().push(name.to_owned());
            if name == LLM_BASE_URL {
                Some("not-a-url".to_owned())
            } else {
                None
            }
        });
        assert!(matches!(
            result,
            Err(ConfigError::Invalid {
                name: LLM_BASE_URL,
                ..
            })
        ));
        let read = read.into_inner();
        for name in [
            LLM_API_KEY,
            LLM_BASE_URL,
            LLM_MODEL,
            LLM_TIMEOUT_MS,
            LLM_ACTION_TIMEOUT_MS,
            LLM_TEMPERATURE,
            LLM_JSON_MODE,
            SKILLPATH_BLOCK_MINUTES,
            LLM_RETRIES,
            LLM_BREAKER_THRESHOLD,
            LLM_BREAKER_COOLDOWN_S,
            LLM_CHAOS,
            SKILLPATH_SEED,
        ] {
            assert!(read.contains(&name.to_owned()), "{name} was not read");
        }
    }

    #[test]
    fn invalid_values_name_the_variable() {
        let cases = [
            (LLM_BASE_URL, "api.x.ai"),
            (LLM_TIMEOUT_MS, "0"),
            (LLM_TIMEOUT_MS, "8s"),
            (LLM_ACTION_TIMEOUT_MS, "0"),
            (LLM_ACTION_TIMEOUT_MS, "8s"),
            (LLM_TEMPERATURE, "3"),
            (LLM_TEMPERATURE, "NaN"),
            (LLM_JSON_MODE, "json"),
            (SKILLPATH_BLOCK_MINUTES, "0"),
            (SKILLPATH_BLOCK_MINUTES, "-5"),
            (SKILLPATH_SEED, "Demo"),
            (SKILLPATH_SEED, "yes"),
            (LLM_RETRIES, "-1"),
            (LLM_RETRIES, "1.5"),
            (LLM_RETRIES, "6"),
            (LLM_BREAKER_THRESHOLD, "0"),
            (LLM_BREAKER_COOLDOWN_S, "-3"),
            (LLM_CHAOS, "ollama"),
        ];
        for (name, value) in cases {
            match config_from(&[(name, value)]) {
                Err(ConfigError::Invalid { name: got, .. }) => assert_eq!(got, name, "{value}"),
                Ok(_) => panic!("{name}={value} should be rejected"),
            }
        }
    }
}
