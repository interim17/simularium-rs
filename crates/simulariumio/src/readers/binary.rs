//! Parsing the binary flavour of `.simularium`
//! (Python: `readers/simularium_binary_reader.py`).
//!
//! The layout is described at the top of `writers/binary.rs`. Python views
//! the whole file as a numpy array of 32-bit integers and indexes into it;
//! here every read goes through the private `Bytes` type below, which checks bounds and returns an
//! error (never a panic) when a file is truncated or its offsets point
//! outside the data.

use crate::constants::{binary_block_type, binary_settings};
use crate::error::{Result, SimulariumError};
use crate::file_format::{FrameInfo, PlotDataBlock, SimulariumFile, SpatialData, TrajectoryInfo};
use serde::de::DeserializeOwned;

const BYTES_PER_VALUE: usize = binary_settings::BYTES_PER_VALUE;

/// A bounds-checked view of the file's bytes.
///
/// A "newtype": a struct with one unnamed field, used to hang methods on a
/// borrowed slice. `'a` ties it to the lifetime of the file contents.
#[derive(Clone, Copy)]
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    /// The `len` bytes starting at `offset`, or an error if the file is too short.
    fn slice(self, offset: usize, len: usize) -> Result<&'a [u8]> {
        // `checked_add` returns None on overflow instead of wrapping around;
        // `get(range)` returns None instead of panicking when out of range.
        offset
            .checked_add(len)
            .and_then(|end| self.0.get(offset..end))
            .ok_or_else(|| {
                SimulariumError::input(format!(
                    "binary simularium file is truncated or corrupt \
                     (needs {len} bytes at offset {offset}, file has {})",
                    self.0.len()
                ))
            })
    }

    fn four(self, offset: usize) -> Result<[u8; 4]> {
        let bytes = self.slice(offset, BYTES_PER_VALUE)?;
        // A 4-byte slice always converts to a `[u8; 4]`; the fallback is unreachable.
        Ok(bytes.try_into().unwrap_or([0; 4]))
    }

    /// A little-endian `u32` at a byte offset, as a `usize` for indexing.
    fn u32(self, offset: usize) -> Result<usize> {
        Ok(u32::from_le_bytes(self.four(offset)?) as usize)
    }

    /// A little-endian `f32` at a byte offset.
    fn f32(self, offset: usize) -> Result<f32> {
        Ok(f32::from_le_bytes(self.four(offset)?))
    }
}

/// Where each block of a binary file is (Python: `BinaryBlockInfo`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinaryBlockInfo {
    pub n_blocks: usize,
    pub block_offsets: Vec<usize>,
    pub block_types: Vec<u32>,
    pub block_lengths: Vec<usize>,
}

/// Parses the header of a binary `.simularium` file
/// (Python: `_parse_binary_header`).
pub fn parse_binary_header(data: &[u8]) -> Result<BinaryBlockInfo> {
    let bytes = Bytes(data);
    let identifier = binary_settings::FILE_IDENTIFIER.as_bytes();
    if bytes.slice(0, identifier.len())? != identifier {
        return Err(SimulariumError::input(
            "not a binary simularium file (it does not start with SIMULARIUMBINARY)",
        ));
    }
    let mut position = identifier.len();
    // header length (unused), version, number of blocks
    let binary_version = bytes.u32(position + BYTES_PER_VALUE)?;
    let n_blocks = bytes.u32(position + 2 * BYTES_PER_VALUE)?;
    if binary_version != binary_settings::VERSION as usize {
        return Err(SimulariumError::data(format!(
            "Binary file parsing only implemented for version > 1 up to current version {}, \
             found {binary_version}",
            binary_settings::VERSION
        )));
    }
    position += binary_settings::HEADER_CONSTANT_N_VALUES * BYTES_PER_VALUE;
    // Check the block table is really there before allocating for `n_blocks`
    // entries: a corrupt count could otherwise ask for gigabytes.
    let table_len = n_blocks
        .checked_mul(binary_settings::HEADER_N_VALUES_PER_BLOCK * BYTES_PER_VALUE)
        .ok_or_else(|| {
            SimulariumError::input("binary simularium file has an impossible block count")
        })?;
    bytes.slice(position, table_len)?;
    let mut info = BinaryBlockInfo {
        n_blocks,
        block_offsets: Vec::with_capacity(n_blocks),
        block_types: Vec::with_capacity(n_blocks),
        block_lengths: Vec::with_capacity(n_blocks),
    };
    for _ in 0..n_blocks {
        info.block_offsets.push(bytes.u32(position)?);
        info.block_types
            .push(bytes.u32(position + BYTES_PER_VALUE)? as u32);
        info.block_lengths
            .push(bytes.u32(position + 2 * BYTES_PER_VALUE)?);
        position += binary_settings::HEADER_N_VALUES_PER_BLOCK * BYTES_PER_VALUE;
    }
    Ok(info)
}

