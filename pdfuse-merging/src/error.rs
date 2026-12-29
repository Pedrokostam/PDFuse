use pdfuse_parameters::path::SafePath;
use pdfuse_sizing::{paper::CustomPage, Unit};
use pdfuse_utils::write_t;
use std::{fmt::Display,  process::ExitStatus};
use thiserror::Error;

#[derive(Error,Debug)]
pub enum LibreConversionError {
    #[error(transparent)]
    Process(#[from]std::io::Error),
    #[error("Conversion failed: {0}")]
    Status(ExitStatus),
    #[error("Libre executable not found")]
    LibreMissing,
    #[error(transparent)]
    TempDirForbidden(std::io::Error),
}

#[derive(Debug, Error)]
pub enum DocumentLoadError {
    #[error(transparent)]
    Io(#[from]std::io::Error),
    #[error(transparent)]
    LibreConversion(#[from]LibreConversionError),
    #[error(transparent)]
    InvalidFile(#[from]lopdf::Error),
    #[error(transparent)]
    InvalidImage(#[from]ImageLoadError),
}

#[derive(Debug, Error)]
pub enum ImageLoadError {
    UnknownFormat(SafePath),
    UnknownPixelType(SafePath),
    UnreadableFile(#[from] std::io::Error),
    MarginTooLarge {
        path: SafePath,
        page: CustomPage,
        margin: CustomPage,
    },
}
impl Display for ImageLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImageLoadError::UnknownFormat(p) => write_t!(f, "error.image_invalid_format", path = p),
            ImageLoadError::UnknownPixelType(p) => {
                write_t!(f, "error.image_invalid_pixel_type", path = p)
            }
            ImageLoadError::UnreadableFile(error) => {
                write!(f, "{}", error)
            }
            ImageLoadError::MarginTooLarge { path, page, margin } => write_t!(
                f,
                "error.margin_too_large",
                path = path,
                page = page.as_unit_string(Unit::Millimeter),
                margin = margin.as_unit_string(Unit::Millimeter)
            ),
        }
    }
}
#[derive(Debug)]
pub struct PageSizeParseError;
impl Display for PageSizeParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write_t!(f, "error.page_parse")
    }
}
impl std::error::Error for PageSizeParseError {}
