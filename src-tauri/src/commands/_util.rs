//! Internal helpers shared across command modules.
//!
//! Kept private to `commands/` — not re-exported to the app crate root.

#[inline]
pub fn case_fold_lower(s: &str) -> String {
    s.to_lowercase()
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
