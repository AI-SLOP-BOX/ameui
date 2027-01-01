use super::{AmeDrawCmd, FfiCanvas, checked_rgba_len, unpack_rgba};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

fn clipped_axis(dst: i32, len: u32, clip_min: i32, clip_max: i32) -> Option<(u32, u32)> {
    let start = i64::from(dst);
    let end = start + i64::from(len);
    let low = start.max(i64::from(clip_min));
    let high = end.min(i64::from(clip_max));
    if low >= high {
        return None;
    }
    Some(((low - start) as u32, (high - start) as u32))
}

/// Allocate a new RGBA8 canvas surface. Returns null when dimensions are zero or overflow.
#[unsafe(no_mangle)]
pub extern "C" fn ame_canvas_new(width: u32, height: u32) -> *mut FfiCanvas {
    catch_unwind(|| {
        FfiCanvas::new(width, height)
            .map(|canvas| Box::into_raw(Box::new(canvas)))
            .unwrap_or(ptr::null_mut())
    })
    .unwrap_or(ptr::null_mut())
}

/// Destroy a canvas handle; null is accepted.
///
/// # Safety
/// Non-null `canvas` must be a live handle returned by `ame_canvas_new` and freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_canvas_free(canvas: *mut FfiCanvas) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !canvas.is_null() {
            // SAFETY: handle was allocated by ame_canvas_new and is freed once.
            drop(unsafe { Box::from_raw(canvas) });
        }
    }));
}

/// Resize the canvas and clear it to transparent black without reallocating the handle.
/// Returns 1 on success, 0 on null, zero dimensions, or overflow.
///
/// # Safety
/// `canvas` must be null or a live mutable handle returned by `ame_canvas_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_canvas_resize(canvas: *mut FfiCanvas, width: u32, height: u32) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if canvas.is_null() {
            return 0;
        }
        let Some(len) = checked_rgba_len(width, height) else {
            return 0;
        };
        // SAFETY: caller provides a live mutable canvas handle.
        let canvas = unsafe { &mut *canvas };
        canvas.width = width;
        canvas.height = height;
        canvas.rgba.clear();
        canvas.rgba.resize(len, 0);
        canvas.last_command_count = 0;
        1
    }))
    .unwrap_or(0)
}

/// Fill the entire canvas with a packed `0xRRGGBBAA` color. Returns 1 on success, 0 on null.
///
/// # Safety
/// `canvas` must be null or a live mutable handle returned by `ame_canvas_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_canvas_clear(canvas: *mut FfiCanvas, color_rgba: u32) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if canvas.is_null() {
            return 0;
        }
        // SAFETY: caller provides a live mutable canvas handle.
        let canvas = unsafe { &mut *canvas };
        let px = unpack_rgba(color_rgba);
        for chunk in canvas.rgba.as_chunks_mut::<4>().0 {
            chunk.copy_from_slice(&px);
        }
        canvas.last_command_count = 0;
        1
    }))
    .unwrap_or(0)
}

/// Replace the canvas pixel buffer from a tightly packed RGBA8 slice without JSON overhead.
/// Returns 1 on success, 0 on invalid arguments, dimension overflow, or length mismatch.
///
/// # Safety
/// `canvas` must be null or a live mutable handle; `pixels` must be null or readable
/// for `byte_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_canvas_set_rgba(
    canvas: *mut FfiCanvas,
    width: u32,
    height: u32,
    pixels: *const u8,
    byte_len: usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if canvas.is_null() || pixels.is_null() {
            return 0;
        }
        let Some(expected) = checked_rgba_len(width, height) else {
            return 0;
        };
        if byte_len != expected {
            return 0;
        }
        // SAFETY: caller guarantees `pixels` is readable for `byte_len` bytes.
        let slice = unsafe { std::slice::from_raw_parts(pixels, byte_len) };
        let canvas = unsafe { &mut *canvas };
        canvas.width = width;
        canvas.height = height;
        canvas.rgba.resize(expected, 0);
        canvas.rgba.copy_from_slice(slice);
        canvas.last_command_count = 0;
        1
    }))
    .unwrap_or(0)
}