/// Reads a block's own header and checks it agrees with the file header
/// (Python: `_binary_block_type`). Returns the block type.
fn binary_block_type(
    block_index: usize,
    block_info: &BinaryBlockInfo,
    bytes: Bytes,
) -> Result<u32> {
    let block_offset = block_info.block_offsets[block_index];
    let block_type = bytes.u32(block_offset)? as u32;
    if block_type != block_info.block_types[block_index] {
        return Err(SimulariumError::data(format!(
            "Block type is not consistent for block #{block_index} : \
             {block_type} from block != {} from header",
            block_info.block_types[block_index]
        )));
    }
    let block_length = bytes.u32(block_offset + BYTES_PER_VALUE)?;
    if block_length != block_info.block_lengths[block_index] {
        return Err(SimulariumError::data(format!(
            "Block length is not consistent for block #{block_index} : \
             {block_length} from block != {} from header",
            block_info.block_lengths[block_index]
        )));
    }
    Ok(block_type)
}

/// Parses a JSON block (Python: `_binary_block_json`).
///
/// Generic over the type to produce: `T: DeserializeOwned` means "any type
/// serde can build from JSON without borrowing from the input". The caller
/// picks `T` through the type it assigns the result to.
fn binary_block_json<T: DeserializeOwned>(
    block_index: usize,
    block_info: &BinaryBlockInfo,
    bytes: Bytes,
) -> Result<T> {
    let block_header_n_bytes = binary_settings::BLOCK_HEADER_N_VALUES * BYTES_PER_VALUE;
    let length = block_info.block_lengths[block_index]
        .checked_sub(block_header_n_bytes)
        .ok_or_else(|| SimulariumError::input(format!("block #{block_index} is too short")))?;
    let json_bytes = bytes.slice(
        block_info.block_offsets[block_index] + block_header_n_bytes,
        length,
    )?;
    // the text is padded with zero bytes up to a multiple of 4; drop them
    let end = json_bytes
        .iter()
        .rposition(|byte| *byte != 0)
        .map_or(0, |last| last + 1);
    serde_json::from_slice(&json_bytes[..end]).map_err(|error| {
        SimulariumError::input(format!("block #{block_index} is not valid JSON: {error}"))
    })
}

