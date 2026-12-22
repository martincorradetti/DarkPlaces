//! Replaces `curves.c`; declared in `curves.h`.
//!
//! Control grids must have an odd number of columns and rows, which the map
//! loader checks. For any other size the original reads past the end of the
//! grid; these functions do nothing and return zero.

use core::ffi::c_int;

use dp_geometry::patch::{
    ControlGrid, Tessellation, grid_triangles, is_grid_size, match_tessellation, tessellate,
    tessellated_size,
};

use crate::raw;

/// `patchinfo_t`
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PatchInfo {
    /// Columns of control points.
    pub xsize: c_int,
    /// Rows of control points.
    pub ysize: c_int,
    /// Tessellation for collision and for drawing.
    pub lods: [Tessellation; 2],
}

/// # Safety
///
/// `values` must be null or readable for `width * height * components` values,
/// and nothing may write to them while the grid is alive.
unsafe fn grid<'a>(
    values: *const f32,
    width: c_int,
    height: c_int,
    components: c_int,
) -> Option<ControlGrid<'a>> {
    let [width, height, components] = [width, height, components].map(raw::length);
    let len = width.checked_mul(height)?.checked_mul(components)?;
    // SAFETY: same contract as this function.
    ControlGrid::new(
        unsafe { raw::slice(values, len) },
        width,
        height,
        components,
    )
}

/// How many points `size` control points become at a tessellation.
#[unsafe(no_mangle)]
pub extern "C" fn Q3PatchDimForTess(size: c_int, tess: c_int) -> c_int {
    match usize::try_from(tess) {
        Ok(tess) if size > 0 => tessellated_size(raw::length(size), tess) as c_int,
        _ => 0,
    }
}

/// Evaluates a surface at a regular grid of points. The strides are in bytes.
///
/// # Safety
///
/// At their strides, `patchvertices` must be readable for all control points and
/// `outputvertices` writable for all resulting points, with `numcomponents`
/// aligned values each. The two must not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Q3PatchTesselateFloat(
    numcomponents: c_int,
    outputstride: c_int,
    outputvertices: *mut f32,
    patchwidth: c_int,
    patchheight: c_int,
    inputstride: c_int,
    patchvertices: *mut f32,
    tesselationwidth: c_int,
    tesselationheight: c_int,
) {
    let size = (raw::length(patchwidth), raw::length(patchheight));
    let (Ok(tess_x), Ok(tess_y)) = (tesselationwidth.try_into(), tesselationheight.try_into())
    else {
        return;
    };
    if !(is_grid_size(size.0) && is_grid_size(size.1)) {
        return;
    }
    let surface = Surface {
        size,
        tessellation: (tess_x, tess_y),
        input: patchvertices,
        input_stride: inputstride as isize,
        output: outputvertices,
        output_stride: outputstride as isize,
    };
    // Components don't affect each other, so any number of them can be done in
    // groups. The engine uses two, three and four.
    // SAFETY: each group is within the components the caller guarantees.
    unsafe {
        match numcomponents {
            2 => surface.tessellate::<2>(0),
            3 => surface.tessellate::<3>(0),
            4 => surface.tessellate::<4>(0),
            n => (0..raw::length(n)).for_each(|component| surface.tessellate::<1>(component)),
        }
    }
}

struct Surface {
    size: (usize, usize),
    tessellation: (usize, usize),
    input: *const f32,
    input_stride: isize,
    output: *mut f32,
    output_stride: isize,
}

impl Surface {
    /// Evaluates components `first..first + N`.
    ///
    /// # Safety
    ///
    /// The contract of [`Q3PatchTesselateFloat`], with at least `first + N`
    /// components, and an odd size.
    unsafe fn tessellate<const N: usize>(&self, first: usize) {
        tessellate::<N>(
            self.size,
            self.tessellation,
            |index| {
                // SAFETY: `tessellate` only asks for points of the control grid.
                unsafe {
                    self.input
                        .byte_offset(index as isize * self.input_stride)
                        .add(first)
                        .cast::<[f32; N]>()
                        .read()
                }
            },
            |index, point| {
                // SAFETY: `tessellate` only gives points of the output grid.
                unsafe {
                    self.output
                        .byte_offset(index as isize * self.output_stride)
                        .add(first)
                        .cast::<[f32; N]>()
                        .write(point);
                }
            },
        );
    }
}

/// The tessellation along x that keeps a surface within `tolerance`.
///
/// # Safety
///
/// `input` must be readable for all control points.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Q3PatchTesselationOnX(
    patchwidth: c_int,
    patchheight: c_int,
    components: c_int,
    input: *const f32,
    tolerance: f32,
) -> c_int {
    // SAFETY: same contract as this function.
    unsafe { grid(input, patchwidth, patchheight, components) }
        .map_or(0, |grid| grid.tessellation_x(tolerance))
}

/// The tessellation along y that keeps a surface within `tolerance`.
///
/// # Safety
///
/// `input` must be readable for all control points.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Q3PatchTesselationOnY(
    patchwidth: c_int,
    patchheight: c_int,
    components: c_int,
    input: *const f32,
    tolerance: f32,
) -> c_int {
    // SAFETY: same contract as this function.
    unsafe { grid(input, patchwidth, patchheight, components) }
        .map_or(0, |grid| grid.tessellation_y(tolerance))
}

/// Writes the triangles of a grid of points.
///
/// # Safety
///
/// `elements` must point to `(width - 1) * (height - 1) * 6` initialized,
/// writable elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Q3PatchTriangleElements(
    elements: *mut c_int,
    width: c_int,
    height: c_int,
    firstvertex: c_int,
) {
    let [width, height] = [width, height].map(raw::length);
    let cells = width.saturating_sub(1) * height.saturating_sub(1);
    // SAFETY: the caller guarantees six elements for each cell.
    let elements = unsafe { raw::slice_mut(elements, cells * 6) };
    grid_triangles(elements, width, height, firstvertex);
}

/// Raises the tessellation of either surface where they share an edge. Returns
/// 1 if anything changed.
///
/// # Safety
///
/// `patch1` and `patch2` must point to two different valid structures, and the
/// vertices be readable for the control points they describe.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Q3PatchAdjustTesselation(
    numcomponents: c_int,
    patch1: *mut PatchInfo,
    patchvertices1: *mut f32,
    patch2: *mut PatchInfo,
    patchvertices2: *mut f32,
) -> c_int {
    // SAFETY: the caller guarantees two separate structures.
    let (patch1, patch2) = unsafe { (&mut *patch1, &mut *patch2) };
    // SAFETY: the caller guarantees the control points.
    let grids = unsafe {
        (
            grid(patchvertices1, patch1.xsize, patch1.ysize, numcomponents),
            grid(patchvertices2, patch2.xsize, patch2.ysize, numcomponents),
        )
    };
    let (Some(first), Some(second)) = grids else {
        return 0;
    };
    match_tessellation(&first, &mut patch1.lods, &second, &mut patch2.lods).into()
}
