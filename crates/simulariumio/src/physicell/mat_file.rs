//! A small reader for MATLAB `.mat` files: just enough to get one numeric
//! matrix out by name (Python: `scipy.io.loadmat(path)["cells"]`).
//!
//! There are two file formats in the wild and both are handled:
//!
//! - **Level 4**, the format of MATLAB 4. This is what PhysiCell (through
//!   BioFVM) actually writes: per variable a 20-byte header, the name, then
//!   the numbers.
//! - **Level 5** (MATLAB 5 to 7.2), which a file gets when it is re-saved from
//!   MATLAB, Octave or scipy. Variables are tagged "data elements" and may be
//!   zlib-compressed.
//!
//! Level 7.3 files are HDF5 and are rejected (scipy rejects them too).
//!
//! Like scipy, the two are told apart by the first four bytes: a Level 4 file
//! starts with a small integer (so at least one byte is zero), a Level 5 file
//! with text.
//!
//! Nothing here trusts the file: every read is bounds-checked and a size is
//! compared with the bytes that are really there *before* anything is
//! allocated, so a truncated or corrupt file gives an error message, never a
//! panic or a huge allocation.

use super::LoadResult;

/// A matrix of numbers read from a `.mat` file.
///
/// MATLAB stores matrices column by column ("column-major"), so `data` holds
/// column 0 top to bottom, then column 1, and so on. Every numeric type is
/// widened to `f64`, which holds all values PhysiCell writes exactly.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MatMatrix {
    pub rows: usize,
    pub cols: usize,
    data: Vec<f64>,
}

impl MatMatrix {
    /// The values of one row, left to right (numpy: `matrix[row, :]`).
    ///
    /// The caller must pass `row < self.rows`; a larger row gives an empty
    /// result rather than a panic.
    pub fn row(&self, row: usize) -> Vec<f64> {
        if row >= self.rows {
            return Vec::new();
        }
        // In column-major order the values of one row are `rows` apart.
        self.data
            .iter()
            .skip(row)
            .step_by(self.rows)
            .copied()
            .collect()
    }
}

/// Reads the matrix called `name` from the contents of a `.mat` file.
/// If the file holds several variables of that name the last one wins, as in
/// the dict that scipy returns.
pub(crate) fn read_matrix(bytes: &[u8], name: &str) -> LoadResult<MatMatrix> {
    let Some(first_four) = bytes.get(..4) else {
        return Err("the .mat file is too short".to_string());
    };
    if bytes.starts_with(b"\x89HDF") {
        return Err(HDF5_MESSAGE.to_string());
    }
    let found = if first_four.contains(&0) {
        read_level_4(bytes, name)?
    } else {
        read_level_5(bytes, name)?
    };
    // `ok_or_else` turns the `Option` into a `Result` (Python: KeyError)
    found.ok_or_else(|| format!("the .mat file has no matrix named '{name}'"))
}

const HDF5_MESSAGE: &str = "MAT-file version 7.3 (HDF5) is not supported, \
                            please save the file in an older MAT-file format";

/// Refuse to inflate a compressed variable beyond this many bytes (1 GiB): a
/// few corrupt bytes can otherwise claim to expand to more memory than exists.
const MAX_DECOMPRESSED_BYTES: usize = 1 << 30;

// ─── READING BYTES ──────────────────────────────────────────────────────────

