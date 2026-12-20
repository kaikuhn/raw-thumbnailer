use std::path::PathBuf;

/// Errors that can occur while generating a thumbnail.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("I/O error on {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("unknown or unsupported RAW format")]
    UnsupportedFormat,

    #[error("malformed {format} file: {reason}")]
    Malformed {
        format: &'static str,
        reason: &'static str,
    },

    #[error("no embedded JPEG preview found")]
    NoPreview,

    #[error("JPEG decoding failed: {0}")]
    Jpeg(#[from] jpeg_decoder::Error),

    #[error("resizing failed: {0}")]
    Resize(String),

    #[error("PNG encoding failed: {0}")]
    Png(#[from] png::EncodingError),

    #[error("invalid thumbnail size: {0}")]
    InvalidSize(u32),
}

pub type Result<T> = std::result::Result<T, Error>;
