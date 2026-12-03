//! Tiny fixed-shape tables of numbers: this crate's stand-in for numpy arrays.
//!
//! The Python package keeps per-agent data in numpy arrays shaped
//! `[timesteps, agents]` or `[timesteps, agents, k]`. Rust's standard library
//! has no multi-dimensional array, and the popular `ndarray` crate is a big
//! API to learn for the little we need (create, index, copy a rectangle).
//! So these two types store everything in ONE flat `Vec` and do the index
//! arithmetic themselves: element `(t, a)` of a table with `cols` columns
//! lives at `t * cols + a`. That is exactly what numpy does internally, and a
//! flat `Vec<f64>` is also what crosses the Rust/JS boundary cheaply.
//!
//! `Grid2<T>` and `Grid3<T>` are *generic*: `T` is a type parameter, like
//! `Grid2<T>` in TypeScript. `Grid2<f64>` holds floats, `Grid2<usize>` counts.

use std::ops::{Index, IndexMut};

/// A table with `rows × cols` cells; in this crate always `[timestep][agent]`.
///
/// Read a cell with `grid[(t, a)]` and write it with `grid[(t, a)] = value`.
#[derive(Debug, Clone, PartialEq)]
pub struct Grid2<T> {
    rows: usize,
    cols: usize,
    data: Vec<T>,
}

// `impl<T: Clone>` reads "for every type T that can be cloned". The bound is
// needed because filling a table means copying the fill value into every cell.
impl<T: Clone> Grid2<T> {
    /// A `rows × cols` table with every cell set to `value` (numpy: `np.full`).
    pub fn filled(rows: usize, cols: usize, value: T) -> Self {
        Self {
            rows,
            cols,
            data: vec![value; rows * cols],
        }
    }

    /// Builds a table from rows that may have different lengths; short rows are
    /// padded with `fill`. This is what the Python `AgentData` constructor does
    /// (via pandas) when it is given jagged lists.
    ///
    /// `&[Vec<T>]` is a borrowed *slice* of rows: the function reads them and
    /// the caller keeps ownership.
    pub fn from_rows(rows: &[Vec<T>], fill: T) -> Self {
        // Iterator chain: take each row's length, keep the largest.
        // `unwrap_or(0)` supplies the answer for "there were no rows at all".
        let cols = rows.iter().map(|row| row.len()).max().unwrap_or(0);
        let mut grid = Self::filled(rows.len(), cols, fill);
        for (r, row) in rows.iter().enumerate() {
            grid.row_mut(r)[..row.len()].clone_from_slice(row);
        }
        grid
    }

    /// A copy with a new shape. Cells that exist in both keep their value, new
    /// cells get `fill`, cells outside the new shape are dropped.
    pub fn resized(&self, rows: usize, cols: usize, fill: T) -> Self {
        let mut result = Self::filled(rows, cols, fill);
        let copy_cols = self.cols.min(cols);
        for r in 0..self.rows.min(rows) {
            result.row_mut(r)[..copy_cols].clone_from_slice(&self.row(r)[..copy_cols]);
        }
        result
    }
}

impl<T> Grid2<T> {
    /// Number of rows (timesteps).
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Number of columns (agent slots per timestep).
    pub fn cols(&self) -> usize {
        self.cols
    }

    /// One whole row as a slice (numpy: `grid[r]`).
    pub fn row(&self, r: usize) -> &[T] {
        &self.data[r * self.cols..(r + 1) * self.cols]
    }

    /// One whole row, writable. `&mut self` means the caller needs exclusive
    /// access to the grid while the returned slice is alive; the compiler
    /// checks that nothing else reads or writes it in the meantime.
    pub fn row_mut(&mut self, r: usize) -> &mut [T] {
        &mut self.data[r * self.cols..(r + 1) * self.cols]
    }

    /// Every cell, row after row (numpy: `grid.flatten()` without the copy).
    pub fn as_slice(&self) -> &[T] {
        &self.data
    }

    /// Every cell, writable. Handy for "multiply everything by x".
    pub fn as_mut_slice(&mut self) -> &mut [T] {
        &mut self.data
    }
}

// Implementing the `Index` trait is what makes the `grid[(t, a)]` syntax work
// (operator overloading). The index is a tuple `(row, col)`. Like indexing a
// `Vec`, an out-of-range index panics; public entry points call
// `AgentData::validate` first so that malformed input becomes an error instead.
impl<T> Index<(usize, usize)> for Grid2<T> {
    type Output = T;
    fn index(&self, (r, c): (usize, usize)) -> &T {
        assert!(
            c < self.cols,
            "column {c} out of range ({} columns)",
            self.cols
        );
        &self.data[r * self.cols + c]
    }
}