/// A read position in a byte slice, plus the byte order of the file.
///
/// The lifetime `'a` ties the slices handed out by [`Cursor::take`] to the
/// file contents they point into: they are views, not copies.
struct Cursor<'a> {
    bytes: &'a [u8],
    position: usize,
    big_endian: bool,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8], big_endian: bool) -> Self {
        Self {
            bytes,
            position: 0,
            big_endian,
        }
    }

    fn remaining(&self) -> usize {
        self.bytes.len() - self.position
    }

    /// The next `count` bytes, or an error if the file ends before that.
    fn take(&mut self, count: usize) -> LoadResult<&'a [u8]> {
        // `checked_add` returns `None` instead of wrapping around on overflow;
        // `get` returns `None` instead of panicking when out of range.
        let slice = self
            .position
            .checked_add(count)
            .and_then(|end| self.bytes.get(self.position..end))
            .ok_or_else(|| {
                format!(
                    "the .mat file is truncated or corrupt: {count} bytes expected at byte {}, \
                     {} left",
                    self.position,
                    self.remaining()
                )
            })?;
        self.position += count;
        Ok(slice)
    }

    /// Skips up to `count` bytes (padding may be missing at the very end).
    fn skip_padding(&mut self, count: usize) {
        self.position += count.min(self.remaining());
    }

    fn u32(&mut self) -> LoadResult<u32> {
        let mut four = [0u8; 4];
        four.copy_from_slice(self.take(4)?);
        Ok(if self.big_endian {
            u32::from_be_bytes(four)
        } else {
            u32::from_le_bytes(four)
        })
    }

    /// A header integer that is a count or size, as `usize`. Negative values
    /// (the formats use signed 32-bit integers) are rejected.
    fn size(&mut self, what: &str) -> LoadResult<usize> {
        let value = self.u32()? as i32; // reinterpret the same 4 bytes as signed
        usize::try_from(value).map_err(|_| format!("the .mat file has an invalid {what}: {value}"))
    }
}

/// The number types a `.mat` file can store matrix values in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NumberType {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    I64,
    U64,
    F32,
    F64,
}

impl NumberType {
    /// Bytes per value.
    fn size(self) -> usize {
        match self {
            Self::I8 | Self::U8 => 1,
            Self::I16 | Self::U16 => 2,
            Self::I32 | Self::U32 | Self::F32 => 4,
            Self::I64 | Self::U64 | Self::F64 => 8,
        }
    }

    /// Decodes a run of values of this type into `f64`s. Trailing bytes that
    /// do not make up a whole value are ignored.
    fn decode(self, bytes: &[u8], big_endian: bool) -> Vec<f64> {
        // The ten cases differ only in the type, and Rust has no way to pass
        // "a number type" to a function at runtime, so a small local macro
        // stamps out the same code for each type. `$number:ty` captures a
        // type; inside, `$number` is replaced by it.
        macro_rules! decode_as {
            ($number:ty) => {{
                const SIZE: usize = std::mem::size_of::<$number>();
                bytes
                    // consecutive, non-overlapping windows of SIZE bytes
                    .chunks_exact(SIZE)
                    .map(|chunk| {
                        // `from_le_bytes` wants a fixed-size array, not a slice
                        let mut array = [0u8; SIZE];
                        array.copy_from_slice(chunk);
                        let value = if big_endian {
                            <$number>::from_be_bytes(array)
                        } else {
                            <$number>::from_le_bytes(array)
                        };
                        value as f64
                    })
                    .collect()
            }};
        }
        match self {
            Self::I8 => decode_as!(i8),
            Self::U8 => decode_as!(u8),
            Self::I16 => decode_as!(i16),
            Self::U16 => decode_as!(u16),
            Self::I32 => decode_as!(i32),
            Self::U32 => decode_as!(u32),
            Self::I64 => decode_as!(i64),
            Self::U64 => decode_as!(u64),
            Self::F32 => decode_as!(f32),
            Self::F64 => decode_as!(f64),
        }
    }
}

/// Builds the result once the shape and the raw values are known.
fn build_matrix(
    rows: usize,
    cols: usize,
    number_type: NumberType,
    values: &[u8],
    big_endian: bool,
) -> LoadResult<MatMatrix> {
    let needed_bytes = rows
        .checked_mul(cols)
        .and_then(|count| count.checked_mul(number_type.size()));
    // `Some(n) if ...` is a pattern with a guard: it matches only when the
    // multiplication did not overflow AND the bytes are there.
    let needed_bytes = match needed_bytes {
        Some(needed) if needed <= values.len() => needed,
        _ => {
            return Err(format!(
                "the .mat file is truncated or corrupt: a {rows} x {cols} matrix does not fit \
                 in the {} bytes stored for it",
                values.len()
            ));
        }
    };
    Ok(MatMatrix {
        rows,
        cols,
        data: number_type.decode(&values[..needed_bytes], big_endian),
    })
}

