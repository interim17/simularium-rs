//! The 3D rotation maths the MCell and cellPACK converters need, written out
//! by hand. Python uses `scipy.spatial.transform.Rotation` and
//! `scipy.linalg.expm` for it.
//!
//! The functions follow scipy's algorithms step by step (scipy 1.15,
//! `_rotation.pyx`), not just its conventions, so the results are the same
//! floats: [`quat_from_matrix`], [`quat_normalized`] and [`euler_from_quat`]
//! agree with scipy to the last bit on the machine the test data was
//! generated on (an Apple silicon Mac; scipy and numpy builds for other
//! processors may round a last digit differently, see the comments on
//! `mul_add` and [`dot_f32`]). There are two exceptions:
//!
//! - [`rotate`]: scipy computes a general matrix exponential with a Padé
//!   approximation, this uses the closed formula for rotations (Rodrigues).
//!   It is the same rotation, but can differ around the 13th significant
//!   digit for angles other than 0.
//! - [`quat_from_matrix`] for a matrix that is not quite a rotation: scipy
//!   repairs it with a singular value decomposition, this with a Newton
//!   iteration; the results agree to about 15 digits.
//!
//! Conventions: a vector is `[x, y, z]`, a matrix is rows of columns
//! (`m[row][col]`), a quaternion is `[x, y, z, w]` (scalar last, like scipy).

use std::f64::consts::PI;

/// A vector or point in 3D.
pub(crate) type Vec3 = [f64; 3];
/// A 3×3 matrix, `m[row][col]`.
pub(crate) type Mat3 = [[f64; 3]; 3];
/// A quaternion `[x, y, z, w]`.
pub(crate) type Quat = [f64; 4];

pub(crate) fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The vector scaled to length 1 (`v / np.linalg.norm(v)`). A zero vector
/// gives NaNs, like numpy; callers check for that case first.
pub(crate) fn normalize(v: Vec3) -> Vec3 {
    let length = dot(v, v).sqrt();
    // `v.map(...)` applies the closure to each of the three elements.
    v.map(|value| value / length)
}

/// Degrees for an angle in radians, computed like `numpy.rad2deg`.
/// (`f64::to_degrees` rounds differently in the last digit for some inputs.)
pub(crate) fn rad2deg(radians: f64) -> f64 {
    radians * (180.0 / PI)
}

/// `a·a` for 32-bit floats, rounded the way numpy rounds it for a
/// `float32` array of three elements on the machine the test data comes
/// from: its vectorized dot product adds the first and third product first.
pub(crate) fn dot_f32(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] * b[0] + a[2] * b[2]) + a[1] * b[1]
}

/// [`normalize`] carried out in 32-bit floats, like numpy does for a
/// `float32` array. The result is only as close to length 1 as 32-bit
/// floats allow (about 7 digits).
pub(crate) fn normalize_f32(v: [f32; 3]) -> [f32; 3] {
    let length = dot_f32(v, v).sqrt();
    v.map(|value| value / length)
}

/// Rotates `v` around the direction of `rotation_vector`, by as many
/// radians as that vector is long (counter-clockwise when looking against
/// it). Python: `McellConverter._rotate`, which builds the rotation matrix
/// as `expm(cross(identity, rotation_vector))`.
///
/// Rodrigues' formula: with `K` the cross-product matrix of the unit axis
/// (`K·v = axis × v`), the rotation matrix is
/// `I + sin(angle)·K + (1 − cos(angle))·K²`.
pub(crate) fn rotate(v: Vec3, rotation_vector: Vec3) -> Vec3 {
    let angle = dot(rotation_vector, rotation_vector).sqrt();
    if angle == 0.0 {
        return v;
    }
    let n = rotation_vector.map(|value| value / angle);
    let k: Mat3 = [[0.0, -n[2], n[1]], [n[2], 0.0, -n[0]], [-n[1], n[0], 0.0]];
    let (sin, cos) = angle.sin_cos();
    let mut result = [0.0; 3];
    for row in 0..3 {
        for col in 0..3 {
            let identity = if row == col { 1.0 } else { 0.0 };
            let k_squared = k[row][0] * k[0][col] + k[row][1] * k[1][col] + k[row][2] * k[2][col];
            let element = identity + sin * k[row][col] + (1.0 - cos) * k_squared;
            result[row] += element * v[col];
        }
    }
    result
}

