//! Measurement units and exact arithmetic for measurement-based pricing.
//!
//! Pure math only: no database, no commands, no UI formatting, no dependencies
//! beyond the standard library.

mod rat;

pub use rat::{ParseError, Rat, RatError};

pub mod pricing;