// ─── LEVEL 4 ────────────────────────────────────────────────────────────────

/// Level 4: variables one after another until the end of the file. Each is
///
/// ```text
/// 5 x int32   type, rows, cols, has-imaginary-part, name length
/// name        `name length` bytes, normally ending in a 0 byte
/// values      rows x cols numbers, column by column
/// ```
///
/// The `type` integer is read as four decimal digits `MOPT`: M = byte order
/// of the machine that wrote the file, O = always 0, P = number type,
/// T = 0 for a plain numeric matrix (1 = text, 2 = sparse).
fn read_level_4(bytes: &[u8], name: &str) -> LoadResult<Option<MatMatrix>> {
    // scipy's test for byte order: read the first type integer as
    // little-endian; a value that is not a plausible MOPT was written
    // big-endian. (0 reads the same both ways and counts as little-endian.)
    let big_endian = Cursor::new(bytes, false).u32()? > 5000;
    let mut cursor = Cursor::new(bytes, big_endian);
    let mut found = None;
    while cursor.remaining() > 0 {
        let mopt = cursor.u32()?;
        let rows = cursor.size("number of rows")?;
        let cols = cursor.size("number of columns")?;
        let has_imaginary_part = cursor.u32()? != 0;
        let name_length = cursor.size("name length")?;
        if mopt > 5000 || (mopt % 1000) / 100 != 0 {
            return Err(format!(
                "the .mat file is corrupt: {mopt} is not a matrix type"
            ));
        }
        let number_type = match (mopt % 100) / 10 {
            0 => NumberType::F64,
            1 => NumberType::F32,
            2 => NumberType::I32,
            3 => NumberType::I16,
            4 => NumberType::U16,
            5 => NumberType::U8,
            other => {
                return Err(format!(
                    "the .mat file is corrupt: {other} is not a number type"
                ));
            }
        };
        let matrix_kind = mopt % 10;
        let variable_name = strip_zero_bytes(cursor.take(name_length)?);
        // Whatever the kind, `rows x cols` numbers follow, twice that for
        // complex numbers, so other variables can be stepped over.
        let value_bytes = rows
            .checked_mul(cols)
            .and_then(|count| count.checked_mul(number_type.size()))
            .and_then(|size| size.checked_mul(if has_imaginary_part { 2 } else { 1 }))
            .ok_or("the .mat file is corrupt: impossible matrix size")?;
        let values = cursor.take(value_bytes)?;
        if variable_name != name.as_bytes() {
            continue;
        }
        if matrix_kind != 0 || has_imaginary_part {
            return Err(format!(
                "'{name}' in the .mat file is not a matrix of real numbers"
            ));
        }
        found = Some(build_matrix(rows, cols, number_type, values, big_endian)?);
    }
    Ok(found)
}

/// Removes 0 bytes from both ends of a name, as scipy does. Names are
/// normally stored with one at the end; BioFVM writes none.
fn strip_zero_bytes(mut name: &[u8]) -> &[u8] {
    // `[rest @ .., 0]` is a slice pattern: "ends with a 0 byte; call the part
    // before it `rest`".
    while let [rest @ .., 0] = name {
        name = rest;
    }
    while let [0, rest @ ..] = name {
        name = rest;
    }
    name
}

// ─── LEVEL 5 ────────────────────────────────────────────────────────────────

// Data element types ("mi" types) of the Level 5 format.
const MI_INT8: u32 = 1;
const MI_UINT8: u32 = 2;
const MI_INT16: u32 = 3;
const MI_UINT16: u32 = 4;
const MI_INT32: u32 = 5;
const MI_UINT32: u32 = 6;
const MI_SINGLE: u32 = 7;
const MI_DOUBLE: u32 = 9;
const MI_INT64: u32 = 12;
const MI_UINT64: u32 = 13;
const MI_MATRIX: u32 = 14;
const MI_COMPRESSED: u32 = 15;