/// Scales a quaternion to length 1 (what `Rotation.from_quat` does to its
/// input). `None` for the zero quaternion, which is no rotation at all;
/// scipy raises `ValueError` for it.
pub(crate) fn quat_normalized(q: Quat) -> Option<Quat> {
    // `x.mul_add(y, z)` computes `x * y + z` with a single rounding at the
    // end (a "fused multiply-add") instead of rounding the product first.
    // The released scipy for Apple silicon is compiled to do exactly that
    // for this sum; writing it the same way gives the same last digit.
    let sum_of_squares = q[3].mul_add(q[3], q[2].mul_add(q[2], q[0].mul_add(q[0], q[1] * q[1])));
    let norm = sum_of_squares.sqrt();
    if norm == 0.0 || !norm.is_finite() {
        return None;
    }
    Some(q.map(|value| value / norm))
}

fn determinant(m: &Mat3) -> f64 {
    dot(m[0], cross(m[1], m[2]))
}

/// The transpose of the inverse of `m` (by the cofactor formula).
fn inverse_transpose(m: &Mat3) -> Mat3 {
    let det = determinant(m);
    // Row i of the cofactor matrix is the cross product of the other two rows.
    let cofactors = [cross(m[1], m[2]), cross(m[2], m[0]), cross(m[0], m[1])];
    cofactors.map(|row| row.map(|value| value / det))
}

/// Is `m` a rotation matrix as far as scipy is concerned? scipy tests
/// `M·Mᵀ` against the identity with `numpy.isclose(..., atol=1e-12)`, which
/// (because of numpy's default relative tolerance) lets the diagonal be off
/// by 1e-5 but the other elements only by 1e-12.
fn is_orthogonal(m: &Mat3) -> bool {
    for row in 0..3 {
        for col in 0..3 {
            let expected = if row == col { 1.0 } else { 0.0 };
            let tolerance = 1e-12 + 1e-5 * expected;
            let error = (dot(m[row], m[col]) - expected).abs();
            // NaN is never greater than anything, so it needs its own test
            if error.is_nan() || error > tolerance {
                return false;
            }
        }
    }
    true
}

/// The rotation matrix nearest to `m`, which must have a positive
/// determinant. scipy gets it from a singular value decomposition
/// (`U·Vᵀ`); this uses Newton's iteration for the same matrix: average the
/// matrix with the transpose of its inverse until it stops changing. Each
/// round roughly doubles the number of correct digits. The two methods
/// agree to about 15 digits.
fn nearest_rotation(m: &Mat3) -> Mat3 {
    let mut current = *m;
    // far more rounds than a matrix that is anywhere near a rotation needs
    for _ in 0..100 {
        let inverse_transposed = inverse_transpose(&current);
        let mut largest_change: f64 = 0.0;
        let mut next = [[0.0; 3]; 3];
        for row in 0..3 {
            for col in 0..3 {
                next[row][col] = 0.5 * (current[row][col] + inverse_transposed[row][col]);
                largest_change = largest_change.max((next[row][col] - current[row][col]).abs());
            }
        }
        current = next;
        if largest_change < 1e-16 {
            break;
        }
    }
    current
}

