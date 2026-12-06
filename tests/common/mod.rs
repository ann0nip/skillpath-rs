use learning_path_service::config::{
    Config, LLM_API_KEY, LLM_BREAKER_COOLDOWN_S, LLM_BREAKER_THRESHOLD, LLM_CHAOS, LLM_JSON_MODE,
    LLM_RETRIES, LLM_TEMPERATURE, LLM_TIMEOUT_MS,
};

pub fn config(pairs: &[(&str, &str)]) -> Config {
    Config::from_lookup(|name| {
        pairs
            .iter()
            .rev()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| (*value).to_owned())
    })
    .unwrap_or_else(|err| panic!("test config is invalid: {err}"))
}

/// A configured stack. Later pairs override earlier ones.
pub fn stack_config(extra: &[(&str, &str)]) -> Config {
    let mut pairs = vec![
        (LLM_API_KEY, "test-key"),
        (LLM_RETRIES, "1"),
        (LLM_BREAKER_THRESHOLD, "2"),
        (LLM_BREAKER_COOLDOWN_S, "30"),
        (LLM_TIMEOUT_MS, "1000"),
        (LLM_CHAOS, "ok"),
        (LLM_TEMPERATURE, "0"),
        (LLM_JSON_MODE, "json_object"),
    ];
    pairs.extend_from_slice(extra);
    config(&pairs)
}
