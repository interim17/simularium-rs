//! The binary flavour of `.simularium` (Python: `writers/binary_writer.py`).
//!
//! # File layout
//!
//! Everything is little-endian and every value is 4 bytes wide.
//!
//! ```text
//! header   "SIMULARIUMBINARY"                       16 bytes
//!          header length, version (2), number of blocks (3)      3 × u32
//!          per block: offset, type, length                       3 × 3 × u32
//! block 1  trajectory info: type (1), length, JSON text, zero padding to 4 bytes
//! block 2  spatial data:    type (3), length,
//!            spatial data version, number of frames              2 × u32
//!            per frame: offset from block start, length          2 × u32 each
//!            per frame: frame number (u32), time (f32), number of agents (u32),
//!                       the frame buffer as f32 values
//! block 3  plot data:       type (2), length, JSON text, zero padding
//! ```
//!
//! Python describes this with `struct.pack` format strings; here a `Vec<u8>`
//! is appended to with `to_le_bytes()` ("this number as little-endian bytes").

use super::{
    FiberPointIds, get_frame_buffer, get_frame_buffer_size, get_trajectory_info, validate_ids,
};
use crate::constants::{binary_block_type, binary_settings, current_version};
use crate::data::TrajectoryData;
use crate::error::{Result, SimulariumError};
use crate::file_format::PlotDataBlock;
use crate::python_json::to_python_json;

const BYTES_PER_VALUE: usize = binary_settings::BYTES_PER_VALUE;

/// Size information for one output file (Python: `BinaryChunk`). When a
/// trajectory is too big for one file it is cut into several chunks, each
/// holding a run of consecutive frames.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BinaryChunk {
    /// Which frame of the trajectory this chunk starts at.
    pub first_frame_index: usize,
    /// How many frames it holds.
    pub n_frames: usize,
    /// For each of its frames, the number of 4-byte values (header included).
    pub frame_n_values: Vec<usize>,
}

impl BinaryChunk {
    /// The size in bytes of this chunk's spatial data block.
    pub fn n_bytes(&self) -> usize {
        // `iter().sum::<usize>()` adds up the values; the "turbofish"
        // `::<usize>` tells `sum` which number type to produce.
        BYTES_PER_VALUE
            * (binary_settings::BLOCK_HEADER_N_VALUES
                + binary_settings::SPATIAL_BLOCK_HEADER_CONSTANT_N_VALUES
                + binary_settings::SPATIAL_BLOCK_HEADER_N_VALUES_PER_FRAME * self.n_frames
                + self.frame_n_values.iter().sum::<usize>())
    }
}

/// The number of zero bytes needed after `n_bytes` to reach a multiple of 4.
fn padding(n_bytes: usize) -> usize {
    let remainder = n_bytes % binary_settings::BLOCK_OFFSET_BYTE_ALIGNMENT;
    if remainder > 0 {
        binary_settings::BLOCK_OFFSET_BYTE_ALIGNMENT - remainder
    } else {
        0
    }
}

/// The length of the file header in bytes.
fn header_n_bytes() -> usize {
    binary_settings::FILE_IDENTIFIER.len() + BYTES_PER_VALUE * binary_settings::HEADER_N_INT_VALUES
}

/// A JSON block: type, length, the text, zero padding to a 4-byte boundary.
fn json_block(block_type: u32, json: &str) -> Result<Vec<u8>> {
    let block_header_n_bytes = BYTES_PER_VALUE * binary_settings::BLOCK_HEADER_N_VALUES;
    let padded_len = json.len() + padding(json.len());
    let mut block = Vec::with_capacity(block_header_n_bytes + padded_len);
    push_u32(&mut block, block_type);
    push_u32(&mut block, to_u32(block_header_n_bytes + padded_len)?);
    block.extend_from_slice(json.as_bytes());
    // `resize` grows the vector to the given length, filling with zeros.
    block.resize(block_header_n_bytes + padded_len, 0);
    Ok(block)
}

/// Appends a `u32` as 4 little-endian bytes.
fn push_u32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