/// The unit quaternion of a rotation matrix (`Rotation.from_matrix`).
///
/// Like scipy 1.15: a matrix with a determinant of zero or less (a mirror
/// image, or flattened) is rejected (`None`; scipy raises `ValueError`), and
/// a matrix that is not quite a rotation, for example because it was
/// written to a file with 7 decimals, is first replaced by the nearest
/// rotation matrix.
///
/// A rotation matrix determines its quaternion up to sign, and there are
/// four formulas for it, each dividing by a different component. Like scipy
/// this picks the formula whose divisor is largest (the biggest of the three
/// diagonal elements and their sum), which keeps the result accurate.
pub(crate) fn quat_from_matrix(m: &Mat3) -> Option<Quat> {
    let det = determinant(m);
    if det.is_nan() || det <= 0.0 {
        return None;
    }
    let repaired;
    // `m` is a reference; point it at the repaired copy when one is needed.
    let m = if is_orthogonal(m) {
        m
    } else {
        repaired = nearest_rotation(m);
        &repaired
    };
    let trace = m[0][0] + m[1][1] + m[2][2];
    let decision = [m[0][0], m[1][1], m[2][2], trace];
    // index of the first largest element
    let mut choice = 0;
    for index in 1..4 {
        if decision[index] > decision[choice] {
            choice = index;
        }
    }
    let mut quat = [0.0; 4];
    if choice == 3 {
        quat[0] = m[2][1] - m[1][2];
        quat[1] = m[0][2] - m[2][0];
        quat[2] = m[1][0] - m[0][1];
        quat[3] = 1.0 + trace;
    } else {
        let i = choice;
        let j = (i + 1) % 3;
        let k = (j + 1) % 3;
        quat[i] = 1.0 - trace + 2.0 * m[i][i];
        quat[j] = m[j][i] + m[i][j];
        quat[k] = m[k][i] + m[i][k];
        quat[3] = m[k][j] - m[j][k];
    }
    quat_normalized(quat)
}

/// An order of three *different* axes to turn around, e.g. x then y then z,
/// and whether the axes stay fixed in space or turn with the object.
///
/// scipy writes this as a string: lower case `"xyz"` is extrinsic (fixed
/// axes), upper case `"XYZ"` is intrinsic (axes that turn along).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct EulerSequence {
    /// The three axes as indices: 0 = x, 1 = y, 2 = z. Must all differ.
    axes: [usize; 3],
    extrinsic: bool,
}

impl EulerSequence {
    /// scipy's `"xyz"`: around the fixed x axis, then y, then z.
    pub(crate) const EXTRINSIC_XYZ: Self = Self {
        axes: [0, 1, 2],
        extrinsic: true,
    };
    /// scipy's `"XYZ"`: around x, then the turned y, then the turned z.
    #[allow(dead_code)] // for the cellPACK converter
    pub(crate) const INTRINSIC_XYZ: Self = Self {
        axes: [0, 1, 2],
        extrinsic: false,
    };
    /// scipy's `"ZYX"`: around z, then the turned y, then the turned x.
    #[allow(dead_code)] // for the cellPACK converter
    pub(crate) const INTRINSIC_ZYX: Self = Self {
        axes: [2, 1, 0],
        extrinsic: false,
    };
}

