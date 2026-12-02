/// Why a runa-bin could not be read.
#[derive(Debug, thiserror::Error)]
pub enum RunaBinError {
    /// The text is not JSON, or not JSON a runa-bin's types read.
    #[error("not a runa-bin's JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// The JSON names another format.
    #[error("not a runa-bin: its format is {found:?}")]
    Format {
        /// The format it names.
        found: String,
    },
    /// The JSON is a runa-bin of a version this crate does not read.
    #[error(
        "runa-bin version {found} is not read here; this reads versions {oldest} to {supported}"
    )]
    Version {
        /// The version it carries.
        found: u64,
        /// The oldest version this crate reads.
        oldest: u32,
        /// The newest version this crate reads.
        supported: u32,
    },
    /// The runa-bin refers to what it does not hold.
    #[error("the runa-bin does not hold together: {0}")]
    Invalid(String),
}

impl RunaBinError {
    pub(crate) fn invalid(message: String) -> RunaBinError {
        RunaBinError::Invalid(message)
    }
}