impl<T> IndexMut<(usize, usize)> for Grid2<T> {
    fn index_mut(&mut self, (r, c): (usize, usize)) -> &mut T {
        assert!(
            c < self.cols,
            "column {c} out of range ({} columns)",
            self.cols
        );
        &mut self.data[r * self.cols + c]
    }
}

/// A table with `rows × cols × depth` cells: `[timestep][agent][k]`.
///
/// Used for positions and rotations (`depth` = 3: x, y, z) and for subpoints
/// (`depth` = the largest number of subpoint values any agent has).
///
/// Indexing with `(t, a)` gives the agent's whole run of `depth` values as a
/// slice, so `positions[(t, a)][0]` is that agent's x coordinate.
#[derive(Debug, Clone, PartialEq)]
pub struct Grid3<T> {
    rows: usize,
    cols: usize,
    depth: usize,
    data: Vec<T>,
}

impl<T: Clone> Grid3<T> {
    /// A `rows × cols × depth` table with every cell set to `value`.
    pub fn filled(rows: usize, cols: usize, depth: usize, value: T) -> Self {
        Self {
            rows,
            cols,
            depth,
            data: vec![value; rows * cols * depth],
        }
    }

    /// A copy with a new shape; see [`Grid2::resized`].
    pub fn resized(&self, rows: usize, cols: usize, depth: usize, fill: T) -> Self {
        let mut result = Self::filled(rows, cols, depth, fill);
        let copy_depth = self.depth.min(depth);
        for r in 0..self.rows.min(rows) {
            for c in 0..self.cols.min(cols) {
                result[(r, c)][..copy_depth].clone_from_slice(&self[(r, c)][..copy_depth]);
            }
        }
        result
    }
}

impl<T> Grid3<T> {
    /// Number of rows (timesteps).
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Number of columns (agent slots per timestep).
    pub fn cols(&self) -> usize {
        self.cols
    }

    /// Number of values stored per agent.
    pub fn depth(&self) -> usize {
        self.depth
    }

    /// Every cell in one flat slice.
    pub fn as_slice(&self) -> &[T] {
        &self.data
    }

    /// Every cell, writable.
    pub fn as_mut_slice(&mut self) -> &mut [T] {
        &mut self.data
    }

    fn start(&self, r: usize, c: usize) -> usize {
        assert!(
            c < self.cols,
            "column {c} out of range ({} columns)",
            self.cols
        );
        (r * self.cols + c) * self.depth
    }
}

// Here `Output` is `[T]`, a slice: indexing a `Grid3` with `(t, a)` hands back
// a view of that agent's `depth` values rather than a single number.
impl<T> Index<(usize, usize)> for Grid3<T> {
    type Output = [T];
    fn index(&self, (r, c): (usize, usize)) -> &[T] {
        let start = self.start(r, c);
        &self.data[start..start + self.depth]
    }
}

impl<T> IndexMut<(usize, usize)> for Grid3<T> {
    fn index_mut(&mut self, (r, c): (usize, usize)) -> &mut [T] {
        let start = self.start(r, c);
        &mut self.data[start..start + self.depth]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid2_pads_jagged_rows() {
        let grid = Grid2::from_rows(&[vec![1, 2, 3], vec![4]], 0);
        assert_eq!((grid.rows(), grid.cols()), (2, 3));
        assert_eq!(grid.row(1), &[4, 0, 0]);
        assert_eq!(grid[(0, 2)], 3);
    }

    #[test]
    fn grid2_resize_keeps_overlap() {
        let grid = Grid2::from_rows(&[vec![1, 2], vec![3, 4]], 0);
        let bigger = grid.resized(3, 3, 9);
        assert_eq!(bigger.as_slice(), &[1, 2, 9, 3, 4, 9, 9, 9, 9]);
        let smaller = grid.resized(1, 1, 9);
        assert_eq!(smaller.as_slice(), &[1]);
    }

    #[test]
    fn grid3_indexes_by_agent() {
        let mut grid = Grid3::filled(2, 2, 3, 0.0);
        grid[(1, 0)].copy_from_slice(&[1.0, 2.0, 3.0]);
        assert_eq!(&grid[(1, 0)], &[1.0, 2.0, 3.0]);
        assert_eq!(grid.as_slice()[6..9], [1.0, 2.0, 3.0]);
        let deeper = grid.resized(2, 3, 4, 7.0);
        assert_eq!(&deeper[(1, 0)], &[1.0, 2.0, 3.0, 7.0]);
        assert_eq!(&deeper[(0, 2)], &[7.0; 4]);
    }
}