/// The three Euler angles, in radians, of the rotation `quat` for the given
/// axis order (`Rotation.as_euler(seq)`). The angles come in the order of
/// the sequence; the first and third are in `[-π, π]`, the second in
/// `[-π/2, π/2]`.
///
/// This is scipy's algorithm (Bernardes and Viollet, 2022), which reads the
/// angles straight from the quaternion, restricted to sequences of three
/// different axes. When the second angle is ±90° only the sum or difference
/// of the other two is defined ("gimbal lock"); like scipy this then sets
/// the third angle to zero (scipy also prints a warning).
pub(crate) fn euler_from_quat(quat: Quat, sequence: EulerSequence) -> Vec3 {
    let extrinsic = sequence.extrinsic;
    // The algorithm is formulated for fixed axes. Turning around moving
    // axes is the same as turning around fixed axes in the reverse order.
    let [i, j, k] = if extrinsic {
        sequence.axes
    } else {
        [sequence.axes[2], sequence.axes[1], sequence.axes[0]]
    };
    // +1 if (i, j, k) is a cyclic order of (x, y, z), else -1
    let sign = if (i + 1) % 3 == j { 1.0 } else { -1.0 };

    let a = quat[3] - quat[j];
    let b = quat[i] + quat[k] * sign;
    let c = quat[j] + quat[3];
    let d = quat[k] * sign - quat[i];

    // the positions of the first and third angle in the result
    let (first, third) = if extrinsic { (0, 2) } else { (2, 0) };
    let mut angles = [0.0; 3];
    angles[1] = 2.0 * c.hypot(d).atan2(a.hypot(b));
    let near_zero = angles[1].abs() <= 1e-7;
    let near_pi = (angles[1] - PI).abs() <= 1e-7;

    let half_sum = b.atan2(a);
    let half_difference = d.atan2(c);
    if near_zero {
        // gimbal lock: only the sum of the first and third angle is defined
        angles[0] = 2.0 * half_sum;
        angles[2] = 0.0;
    } else if near_pi {
        // gimbal lock: only the difference is defined
        angles[0] = 2.0 * half_difference * if extrinsic { -1.0 } else { 1.0 };
        angles[2] = 0.0;
    } else {
        angles[first] = half_sum - half_difference;
        angles[third] = half_sum + half_difference;
    }
    angles[third] *= sign;
    angles[1] -= PI / 2.0;

    for angle in &mut angles {
        if *angle < -PI {
            *angle += 2.0 * PI;
        } else if *angle > PI {
            *angle -= 2.0 * PI;
        }
    }
    angles
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(actual: &[f64], expected: &[f64]) {
        assert_eq!(actual.len(), expected.len());
        for (a, e) in actual.iter().zip(expected) {
            assert!((a - e).abs() < 1e-12, "{actual:?} != {expected:?}");
        }
    }

    #[test]
    fn rotates_vectors() {
        // a quarter turn of x around z gives y
        let turned = rotate([1.0, 0.0, 0.0], [0.0, 0.0, PI / 2.0]);
        assert_close(&turned, &[0.0, 1.0, 0.0]);
        // turning by 0 changes nothing, exactly
        let v = [0.3, -0.4, 0.5];
        assert_eq!(rotate(v, [0.0, 0.0, 0.0]), v);
    }

    // ---- comparison with scipy ---------------------------------------------
    // `tests/data/golden/mcell_rotation_scipy.json` holds what scipy 1.15.3
    // returned for random and special inputs (see tests/generate_golden.py).
    // Unit tests may read files; the library itself never does.

    fn scipy_cases() -> serde_json::Value {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/data/golden/mcell_rotation_scipy.json"
        );
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn floats(value: &serde_json::Value) -> Vec<f64> {
        let numbers = value.as_array().unwrap();
        numbers.iter().map(|v| v.as_f64().unwrap()).collect()
    }

    fn vec3(value: &serde_json::Value) -> Vec3 {
        let v = floats(value);
        [v[0], v[1], v[2]]
    }

    #[test]
    fn quaternions_and_euler_angles_equal_scipy_exactly() {
        let cases = scipy_cases();
        for case in cases["quats"].as_array().unwrap() {
            let q = floats(&case["quat"]);
            let quat = quat_normalized([q[0], q[1], q[2], q[3]]).unwrap();
            assert_eq!(quat.to_vec(), floats(&case["normalized"]), "{case}");
            for (name, sequence) in [
                ("xyz", EulerSequence::EXTRINSIC_XYZ),
                ("XYZ", EulerSequence::INTRINSIC_XYZ),
                ("ZYX", EulerSequence::INTRINSIC_ZYX),
            ] {
                assert_eq!(
                    euler_from_quat(quat, sequence).to_vec(),
                    floats(&case[name]),
                    "{name} of {case}"
                );
            }
        }
    }

    #[test]
    fn quaternions_of_matrices_equal_scipy() {
        let cases = scipy_cases();
        let mut n_repaired = 0;
        for case in cases["matrices"].as_array().unwrap() {
            let rows: Vec<Vec3> = case["matrix"]
                .as_array()
                .unwrap()
                .iter()
                .map(vec3)
                .collect();
            let matrix = [rows[0], rows[1], rows[2]];
            let quat = quat_from_matrix(&matrix).unwrap();
            let expected = floats(&case["quat"]);
            if is_orthogonal(&matrix) {
                assert_eq!(quat.to_vec(), expected, "{case}");
            } else {
                // repaired first, by a different method than scipy's
                n_repaired += 1;
                for (a, e) in quat.iter().zip(&expected) {
                    assert!((a - e).abs() < 1e-14, "{case}: {quat:?}");
                }
            }
        }
        assert_eq!(n_repaired, 10);
        // mirror images and flattened matrices are not rotations
        assert_eq!(quat_from_matrix(&[[0.0; 3]; 3]), None);
        let mirror = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]];
        assert_eq!(quat_from_matrix(&mirror), None);
        assert_eq!(quat_from_matrix(&[[f64::NAN; 3]; 3]), None);
        // a rotation that was scaled up is still that rotation
        let scaled = [[0.0, -3.0, 0.0], [3.0, 0.0, 0.0], [0.0, 0.0, 3.0]];
        let s = (0.5f64).sqrt();
        assert_close(&quat_from_matrix(&scaled).unwrap(), &[0.0, 0.0, s, s]);
    }

    #[test]
    fn single_precision_helpers_round_like_numpy() {
        let cases = scipy_cases();
        // np.dot(v, v) and v / np.linalg.norm(v) for a float32 array v
        let v = vec3(&cases["normals"][0]["normal"]).map(|value| value as f32);
        let expected = &cases["float32"];
        assert_eq!(f64::from(dot_f32(v, v)), expected["dot"].as_f64().unwrap());
        assert_eq!(
            normalize_f32(v).map(f64::from).to_vec(),
            floats(&expected["normalized"])
        );
    }

    #[test]
    fn rotation_about_an_axis_is_close_to_scipy() {
        let cases = scipy_cases();
        for case in cases["rotate"].as_array().unwrap() {
            let angle = case["angle"].as_f64().unwrap();
            let rotation_vector = normalize(vec3(&case["axis"])).map(|value| value * angle);
            let result = rotate(vec3(&case["v"]), rotation_vector);
            let expected = floats(&case["result"]);
            for (a, e) in result.iter().zip(&expected) {
                // scipy's matrix exponential loses a little accuracy for
                // large angles (it squares a matrix repeatedly)
                assert!((a - e).abs() < 1e-11, "{case}: {result:?}");
            }
        }
    }

    #[test]
    fn quaternion_of_a_matrix() {
        let identity = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        assert_eq!(quat_from_matrix(&identity), Some([0.0, 0.0, 0.0, 1.0]));
        // a half turn around y: the trace is negative, another formula is used
        let half_turn_y = [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]];
        assert_eq!(quat_from_matrix(&half_turn_y), Some([0.0, 1.0, 0.0, 0.0]));
        assert_eq!(quat_normalized([0.0; 4]), None);
        assert_eq!(
            quat_normalized([0.0, 3.0, 0.0, 4.0]),
            Some([0.0, 0.6, 0.0, 0.8])
        );
    }

    #[test]
    fn euler_angles_of_simple_rotations() {
        // a quarter turn around z
        let s = (0.5f64).sqrt();
        let quarter_z = [0.0, 0.0, s, s];
        for sequence in [EulerSequence::EXTRINSIC_XYZ, EulerSequence::INTRINSIC_XYZ] {
            assert_close(&euler_from_quat(quarter_z, sequence), &[0.0, 0.0, PI / 2.0]);
        }
        assert_close(
            &euler_from_quat(quarter_z, EulerSequence::INTRINSIC_ZYX),
            &[PI / 2.0, 0.0, 0.0],
        );
        // gimbal lock (a quarter turn around y): third angle is set to zero
        let quarter_y = [0.0, s, 0.0, s];
        assert_close(
            &euler_from_quat(quarter_y, EulerSequence::EXTRINSIC_XYZ),
            &[0.0, PI / 2.0, 0.0],
        );
    }
}