/// Array classes 6 to 15 are the numeric ones (double, single, int8 ... uint64);
/// the others are cell arrays, structs, objects, text and sparse matrices.
const NUMERIC_CLASSES: std::ops::RangeInclusive<u32> = 6..=15;
/// Bit of the array flags that says the matrix has an imaginary part.
const COMPLEX_FLAG: u32 = 0x0800;

/// Level 5: a 128-byte header (116 bytes of text, then version and a
/// two-character byte order mark), followed by data elements. Each element
/// has an 8-byte tag (type, size) and then `size` bytes. A variable is an
/// element of type "matrix", or a "compressed" element that inflates to one.
fn read_level_5(bytes: &[u8], name: &str) -> LoadResult<Option<MatMatrix>> {
    let Some(header) = bytes.get(..128) else {
        return Err("this is not a .mat file (it is too short)".to_string());
    };
    // The writer stores the 16-bit number 0x4D49 ("MI"); a little-endian
    // machine writes the low byte first, so its files read "IM".
    let big_endian = match &header[126..128] {
        b"IM" => false,
        b"MI" => true,
        _ => return Err("this is not a .mat file (no byte order mark)".to_string()),
    };
    let major_version = if big_endian { header[124] } else { header[125] };
    if major_version == 2 {
        return Err(HDF5_MESSAGE.to_string());
    }
    let mut cursor = Cursor::new(&bytes[128..], big_endian);
    let mut found = None;
    while cursor.remaining() > 0 {
        let element_type = cursor.u32()?;
        let size = cursor.size("element size")?;
        let data = cursor.take(size)?;
        let matrix = match element_type {
            MI_MATRIX => read_matrix_element(data, big_endian, name)?,
            MI_COMPRESSED => {
                let inflated = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(
                    data,
                    MAX_DECOMPRESSED_BYTES,
                )
                .map_err(|error| {
                    format!("the .mat file has a corrupt compressed variable: {error}")
                })?;
                let mut inner = Cursor::new(&inflated, big_endian);
                let inner_type = inner.u32()?;
                let inner_size = inner.size("element size")?;
                let inner_data = inner.take(inner_size)?;
                if inner_type == MI_MATRIX {
                    read_matrix_element(inner_data, big_endian, name)?
                } else {
                    None
                }
            }
            // anything else is not a variable; step over it
            _ => None,
        };
        // Keep the latest match. `Option::or` returns `matrix` if it is
        // `Some`, otherwise the earlier `found`.
        found = matrix.or(found);
    }
    Ok(found)
}

/// One sub-element of a matrix element: its type and its bytes.
///
/// Sub-elements are padded to a multiple of 8 bytes, and those of 1 to 4
/// bytes use a packed form where size and type share the first four bytes
/// and the data sits in the next four.
fn read_sub_element<'a>(cursor: &mut Cursor<'a>) -> LoadResult<(u32, &'a [u8])> {
    let first = cursor.u32()?;
    let packed_size = (first >> 16) as usize;
    if packed_size != 0 {
        if packed_size > 4 {
            return Err("the .mat file is corrupt: invalid small data element".to_string());
        }
        let data = cursor.take(4)?;
        return Ok((first & 0xffff, &data[..packed_size]));
    }
    let size = cursor.size("element size")?;
    let data = cursor.take(size)?;
    cursor.skip_padding((8 - size % 8) % 8);
    Ok((first, data))
}

