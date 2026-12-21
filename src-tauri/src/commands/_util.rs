//! Internal helpers shared across command modules.
//!
//! Kept private to `commands/` — not re-exported to the app crate root.

use crate::error::{AppError, AppResult};

#[inline]
pub fn case_fold_lower(s: &str) -> String {
    s.to_lowercase()
}

/// Validate Indian mobile number: 10 digits starting with 6-9.
pub(super) fn validate_phone(phone: &str) -> AppResult<()> {
    // Cheap literal regex (avoids pulling in `regex` crate).
    if phone.len() != 10 {
        return Err(AppError::Validation("phone must be 10 digits".into()));
    }
    let bytes = phone.as_bytes();
    let first = bytes[0] as char;
    if !('6'..='9').contains(&first) {
        return Err(AppError::Validation("phone must start with 6-9".into()));
    }
    if !bytes.iter().all(|b| b.is_ascii_digit()) {
        return Err(AppError::Validation("phone must be digits only".into()));
    }
    Ok(())
}

/// `#[serde(default, deserialize_with = "nullable")]` on an `Option<Option<T>>`
/// patch field: absent keeps the value (`None`), `null` clears it
/// (`Some(None)`). Plain serde reads `null` as `None`, so a clear was dropped.
pub fn nullable<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    serde::Deserialize::deserialize(d).map(Some)
}
