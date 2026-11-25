/// Why a rookbin could not be read.
#[derive(Debug, thiserror::Error)]
pub enum RookbinError {
    /// The text is not JSON, or not JSON a rookbin's types read.
    #[error("not a rookbin's JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// The JSON names another format.
    #[error("not a rookbin: its format is {found:?}")]
    Format {
        /// The format it names.
        found: String,
    },
    /// The JSON is a rookbin of a version this crate does not read.
    #[error("rookbin version {found} is not read here; this reads version {supported}")]
    Version {
        /// The version it carries.
        found: u64,
        /// The version this crate reads.
        supported: u32,
    },
    /// The rookbin refers to what it does not hold.
    #[error("the rookbin does not hold together: {0}")]
    Invalid(String),
}

impl RookbinError {
    pub(crate) fn invalid(message: String) -> RookbinError {
        RookbinError::Invalid(message)
    }
}
