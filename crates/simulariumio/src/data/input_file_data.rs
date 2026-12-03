//! Python: `data_objects/input_file_data.py`

use crate::constants::binary_settings;
use crate::error::{Result, SimulariumError};

/// The contents of one input file, already loaded into memory.
///
/// The Python class holds a path *or* the contents and opens the file itself.
/// This crate must also run in a browser, where there is no file system, so
/// reading files is the caller's job (the CLI reads from disk, the web app
/// from a `File` object) and this type only ever holds the bytes.
///
/// Bytes rather than a `String` because some inputs are binary; text-based
/// converters call [`InputFileData::as_text`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputFileData {
    /// Optional name or path the data came from. It is never opened, only
    /// used in error messages.
    pub file_path: String,
    /// The raw file contents. `Vec<u8>` is a growable byte array (`Uint8Array`).
    pub file_contents: Vec<u8>,
}

impl InputFileData {
    /// Wraps file contents. Accepts anything convertible into bytes: a
    /// `Vec<u8>`, a `String`, a `&str`, a `&[u8]`.
    ///
    /// Fails if the contents are empty (Python raises `DataError` when
    /// neither a path nor contents are given).
    pub fn new(file_contents: impl Into<Vec<u8>>) -> Result<Self> {
        let file_contents = file_contents.into();
        if file_contents.is_empty() {
            return Err(SimulariumError::data(
                "Please provide file_contents to create an InputFileData",
            ));
        }
        Ok(Self {
            file_path: String::new(),
            file_contents,
        })
    }

    /// Records where the contents came from, for error messages.
    pub fn with_path(mut self, file_path: impl Into<String>) -> Self {
        self.file_path = file_path.into();
        self
    }

    /// The contents as raw bytes (Python: `get_contents()` for binary files).
    pub fn as_bytes(&self) -> &[u8] {
        &self.file_contents
    }

    /// The contents as text (Python: `get_contents()` for text files).
    ///
    /// Rust strings are always valid UTF-8, so this is where a binary file
    /// handed to a text converter is caught; the result is an `InputData` error.
    pub fn as_text(&self) -> Result<&str> {
        std::str::from_utf8(&self.file_contents).map_err(|error| {
            let which = if self.file_path.is_empty() {
                "input file"
            } else {
                &self.file_path
            };
            SimulariumError::input(format!("{which} is not a text file: {error}"))
        })
    }

    /// Is this a binary `.simularium` file (as opposed to a JSON one)?
    /// Binary files start with the 16 bytes `SIMULARIUMBINARY`.
    pub fn is_binary(&self) -> bool {
        self.file_contents
            .starts_with(binary_settings::FILE_IDENTIFIER.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_contents_are_rejected() {
        assert!(matches!(
            InputFileData::new(""),
            Err(SimulariumError::Data(_))
        ));
    }

    // Python: test_input_file_data.py
    #[test]
    fn detects_binary_files() {
        assert!(
            !InputFileData::new("{\"trajectoryInfo\": {}}")
                .unwrap()
                .is_binary()
        );
        let mut bytes = b"SIMULARIUMBINARY".to_vec();
        bytes.extend_from_slice(&[64, 0, 0, 0]);
        assert!(InputFileData::new(bytes).unwrap().is_binary());
    }

    #[test]
    fn binary_contents_are_not_text() {
        let file = InputFileData::new(vec![0x89, 0x48, 0x44, 0x46, 0xff])
            .unwrap()
            .with_path("test.h5");
        let error = file.as_text().unwrap_err();
        assert!(matches!(error, SimulariumError::InputData(_)));
        assert!(error.to_string().contains("test.h5"));
        assert_eq!(InputFileData::new("abc").unwrap().as_text().unwrap(), "abc");
    }
}