/// Alpha-blend a tightly packed RGBA8 image sprite onto the canvas at `(dst_x, dst_y)`.
/// Pixels outside the canvas bounds are clipped cleanly. Returns 1 on success, 0 on
/// null handle/buffer, zero dimensions, dimension overflow, or length mismatch.
///
/// # Safety
/// `canvas` must be null or a live mutable handle; `src_pixels` must be null or readable
/// for `src_byte_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_canvas_blit_rgba(
    canvas: *mut FfiCanvas,
    dst_x: i32,
    dst_y: i32,
    src_w: u32,
    src_h: u32,
    src_pixels: *const u8,
    src_byte_len: usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if canvas.is_null() || src_pixels.is_null() {
            return 0;
        }
        let Some(expected) = checked_rgba_len(src_w, src_h) else {
            return 0;
        };
        if src_byte_len != expected {
            return 0;
        }
        // SAFETY: caller guarantees `src_pixels` is readable for `src_byte_len` bytes.
        let src = unsafe { std::slice::from_raw_parts(src_pixels, src_byte_len) };
        let canvas = unsafe { &mut *canvas };
        let clip = canvas.full_clip();
        let Some((sy0, sy1)) = clipped_axis(dst_y, src_h, clip.y0, clip.y1) else {
            return 1;
        };
        let Some((sx0, sx1)) = clipped_axis(dst_x, src_w, clip.x0, clip.x1) else {
            return 1;
        };
        let sw = src_w as usize;
        for sy in sy0..sy1 {
            let ty = (i64::from(dst_y) + i64::from(sy)) as i32;
            let sy = sy as usize;
            for sx in sx0..sx1 {
                let tx = (i64::from(dst_x) + i64::from(sx)) as i32;
                let sx = sx as usize;
                let idx = (sy * sw + sx) * 4;
                canvas.blend_pixel(
                    tx,
                    ty,
                    clip,
                    [src[idx], src[idx + 1], src[idx + 2], src[idx + 3]],
                );
            }
        }
        1
    }))
    .unwrap_or(0)
}

/// Alpha-blend a sub-rectangle of a tightly packed RGBA8 sprite onto the canvas,
/// scaling it to `(dst_w, dst_h)` at `(dst_x, dst_y)` with nearest-neighbor sampling.
/// Destination pixels outside the canvas bounds are clipped cleanly. Returns 1 on success,
/// 0 on null handle/buffer, zero dimensions, out-of-bounds source region, overflow, or
/// length mismatch.
///
/// # Safety
/// `canvas` must be null or a live mutable handle; `src_pixels` must be null or readable
/// for `src_byte_len` bytes.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn ame_canvas_blit_rgba_region(
    canvas: *mut FfiCanvas,
    src_w: u32,
    src_h: u32,
    src_pixels: *const u8,
    src_byte_len: usize,
    src_x: u32,
    src_y: u32,
    region_w: u32,
    region_h: u32,
    dst_x: i32,
    dst_y: i32,
    dst_w: u32,
    dst_h: u32,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if canvas.is_null() || src_pixels.is_null() {
            return 0;
        }
        if region_w == 0 || region_h == 0 || dst_w == 0 || dst_h == 0 {
            return 0;
        }
        let Some(expected) = checked_rgba_len(src_w, src_h) else {
            return 0;
        };
        if src_byte_len != expected {
            return 0;
        }
        let (Some(src_x_end), Some(src_y_end)) =
            (src_x.checked_add(region_w), src_y.checked_add(region_h))
        else {
            return 0;
        };
        if src_x_end > src_w || src_y_end > src_h {
            return 0;
        }
        // SAFETY: caller guarantees `src_pixels` is readable for `src_byte_len` bytes.
        let src = unsafe { std::slice::from_raw_parts(src_pixels, src_byte_len) };
        let canvas = unsafe { &mut *canvas };
        let clip = canvas.full_clip();
        let sw = src_w as usize;
        let rw = u64::from(region_w);
        let rh = u64::from(region_h);
        let dw = u64::from(dst_w);
        let dh = u64::from(dst_h);
        let Some((dy0, dy1)) = clipped_axis(dst_y, dst_h, clip.y0, clip.y1) else {
            return 1;
        };
        let Some((dx0, dx1)) = clipped_axis(dst_x, dst_w, clip.x0, clip.x1) else {
            return 1;
        };
        for dy in dy0..dy1 {
            let ty = (i64::from(dst_y) + i64::from(dy)) as i32;
            let sy = (src_y as usize) + ((u64::from(dy) * rh) / dh) as usize;
            for dx in dx0..dx1 {
                let tx = (i64::from(dst_x) + i64::from(dx)) as i32;
                let sx = (src_x as usize) + ((u64::from(dx) * rw) / dw) as usize;
                let idx = (sy * sw + sx) * 4;
                canvas.blend_pixel(
                    tx,
                    ty,
                    clip,
                    [src[idx], src[idx + 1], src[idx + 2], src[idx + 3]],
                );
            }
        }
        1
    }))
    .unwrap_or(0)
}