/// Appends an `f32` as 4 little-endian bytes.
fn push_f32(bytes: &mut Vec<u8>, value: f32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

/// Sizes and offsets are stored as `u32`; anything bigger cannot be written.
/// `try_from` is the checked conversion (a plain `as u32` would silently wrap).
fn to_u32(value: usize) -> Result<u32> {
    u32::try_from(value).map_err(|_| {
        SimulariumError::data(format!("{value} is too large for a binary simularium file"))
    })
}

/// Decides how to spread the frames over files so none exceeds `max_bytes`
/// (Python: `_chunk_files`). `fixed_n_bytes` is the space taken by everything
/// except the spatial data: file header, trajectory info and plot data.
fn chunk_files(
    frame_buffers_n_values: &[usize],
    fixed_n_bytes: usize,
    max_bytes: u64,
) -> Result<Vec<BinaryChunk>> {
    // u64 because 4 GB does not fit a `usize` on every 32-bit target.
    let max_spatial_bytes = max_bytes.saturating_sub(fixed_n_bytes as u64);
    let mut chunks = vec![BinaryChunk::default()];
    let mut current_frames_bytes = 0u64;
    for (frame_index, buffer_size) in frame_buffers_n_values.iter().enumerate() {
        // `last_mut()` borrows the newest chunk for modification. It returns
        // an Option because a Vec can be empty; this one never is.
        let n_frames_in_chunk = chunks.last().map_or(0, |chunk| chunk.n_frames);
        let spatial_header_n_values = binary_settings::BLOCK_HEADER_N_VALUES
            + binary_settings::SPATIAL_BLOCK_HEADER_CONSTANT_N_VALUES
            + binary_settings::SPATIAL_BLOCK_HEADER_N_VALUES_PER_FRAME * (n_frames_in_chunk + 1);
        let spatial_header_n_bytes = (BYTES_PER_VALUE * spatial_header_n_values) as u64;
        let frame_n_values = binary_settings::FRAME_HEADER_N_VALUES + buffer_size;
        let frame_n_bytes = (BYTES_PER_VALUE * frame_n_values) as u64;
        if frame_n_bytes > max_spatial_bytes {
            return Err(SimulariumError::data(format!(
                "Frame {frame_index} is too large for a simularium file \
                 ({frame_n_bytes} bytes), try filtering out some data."
            )));
        }
        // (Never start a new chunk while the current one is still empty:
        // that would produce a file without frames.)
        if n_frames_in_chunk > 0
            && spatial_header_n_bytes + current_frames_bytes + frame_n_bytes > max_spatial_bytes
        {
            chunks.push(BinaryChunk {
                first_frame_index: frame_index,
                ..BinaryChunk::default()
            });
            current_frames_bytes = 0;
        }
        if let Some(chunk) = chunks.last_mut() {
            chunk.n_frames += 1;
            chunk.frame_n_values.push(frame_n_values);
        }
        current_frames_bytes += frame_n_bytes;
    }
    Ok(chunks)
}

/// Shapes the trajectory for Simularium binary and returns the bytes of each
/// output file (Python: `BinaryWriter.format_trajectory_data` + `save`).
///
/// The result is a list because a trajectory larger than `max_bytes` is split
/// into several files of consecutive frames; nearly always it has exactly one
/// element. Python names the pieces `<name>_0.simularium`, `<name>_1...`.
pub fn format_trajectory_data(
    trajectory_data: &TrajectoryData,
    max_bytes: u64,
) -> Result<Vec<Vec<u8>>> {
    let agent_data = &trajectory_data.agent_data;
    let display_data = agent_data.display_data_with_defaults()?;
    let total_steps = agent_data.total_timesteps();
    let (type_ids, type_mapping) = agent_data.get_type_ids_and_mapping(&display_data)?;
    let frame_buffers_n_values: Vec<usize> = (0..total_steps)
        .map(|t| get_frame_buffer_size(t, agent_data))
        .collect();

    let plot_block = json_block(
        binary_block_type::PLOT_DATA_JSON,
        &to_python_json(&PlotDataBlock {
            version: current_version::PLOT_DATA,
            data: trajectory_data.plots.clone(),
        })?,
    )?;
    // Like Python, plan the chunks with the size of the trajectory info for
    // the whole trajectory.
    let full_info = get_trajectory_info(trajectory_data, total_steps, type_mapping.clone());
    let full_info_block = json_block(
        binary_block_type::TRAJ_INFO_JSON,
        &to_python_json(&full_info)?,
    )?;
    let fixed_n_bytes = header_n_bytes() + full_info_block.len() + plot_block.len();
    let chunks = chunk_files(&frame_buffers_n_values, fixed_n_bytes, max_bytes)?;

    let mut files = Vec::with_capacity(chunks.len());
    for chunk in &chunks {
        // Each file's trajectory info states the number of frames in THAT file.
        let info = get_trajectory_info(trajectory_data, chunk.n_frames, type_mapping.clone());
        let info_block = json_block(binary_block_type::TRAJ_INFO_JSON, &to_python_json(&info)?)?;

        // spatial data block
        let mut spatial_block = Vec::with_capacity(chunk.n_bytes());
        push_u32(&mut spatial_block, binary_block_type::SPATIAL_DATA_BINARY);
        push_u32(&mut spatial_block, to_u32(chunk.n_bytes())?);
        push_u32(&mut spatial_block, current_version::SPATIAL_DATA);
        push_u32(&mut spatial_block, to_u32(chunk.n_frames)?);
        // table of contents: where each frame starts (from the block start) and its length
        let mut frame_offset = BYTES_PER_VALUE
            * (binary_settings::BLOCK_HEADER_N_VALUES
                + binary_settings::SPATIAL_BLOCK_HEADER_CONSTANT_N_VALUES
                + binary_settings::SPATIAL_BLOCK_HEADER_N_VALUES_PER_FRAME * chunk.n_frames);
        for frame_n_values in &chunk.frame_n_values {
            let frame_n_bytes = BYTES_PER_VALUE * frame_n_values;
            push_u32(&mut spatial_block, to_u32(frame_offset)?);
            push_u32(&mut spatial_block, to_u32(frame_n_bytes)?);
            frame_offset += frame_n_bytes;
        }
        for chunk_frame_index in 0..chunk.n_frames {
            let global_frame_index = chunk.first_frame_index + chunk_frame_index;
            // Python's binary writer starts a fresh ID book for every frame
            // (its JSON writer shares one across frames); kept as is so the
            // files match.
            let mut fiber_point_ids = FiberPointIds::default();
            let frame_buffer = get_frame_buffer(
                global_frame_index,
                agent_data,
                &type_ids,
                &display_data,
                &mut fiber_point_ids,
            );
            push_u32(&mut spatial_block, to_u32(chunk_frame_index)?);
            // `as f32` narrows the 64-bit float to the file's 32 bits
            push_f32(
                &mut spatial_block,
                agent_data.times[global_frame_index] as f32,
            );
            push_u32(
                &mut spatial_block,
                to_u32(agent_data.n_agents[global_frame_index])?,
            );
            for value in frame_buffer {
                push_f32(&mut spatial_block, value as f32);
            }
        }

        // file header: identifier, then where each block is
        let blocks = [&info_block, &spatial_block, &plot_block];
        let total_len = header_n_bytes() + blocks.iter().map(|block| block.len()).sum::<usize>();
        let mut file = Vec::with_capacity(total_len);
        file.extend_from_slice(binary_settings::FILE_IDENTIFIER.as_bytes());
        push_u32(&mut file, to_u32(header_n_bytes())?);
        push_u32(&mut file, binary_settings::VERSION);
        push_u32(&mut file, to_u32(binary_settings::N_BLOCKS)?);
        let mut block_offset = header_n_bytes();
        // `zip` pairs each block with its type code
        for (block, block_type) in blocks.iter().zip(binary_settings::DEFAULT_BLOCK_TYPES) {
            push_u32(&mut file, to_u32(block_offset)?);
            push_u32(&mut file, block_type);
            push_u32(&mut file, to_u32(block.len())?);
            block_offset += block.len();
        }
        for block in blocks {
            file.extend_from_slice(block);
        }
        files.push(file);
    }
    Ok(files)
}

/// The contents of the binary `.simularium` file(s) for the trajectory, using
/// the standard 4 GB size limit per file (Python: `BinaryWriter.save`, minus
/// opening the files). With `validate`, first checks that agent IDs fit in
/// 32 bits.
pub fn to_binary(trajectory_data: &TrajectoryData, validate: bool) -> Result<Vec<Vec<u8>>> {
    if validate {
        validate_ids(trajectory_data)?;
    }
    format_trajectory_data(trajectory_data, binary_settings::MAX_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pads_to_four_bytes() {
        assert_eq!([0, 1, 2, 3, 4].map(padding), [0, 3, 2, 1, 0]);
        let block = json_block(1, "{\"a\"}").unwrap();
        // 8 header bytes + 5 text bytes + 3 padding
        assert_eq!(block.len(), 16);
        assert_eq!(&block[..8], &[1, 0, 0, 0, 16, 0, 0, 0]);
        assert_eq!(&block[13..], &[0, 0, 0]);
    }

    #[test]
    fn frames_are_chunked_by_size() {
        // three frames of 10 values (+3 header values) = 52 bytes each
        let sizes = [10, 10, 10];
        let one = chunk_files(&sizes, 100, 10_000).unwrap();
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].n_frames, 3);
        assert_eq!(one[0].n_bytes(), 4 * (2 + 2 + 6 + 39));

        // room for the fixed part plus 80 bytes of spatial data: one frame per file
        let many = chunk_files(&sizes, 100, 180).unwrap();
        assert_eq!(many.len(), 3);
        assert_eq!(many[2].first_frame_index, 2);
        assert_eq!(many[1].frame_n_values, vec![13]);

        // not even one frame fits
        assert!(matches!(
            chunk_files(&sizes, 100, 120),
            Err(SimulariumError::Data(_))
        ));
    }
}
