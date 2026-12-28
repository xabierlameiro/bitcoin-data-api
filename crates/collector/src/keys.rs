//! API keys, from one secret that holds a flat map of names to values.

use std::collections::HashMap;

use thiserror::Error;

const NAMES: [&str; 3] = ["COINALYZE_API_KEY", "BLS_API_KEY", "COINGECKO_API_KEY"];

#[derive(Debug, Error)]
pub enum KeysError {
    #[error("the keys could not be read from Secrets Manager: {0}")]
    Read(String),
    /// Without the parser's message, which can quote the secret.
    #[error("the secret is not a map of names to text")]
    Shape,
}

/// Has no `Debug`, so a key cannot reach a log by accident.
#[derive(Default)]
pub struct Keys(HashMap<String, String>);

impl Keys {
    pub fn parse(secret: &str) -> Result<Self, KeysError> {
        serde_json::from_str(secret)
            .map(Self)
            .map_err(|_| KeysError::Shape)
    }

    /// Those that are set, for a collector without AWS.
    pub fn from_environment() -> Self {
        let set = |name: &str| Some((name.to_owned(), std::env::var(name).ok()?));
        Self(NAMES.into_iter().filter_map(set).collect())
    }

    pub async fn load(config: &aws_config::SdkConfig, secret_id: &str) -> Result<Self, KeysError> {
        let secret = aws_sdk_secretsmanager::Client::new(config)
            .get_secret_value()
            .secret_id(secret_id)
            .send()
            .await
            .map_err(|error| {
                let code = error
                    .as_service_error()
                    .and_then(|error| error.meta().code());
                KeysError::Read(code.unwrap_or("no answer").to_owned())
            })?;
        Self::parse(secret.secret_string().ok_or(KeysError::Shape)?)
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.0
            .get(name)
            .map(String::as_str)
            .filter(|key| !key.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_key_is_no_key() {
        let keys = Keys::parse(r#"{"ONE": "value", "TWO": ""}"#).unwrap();
        assert_eq!(keys.get("ONE"), Some("value"));
        assert_eq!(keys.get("TWO"), None);
        assert_eq!(keys.get("THREE"), None);
    }

    #[test]
    fn a_malformed_secret_is_not_quoted_back() {
        let error = Keys::parse(r#"{"ONE": 12345}"#).err().unwrap();
        assert!(!error.to_string().contains("12345"));
    }
}