/// Copy the tightly packed RGBA8 buffer into a caller-owned output buffer.
/// Returns 1 on success, 0 on null handle/buffer or insufficient `out_byte_len`.
///
/// # Safety
/// `canvas` must be null or a live handle; `out_pixels` must be null or writable
/// for `out_byte_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_canvas_copy_rgba(
    canvas: *const FfiCanvas,
    out_pixels: *mut u8,
    out_byte_len: usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if canvas.is_null() || out_pixels.is_null() {
            return 0;
        }
        // SAFETY: caller guarantees `canvas` is live and `out_pixels` is writable for `out_byte_len`.
        let canvas = unsafe { &*canvas };
        if out_byte_len < canvas.rgba.len() {
            return 0;
        }
        // SAFETY: the buffer and length describe initialized memory within the same allocation.
        let dst = unsafe { std::slice::from_raw_parts_mut(out_pixels, canvas.rgba.len()) };
        dst.copy_from_slice(&canvas.rgba);
        1
    }))
    .unwrap_or(0)
}

/// Execute a flat array of fixed-size `AmeDrawCmd` commands directly into the canvas buffer.
/// Returns 1 on success, 0 on null handle or invalid command pointer.
///
/// # Safety
/// `canvas` must be null or a live mutable handle. When `count > 0`, `cmds` must be
/// non-null, properly aligned, and readable for `count` elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_canvas_submit_commands(
    canvas: *mut FfiCanvas,
    cmds: *const AmeDrawCmd,
    count: usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if canvas.is_null() {
            return 0;
        }
        if count > 0 && cmds.is_null() {
            return 0;
        }
        let Some(byte_len) = count.checked_mul(std::mem::size_of::<AmeDrawCmd>()) else {
            return 0;
        };
        if byte_len > isize::MAX as usize || (count > 0 && !cmds.is_aligned()) {
            return 0;
        }
        // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
        let canvas = unsafe { &mut *canvas };
        let slice = if count == 0 {
            &[]
        } else {
            // SAFETY: caller guarantees `cmds` is readable for `count` items.
            unsafe { std::slice::from_raw_parts(cmds, count) }
        };
        canvas.execute(slice);
        1
    }))
    .unwrap_or(0)
}

/// Borrow a read-only pointer to the tightly packed RGBA8 buffer (zero copy).
/// Valid until the next mutating call (`resize` / `set_rgba` / `free`) on this canvas.
///
/// # Safety
/// `canvas` must be null or a live handle; any non-null out-pointers must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_canvas_rgba_ptr(
    canvas: *const FfiCanvas,
    out_width: *mut u32,
    out_height: *mut u32,
    out_byte_len: *mut usize,
) -> *const u8 {
    catch_unwind(AssertUnwindSafe(|| {
        if canvas.is_null() {
            return ptr::null();
        }
        // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
        let canvas = unsafe { &*canvas };
        if !out_width.is_null() {
            unsafe { *out_width = canvas.width };
        }
        if !out_height.is_null() {
            // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
            unsafe { *out_height = canvas.height };
        }
        if !out_byte_len.is_null() {
            unsafe { *out_byte_len = canvas.rgba.len() };
        }
        canvas.rgba.as_ptr()
    }))
    .unwrap_or(ptr::null())
}

/// Return the number of commands executed by the most recent `ame_canvas_submit_commands`.
///
/// # Safety
/// `canvas` must be null or a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_canvas_command_count(canvas: *const FfiCanvas) -> usize {
    catch_unwind(AssertUnwindSafe(|| {
        if canvas.is_null() {
            return 0;
        }
        // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
        unsafe { (*canvas).last_command_count }
    }))
    .unwrap_or(0)
}