/// Parses a binary spatial data block (Python: `_binary_block_spatial_data`).
fn binary_block_spatial_data(
    block_index: usize,
    block_info: &BinaryBlockInfo,
    bytes: Bytes,
) -> Result<SpatialData> {
    let block_offset = block_info.block_offsets[block_index];
    let header_offset = block_offset + binary_settings::BLOCK_HEADER_N_VALUES * BYTES_PER_VALUE;
    let version = bytes.u32(header_offset)? as u32;
    let n_frames = bytes.u32(header_offset + BYTES_PER_VALUE)?;
    let table_offset =
        header_offset + binary_settings::SPATIAL_BLOCK_HEADER_CONSTANT_N_VALUES * BYTES_PER_VALUE;
    let per_frame = binary_settings::SPATIAL_BLOCK_HEADER_N_VALUES_PER_FRAME * BYTES_PER_VALUE;
    // as in the header: make sure the table exists before trusting `n_frames`
    let table_len = n_frames.checked_mul(per_frame).ok_or_else(|| {
        SimulariumError::input("binary simularium file has an impossible frame count")
    })?;
    bytes.slice(table_offset, table_len)?;

    let frame_header_n_bytes = binary_settings::FRAME_HEADER_N_VALUES * BYTES_PER_VALUE;
    let mut bundle_data = Vec::with_capacity(n_frames);
    // Frames are stored back to back right after the table.
    let mut frame_offset = table_offset + table_len;
    for index in 0..n_frames {
        let frame_length = bytes.u32(table_offset + index * per_frame + BYTES_PER_VALUE)?;
        let frame = bytes.slice(frame_offset, frame_length)?;
        if frame_length < frame_header_n_bytes || frame_length % BYTES_PER_VALUE != 0 {
            return Err(SimulariumError::input(format!(
                "frame {index} has an invalid length {frame_length}"
            )));
        }
        // `as_chunks::<4>()` views the bytes as a list of `[u8; 4]` arrays
        // (plus a remainder, empty here since the length is a multiple of 4);
        // each array becomes an f32 and is widened to the f64 the data
        // objects use.
        let (values, _remainder) = frame[frame_header_n_bytes..].as_chunks::<BYTES_PER_VALUE>();
        let data = values
            .iter()
            .map(|value| f64::from(f32::from_le_bytes(*value)))
            .collect();
        bundle_data.push(FrameInfo {
            frame_number: bytes.u32(frame_offset)?,
            time: f64::from(bytes.f32(frame_offset + BYTES_PER_VALUE)?),
            n_agents: Some(bytes.u32(frame_offset + 2 * BYTES_PER_VALUE)?),
            data,
        });
        frame_offset += frame_length;
    }
    Ok(SpatialData {
        version,
        msg_type: 1,
        bundle_start: bundle_data.first().map_or(0, |frame| frame.frame_number),
        bundle_size: n_frames,
        bundle_data,
    })
}

/// Parses the contents of a binary `.simularium` file
/// (Python: `SimulariumBinaryReader.load_binary`).
///
/// Unknown block types are skipped; if a block type occurs twice the last one
/// wins. A file without trajectory info or spatial data is a `MissingData` error.
pub fn load_binary(data: &[u8]) -> Result<SimulariumFile> {
    let bytes = Bytes(data);
    let block_info = parse_binary_header(data)?;
    // `Option<T>` starts as None and is filled in when the block is found.
    let mut trajectory_info: Option<TrajectoryInfo> = None;
    let mut spatial_data: Option<SpatialData> = None;
    let mut plot_data: Option<PlotDataBlock> = None;
    for block_index in 0..block_info.n_blocks {
        match binary_block_type(block_index, &block_info, bytes)? {
            binary_block_type::TRAJ_INFO_JSON => {
                trajectory_info = Some(binary_block_json(block_index, &block_info, bytes)?);
            }
            binary_block_type::SPATIAL_DATA_JSON => {
                spatial_data = Some(binary_block_json(block_index, &block_info, bytes)?);
            }
            binary_block_type::SPATIAL_DATA_BINARY => {
                spatial_data = Some(binary_block_spatial_data(block_index, &block_info, bytes)?);
            }
            binary_block_type::PLOT_DATA_JSON => {
                plot_data = Some(binary_block_json(block_index, &block_info, bytes)?);
            }
            // `_` matches every other value: block types this version does not know
            _ => {}
        }
    }
    Ok(SimulariumFile {
        trajectory_info: trajectory_info
            .ok_or_else(|| SimulariumError::missing("trajectoryInfo"))?,
        spatial_data: spatial_data.ok_or_else(|| SimulariumError::missing("spatialData"))?,
        plot_data: plot_data.unwrap_or_default(),
    })
}