/// Reads a matrix element if it is the variable called `name`; `Ok(None)` if
/// it is some other variable. The element holds, in this order: array flags,
/// dimensions, name, values (and imaginary values).
fn read_matrix_element(data: &[u8], big_endian: bool, name: &str) -> LoadResult<Option<MatMatrix>> {
    let mut cursor = Cursor::new(data, big_endian);
    if cursor.remaining() == 0 {
        return Ok(None); // an empty matrix element is how "no value" is saved
    }
    let (_, flag_bytes) = read_sub_element(&mut cursor)?;
    let flags = Cursor::new(flag_bytes, big_endian).u32()?;
    let (_, dimension_bytes) = read_sub_element(&mut cursor)?;
    let (_, variable_name) = read_sub_element(&mut cursor)?;
    if variable_name != name.as_bytes() {
        return Ok(None);
    }
    if !NUMERIC_CLASSES.contains(&(flags & 0xff)) || flags & COMPLEX_FLAG != 0 {
        return Err(format!(
            "'{name}' in the .mat file is not a matrix of real numbers"
        ));
    }
    let mut dimensions = Cursor::new(dimension_bytes, big_endian);
    if dimension_bytes.len() != 8 {
        return Err(format!(
            "'{name}' in the .mat file has {} dimensions, expected a matrix with 2",
            dimension_bytes.len() / 4
        ));
    }
    let rows = dimensions.size("number of rows")?;
    let cols = dimensions.size("number of columns")?;
    // The values may be stored in a smaller type than the matrix's class:
    // MATLAB saves a matrix of small whole numbers as bytes to save space.
    let (value_type, values) = read_sub_element(&mut cursor)?;
    let number_type = match value_type {
        MI_INT8 => NumberType::I8,
        MI_UINT8 => NumberType::U8,
        MI_INT16 => NumberType::I16,
        MI_UINT16 => NumberType::U16,
        MI_INT32 => NumberType::I32,
        MI_UINT32 => NumberType::U32,
        MI_SINGLE => NumberType::F32,
        MI_DOUBLE => NumberType::F64,
        MI_INT64 => NumberType::I64,
        MI_UINT64 => NumberType::U64,
        other => {
            return Err(format!(
                "the .mat file is corrupt: {other} is not a number type"
            ));
        }
    };
    build_matrix(rows, cols, number_type, values, big_endian).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Level 4 variable the way BioFVM writes it (name without a 0 byte).
    fn level_4(name: &str, rows: u32, cols: u32, values: &[f64]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for header_value in [0, rows, cols, 0, name.len() as u32] {
            bytes.extend_from_slice(&header_value.to_le_bytes());
        }
        bytes.extend_from_slice(name.as_bytes());
        for value in values {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn reads_level_4_by_name() {
        let mut bytes = level_4("mesh", 1, 2, &[9.0, 8.0]);
        bytes.extend(level_4("cells", 2, 3, &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]));
        let matrix = read_matrix(&bytes, "cells").unwrap();
        assert_eq!((matrix.rows, matrix.cols), (2, 3));
        // column-major: [1 3 5; 2 4 6]
        assert_eq!(matrix.row(0), [1.0, 3.0, 5.0]);
        assert_eq!(matrix.row(1), [2.0, 4.0, 6.0]);
        assert!(matrix.row(2).is_empty());
        assert_eq!(read_matrix(&bytes, "mesh").unwrap().row(0), [9.0, 8.0]);
        let error = read_matrix(&bytes, "nope").unwrap_err();
        assert!(error.contains("no matrix named 'nope'"), "{error}");
    }

    #[test]
    fn reads_level_4_big_endian_integers_with_terminated_name() {
        // MOPT 1020: big-endian (M = 1), 32-bit integers (P = 2), full matrix
        let mut bytes = Vec::new();
        for header_value in [1020u32, 1, 3, 0, 6] {
            bytes.extend_from_slice(&header_value.to_be_bytes());
        }
        bytes.extend_from_slice(b"cells\0");
        for value in [-1i32, 0, 70000] {
            bytes.extend_from_slice(&value.to_be_bytes());
        }
        let matrix = read_matrix(&bytes, "cells").unwrap();
        assert_eq!(matrix.row(0), [-1.0, 0.0, 70000.0]);
    }

    #[test]
    fn empty_level_4_matrix() {
        let matrix = read_matrix(&level_4("cells", 27, 0, &[]), "cells").unwrap();
        assert_eq!((matrix.rows, matrix.cols), (27, 0));
        assert!(matrix.row(5).is_empty());
    }

    #[test]
    fn every_truncation_of_a_level_4_file_is_an_error_or_a_matrix() {
        let bytes = level_4("cells", 2, 2, &[1.0, 2.0, 3.0, 4.0]);
        for length in 0..bytes.len() {
            assert!(
                read_matrix(&bytes[..length], "cells").is_err(),
                "{length} bytes"
            );
        }
        // sizes that cannot be true must not allocate or overflow
        let mut huge = level_4("cells", 2, 2, &[1.0, 2.0, 3.0, 4.0]);
        huge[4..8].copy_from_slice(&0x7fff_ffffu32.to_le_bytes());
        huge[8..12].copy_from_slice(&0x7fff_ffffu32.to_le_bytes());
        assert!(read_matrix(&huge, "cells").is_err());
        let mut negative = level_4("cells", 2, 2, &[1.0, 2.0, 3.0, 4.0]);
        negative[4..8].copy_from_slice(&(-2i32).to_le_bytes());
        assert!(read_matrix(&negative, "cells").is_err());
    }

    #[test]
    fn rejects_text_complex_and_hdf5() {
        let mut text = level_4("cells", 1, 1, &[65.0]);
        text[0] = 1; // MOPT 0001: a text matrix
        assert!(read_matrix(&text, "cells").is_err());
        let mut complex = level_4("cells", 1, 1, &[1.0, 2.0]);
        complex[12] = 1;
        assert!(read_matrix(&complex, "cells").is_err());
        // ... but they can be stepped over to reach another variable
        complex.extend(level_4("other", 1, 1, &[7.0]));
        assert_eq!(read_matrix(&complex, "other").unwrap().row(0), [7.0]);

        let hdf5 = b"\x89HDF\r\n\x1a\n and so on";
        assert!(read_matrix(hdf5, "cells").unwrap_err().contains("7.3"));
        assert!(read_matrix(b"just some text, not a mat file", "cells").is_err());
        assert!(read_matrix(b"", "cells").is_err());
    }

    /// A Level 5 file with one variable, with the values stored as `u8` in
    /// the packed "small element" form, which scipy does not write (so the
    /// files in tests/data do not cover it) but MATLAB does.
    fn level_5_small(big_endian: bool) -> Vec<u8> {
        let word = |value: u32| {
            if big_endian {
                value.to_be_bytes()
            } else {
                value.to_le_bytes()
            }
        };
        let mut element = Vec::new();
        // array flags: class 6 (double)
        for value in [MI_UINT32, 8, 6, 0] {
            element.extend(word(value));
        }
        // dimensions: 1 x 3
        for value in [MI_INT32, 8, 1, 3] {
            element.extend(word(value));
        }
        // name, packed: 2 bytes of type miINT8
        element.extend(word(2 << 16 | MI_INT8));
        element.extend(b"ab\0\0");
        // values, packed: 3 bytes of type miUINT8
        element.extend(word(3 << 16 | MI_UINT8));
        element.extend([7, 8, 9, 0]);

        let mut bytes = vec![b' '; 124];
        bytes[..6].copy_from_slice(b"MATLAB");
        bytes.extend(if big_endian {
            [1, 0, b'M', b'I']
        } else {
            [0, 1, b'I', b'M']
        });
        bytes.extend(word(MI_MATRIX));
        bytes.extend(word(element.len() as u32));
        bytes.extend(element);
        bytes
    }

    #[test]
    fn reads_level_5_small_elements_in_both_byte_orders() {
        for big_endian in [false, true] {
            let bytes = level_5_small(big_endian);
            let matrix = read_matrix(&bytes, "ab").unwrap();
            assert_eq!((matrix.rows, matrix.cols), (1, 3));
            assert_eq!(matrix.row(0), [7.0, 8.0, 9.0]);
            assert!(read_matrix(&bytes, "cells").is_err());
            for length in 0..bytes.len() {
                assert!(
                    read_matrix(&bytes[..length], "ab").is_err(),
                    "{length} bytes"
                );
            }
        }
    }
}
