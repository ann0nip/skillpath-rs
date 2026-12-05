use serde::de::DeserializeOwned;
use serde::Deserialize;

/// Why a reply could not be turned into `T`. The text does not quote the reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseError {
    message: &'static str,
}

impl ParseError {
    pub const NO_OBJECT: Self = Self {
        message: "the reply has no JSON object",
    };
    pub const INVALID: Self = Self {
        message: "the reply is not valid JSON",
    };
    pub const NOT_OBJECT: Self = Self {
        message: "the reply is not a JSON object",
    };
    pub const FIELDS: Self = Self {
        message: "the reply does not match the expected fields",
    };

    pub fn message(self) -> &'static str {
        self.message
    }
}

/// Strips markdown fences, reads the first JSON object, and ignores unknown fields.
pub fn parse_json_object<T: DeserializeOwned>(text: &str) -> Result<T, ParseError> {
    let stripped = strip_fences(text);
    let start = find_object_start(&stripped).ok_or(ParseError::NO_OBJECT)?;
    let mut deserializer = serde_json::Deserializer::from_str(&stripped[start..]);
    let value =
        serde_json::Value::deserialize(&mut deserializer).map_err(|_| ParseError::INVALID)?;
    if !value.is_object() {
        return Err(ParseError::NOT_OBJECT);
    }
    T::deserialize(value).map_err(|_| ParseError::FIELDS)
}

fn strip_fences(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let without_break = line.trim_end_matches(['\n', '\r']);
        if without_break.trim_start().starts_with("```") {
            continue;
        }
        out.push_str(line);
    }
    out
}

/// Index of the first `{` that is not inside a JSON string.
fn find_object_start(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut index = 0;
    let mut in_string = false;
    let mut escaped = false;
    while index < bytes.len() {
        let byte = bytes[index];
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
        } else if byte == b'"' {
            in_string = true;
        } else if byte == b'{' {
            return Some(index);
        }
        index += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Debug, Deserialize, PartialEq)]
    struct Sample {
        id: u32,
    }

    #[test]
    fn strips_fences_and_ignores_unknown_fields() {
        let text = "```json\n{\"id\":1,\"extra\":true}\n```\n";
        let sample: Sample = parse_json_object(text).unwrap();
        assert_eq!(sample, Sample { id: 1 });
    }

    #[test]
    fn takes_the_first_object_and_skips_braces_inside_strings() {
        let text = "note \"see {this}\" then {\"id\":1} {\"id\":2}";
        let sample: Sample = parse_json_object(text).unwrap();
        assert_eq!(sample.id, 1);
    }

    #[test]
    fn object_inside_an_array_is_the_first_object() {
        let sample: Sample = parse_json_object("[{\"id\":4}]").unwrap();
        assert_eq!(sample.id, 4);
    }

    #[test]
    fn rejects_prose_broken_json_and_the_wrong_shape() {
        assert_eq!(
            parse_json_object::<Sample>("no object here"),
            Err(ParseError::NO_OBJECT)
        );
        assert_eq!(
            parse_json_object::<Sample>("{\"id\":1,}"),
            Err(ParseError::INVALID)
        );
        assert_eq!(
            parse_json_object::<Sample>("{\"id\":\"nope\"}"),
            Err(ParseError::FIELDS)
        );
    }
}
