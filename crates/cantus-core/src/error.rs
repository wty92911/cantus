//! Domain error types for `cantus-core`.

use thiserror::Error;

/// Fallible errors produced by the deterministic `cantus-core` engine.
#[derive(Debug, Error)]
pub enum CoreError {
    /// Failed to parse `cantus.toml`.
    #[error("failed to parse cantus.toml: {0}")]
    ManifestParse(#[from] toml::de::Error),

    /// Unsupported manifest schema version.
    #[error("unsupported cantus.toml version {found} (supported: {supported})")]
    UnsupportedVersion {
        /// Version specified in the file.
        found: u32,
        /// Version supported by this binary.
        supported: u32,
    },

    /// Failed to serialize JSON output.
    #[error("failed to serialize JSON output: {0}")]
    Json(#[from] serde_json::Error),
}
