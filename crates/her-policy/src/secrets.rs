//! Secret-handling wrappers using `secrecy` and `zeroize` (`R-P3-06`).

use secrecy::{ExposeSecret, SecretString};
use std::fmt;

/// Redacting wrapper for API keys and credentials; never prints raw material in Debug/Display.
#[derive(Clone)]
pub struct SecretValue(SecretString);

impl SecretValue {
    pub fn new(raw: impl Into<String>) -> Self {
        Self(SecretString::from(raw.into()))
    }

    pub fn expose(&self) -> &str {
        self.0.expose_secret()
    }
}

impl fmt::Debug for SecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl fmt::Display for SecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_value_redacts_debug_and_display() {
        let s = SecretValue::new("super_secret_token_12345");
        assert_eq!(format!("{s:?}"), "[REDACTED]");
        assert_eq!(format!("{s}"), "[REDACTED]");
        assert!(!format!("{s:?}").contains("super_secret"));
        assert_eq!(s.expose(), "super_secret_token_12345");
    }
}
