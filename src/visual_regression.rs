//! REQ-575: image/asset visual-regression foundation (pure CPU slice).
//!
//! A visual-regression baseline is only useful when (a) the *case* that produced
//! it has a stable identity across processes and platforms, and (b) two rendered
//! RGBA buffers can be compared with an explicit, deterministic tolerance policy
//! that reports *where* and *how much* they differ. This module is exactly that
//! contract, and nothing more:
//!
//! * [`SnapshotCase`] names one capture (name + pixel size + theme) and folds
//!   those inputs into a stable [`CaseDigest`]. Two equivalent cases built in
//!   separate allocations always hash to the same 16 bytes; a change to *any*
//!   of name, width, height or theme changes them. That is what lets a baseline
//!   manifest keep separate, non-colliding keys per size/theme.
//! * [`compare_snapshots_cpu`] walks two flat RGBA8 buffers and returns a
//!   [`VisualDiff`] with the number of changed pixels, the largest channel delta
//!   seen, and the axis-aligned bounding box of the change. A size mismatch (or
//!   malformed buffer) is reported as data, never as a panic.
//! * [`Tolerance`] is the policy half: a per-channel dead zone absorbs harmless
//!   AA/gamma jitter, `ignore_alpha` skips the alpha lane, and
//!   `max_changed_pixels` decides how much residual change is still acceptable.
//!   Exact comparison is the default (`Tolerance::exact`).
//!
//! Everything is `std`-only and pure: no GPU capture, no PNG/asset I/O, no clock,
//! and no global state. Hosts render their own images and feed the bytes in.
//! The rendered-snapshot glue lives in `crate::testing::visual_snapshot`, which
//! captures the real offscreen frame, stores/loads the PNG baseline and a
//! digest sidecar, and calls [`compare_snapshots_cpu`] on the decoded bytes.
//!
//! Residual (intentional): this module itself is the identity + comparison
//! policy slice, not a capture pipeline. Perceptual/SSIM metrics and a
//! cross-platform anti-aliasing tolerance model remain out of scope here.

#![forbid(unsafe_code)]

// ---- stable case identity -------------------------------------------------

/// FNV-1a 64-bit offset basis (public domain hash constants).
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
/// Independent second lane; the two mixed lanes form a 128-bit digest so a
/// single-field change is visible as many differing bits.
const LANE_B_OFFSET: u64 = 0x9e37_79b9_7f4a_7c15;
const LANE_B_PRIME: u64 = 0x0000_0100_0000_01b5;

/// Pixel dimensions of a snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ImageSize {
    pub width: u32,
    pub height: u32,
}

impl ImageSize {
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    pub const fn pixel_count(self) -> u64 {
        self.width as u64 * self.height as u64
    }

    /// Number of bytes in an RGBA8 buffer of this size.
    pub const fn byte_count(self) -> u64 {
        self.pixel_count().saturating_mul(4)
    }

    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }
}

/// One named visual-regression capture: what was drawn, at which size, in which
/// theme. The three fields are the entire baseline key; nothing about the
/// current process (pointer, clock, locale) participates in [`Self::digest`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SnapshotCase {
    pub name: String,
    pub size: ImageSize,
    pub theme: String,
}

impl SnapshotCase {
    pub fn new(name: impl Into<String>, size: ImageSize, theme: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            size,
            theme: theme.into(),
        }
    }

    /// The stable identity of this case (shorthand for [`case_digest`]).
    pub fn digest(&self) -> CaseDigest {
        case_digest(self)
    }
}

/// 128-bit identity of a [`SnapshotCase`], suitable as a baseline manifest key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CaseDigest([u8; 16]);

impl CaseDigest {
    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    /// Lowercase 32-character hex form.
    pub fn to_hex(self) -> String {
        let mut out = String::with_capacity(32);
        for byte in self.0 {
            out.push(char::from_digit((byte >> 4) as u32, 16).expect("hex nibble"));
            out.push(char::from_digit((byte & 0x0f) as u32, 16).expect("hex nibble"));
        }
        out
    }

    /// Parse a canonical hex digest, with or without a `0x` prefix.
    pub fn from_hex(text: &str) -> Option<Self> {
        let text = text.strip_prefix("0x").unwrap_or(text);
        if text.len() != 32 {
            return None;
        }
        let mut bytes = [0u8; 16];
        for (slot, pair) in bytes
            .iter_mut()
            .zip(text.as_bytes().as_chunks::<2>().0.iter())
        {
            let hi = (pair[0] as char).to_digit(16)?;
            let lo = (pair[1] as char).to_digit(16)?;
            *slot = ((hi << 4) | lo) as u8;
        }
        Some(Self(bytes))
    }

    /// Number of bits that differ between two digests (`0..=128`).
    pub fn bit_distance(self, other: Self) -> u16 {
        self.0
            .iter()
            .zip(other.0.iter())
            .map(|(&a, &b)| (a ^ b).count_ones() as u16)
            .sum()
    }
}

impl std::fmt::Display for CaseDigest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.to_hex())
    }
}

/// Compute the stable identity of `case`.
///
/// Pure and order-independent: each field is hashed under its own domain tag
/// with length prefixes, so distinct field values cannot be concatenated into
/// the same byte stream. Equivalent inputs always produce byte-identical
/// digests on every process and every target.
pub fn case_digest(case: &SnapshotCase) -> CaseDigest {
    let mut h = CaseHasher::new();
    h.field("format", b"ameui.visual_case.v1");
    h.field("name", case.name.as_bytes());
    h.u64("width", u64::from(case.size.width));
    h.u64("height", u64::from(case.size.height));
    h.field("theme", case.theme.as_bytes());
    h.finish()
}

struct CaseHasher {
    lane_a: u64,
    lane_b: u64,
}

impl CaseHasher {
    fn new() -> Self {
        Self {
            lane_a: FNV_OFFSET,
            lane_b: LANE_B_OFFSET,
        }
    }

    fn field(&mut self, label: &str, data: &[u8]) {
        self.raw(label.as_bytes());
        self.raw(&[0xff]);
        self.raw(&(data.len() as u64).to_le_bytes());
        self.raw(data);
    }

    fn raw(&mut self, data: &[u8]) {
        for &byte in data {
            self.lane_a = (self.lane_a ^ u64::from(byte)).wrapping_mul(FNV_PRIME);
            self.lane_b = (self.lane_b ^ u64::from(byte)).wrapping_mul(LANE_B_PRIME);
        }
    }

    fn u64(&mut self, label: &str, value: u64) {
        self.field(label, &value.to_le_bytes());
    }

    fn finish(self) -> CaseDigest {
        let mut bytes = [0u8; 16];
        bytes[..8].copy_from_slice(&mix(self.lane_a).to_le_bytes());
        bytes[8..].copy_from_slice(&mix(self.lane_b).to_le_bytes());
        CaseDigest(bytes)
    }
}

fn mix(mut value: u64) -> u64 {
    value ^= value >> 33;
    value = value.wrapping_mul(0xff51_afd7_ed55_8ccd);
    value ^= value >> 33;
    value = value.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    value ^= value >> 33;
    value
}

// ---- tolerance policy ----------------------------------------------------

/// How much pixel drift is considered acceptable for a case.
///
/// `per_channel` is an absolute dead zone in RGBA8 units (`0` = exact). A pixel
/// counts as changed only when a *counted* channel exceeds it. `ignore_alpha`
/// drops the alpha lane entirely, and `max_changed_pixels` is the residual
/// change budget a caller will accept before calling the diff "unintended".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tolerance {
    pub per_channel: u8,
    pub max_changed_pixels: u64,
    pub ignore_alpha: bool,
}

impl Tolerance {
    /// Zero tolerance in every dimension: only byte-identical images pass.
    pub const fn exact() -> Self {
        Self {
            per_channel: 0,
            max_changed_pixels: 0,
            ignore_alpha: false,
        }
    }

    pub const fn new(per_channel: u8, max_changed_pixels: u64, ignore_alpha: bool) -> Self {
        Self {
            per_channel,
            max_changed_pixels,
            ignore_alpha,
        }
    }

    pub const fn is_exact(&self) -> bool {
        self.per_channel == 0 && self.max_changed_pixels == 0 && !self.ignore_alpha
    }
}

impl Default for Tolerance {
    fn default() -> Self {
        Self::exact()
    }
}

// ---- comparison result ---------------------------------------------------

/// Axis-aligned rectangle of pixels, in `[x, x + width) × [y, y + height)` form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl PixelRect {
    pub const fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn right(self) -> u32 {
        self.x.saturating_add(self.width)
    }

    pub const fn bottom(self) -> u32 {
        self.y.saturating_add(self.height)
    }

    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }

    /// Converts this pixel rectangle into [`vello::kurbo::Rect`].
    pub fn to_kurbo(self) -> vello::kurbo::Rect {
        let x0 = f64::from(self.x);
        let y0 = f64::from(self.y);
        vello::kurbo::Rect::new(
            x0,
            y0,
            x0 + f64::from(self.width),
            y0 + f64::from(self.height),
        )
    }
}

impl From<PixelRect> for vello::kurbo::Rect {
    fn from(rect: PixelRect) -> Self {
        rect.to_kurbo()
    }
}

/// The outcome of comparing two RGBA8 snapshots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisualDiff {
    pub expected_size: ImageSize,
    pub actual_size: ImageSize,
    /// Pixels with at least one counted channel outside the tolerance dead zone.
    pub changed_pixels: u64,
    /// Largest absolute delta seen on a counted channel (`0` when none).
    pub max_channel_delta: u8,
    /// Bounding box of all changed pixels; `None` when nothing changed.
    pub bbox: Option<PixelRect>,
    /// True when the buffers could not be compared as equal-sized RGBA images.
    pub size_mismatch: bool,
}

impl VisualDiff {
    /// True only when the two buffers were comparable and pixel-identical.
    pub const fn is_clean(&self) -> bool {
        !self.size_mismatch && self.changed_pixels == 0
    }

    /// True when no size mismatch occurred and the change fits the policy's
    /// residual budget. A diff can exist (`!is_clean`) yet still be within policy.
    pub const fn within(&self, policy: &Tolerance) -> bool {
        !self.size_mismatch
            && self.changed_pixels <= policy.max_changed_pixels
            && (policy.max_changed_pixels > 0 || self.max_channel_delta <= policy.per_channel)
    }

    pub fn summary(&self) -> String {
        if self.size_mismatch {
            format!(
                "size mismatch {}x{} -> {}x{}",
                self.expected_size.width,
                self.expected_size.height,
                self.actual_size.width,
                self.actual_size.height
            )
        } else if self.changed_pixels == 0 {
            format!(
                "clean {}x{} (0 changed pixels)",
                self.actual_size.width, self.actual_size.height
            )
        } else {
            let bbox = self
                .bbox
                .map(|r| format!("({},{}) {}x{}", r.x, r.y, r.width, r.height))
                .unwrap_or_else(|| "n/a".to_owned());
            format!(
                "{}x{}: {} changed pixels, max channel delta {}, bbox {}",
                self.actual_size.width,
                self.actual_size.height,
                self.changed_pixels,
                self.max_channel_delta,
                bbox
            )
        }
    }
}

/// Derive a size from a flat RGBA8 byte length and a caller-supplied pixel width.
/// Malformed / zero-width inputs collapse to the default (empty) size.
fn size_from_bytes(len: usize, width: u32) -> ImageSize {
    if width == 0 || len == 0 {
        return ImageSize::default();
    }
    let pixels = (len / 4) as u64;
    let height = pixels / u64::from(width);
    ImageSize::new(width, height as u32)
}

/// Compare two same-sized flat RGBA8 buffers and report where/how they differ.
///
/// `width` is the pixel width shared by both buffers; the height is derived from
/// their byte length. `policy` controls which channel deltas count and how much
/// residual change is acceptable. The function is total: a size mismatch,
/// zero width, or a buffer length that is not a multiple of four produces a
/// [`VisualDiff`] with `size_mismatch = true` instead of panicking.
pub fn compare_snapshots_cpu(
    expected: &[u8],
    actual: &[u8],
    width: u32,
    policy: &Tolerance,
) -> VisualDiff {
    let expected_size = size_from_bytes(expected.len(), width);
    let actual_size = size_from_bytes(actual.len(), width);
    let incompatible = width == 0
        || expected.is_empty()
        || expected.len() != actual.len()
        || !expected.len().is_multiple_of(4)
        || expected_size.is_empty()
        || expected_size.byte_count() != expected.len() as u64
        || expected_size != actual_size;
    if incompatible {
        return VisualDiff {
            expected_size,
            actual_size,
            changed_pixels: 0,
            max_channel_delta: 0,
            bbox: None,
            size_mismatch: true,
        };
    }

    let mut changed = 0_u64;
    let mut max_delta = 0_u8;
    let mut min_x = u32::MAX;
    let mut min_y = u32::MAX;
    let mut max_x = 0_u32;
    let mut max_y = 0_u32;

    for (pixel_index, (old, new)) in expected
        .as_chunks::<4>()
        .0
        .iter()
        .zip(actual.as_chunks::<4>().0.iter())
        .enumerate()
    {
        let mut pixel_changed = false;
        for channel in 0..4 {
            if policy.ignore_alpha && channel == 3 {
                continue;
            }
            let delta = old[channel].abs_diff(new[channel]);
            if delta > max_delta {
                max_delta = delta;
            }
            if delta > policy.per_channel {
                pixel_changed = true;
            }
        }
        if pixel_changed {
            changed += 1;
            let index = pixel_index as u32;
            let x = index % width;
            let y = index / width;
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }

    let bbox =
        (changed > 0).then(|| PixelRect::new(min_x, min_y, max_x - min_x + 1, max_y - min_y + 1));
    VisualDiff {
        expected_size,
        actual_size,
        changed_pixels: changed,
        max_channel_delta: max_delta,
        bbox,
        size_mismatch: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(name: &str, width: u32, height: u32, theme: &str) -> SnapshotCase {
        SnapshotCase::new(name, ImageSize::new(width, height), theme)
    }

    fn solid(width: u32, height: u32, value: u8) -> Vec<u8> {
        vec![value; (width * height * 4) as usize]
    }

    fn set_pixel(buf: &mut [u8], width: u32, x: u32, y: u32, pixel: [u8; 4]) {
        let start = ((y * width + x) * 4) as usize;
        buf[start..start + 4].copy_from_slice(&pixel);
    }

    /// PIN (REQ-575, deterministic case identity): equivalent cases built as
    /// distinct values must produce byte-identical digests on every call, with
    /// a stable hex form and no state leaking between captures.
    #[test]
    fn case_digest_is_deterministic() {
        let first = case("hero-banner", 1280, 720, "dark");
        let second = case("hero-banner", 1280, 720, "dark"); // separate Strings
        assert_eq!(first, second, "the fixture itself must be equivalent");

        let baseline = case_digest(&first);
        for _ in 0..16 {
            assert_eq!(case_digest(&second).as_bytes(), baseline.as_bytes());
            assert_eq!(second.digest(), baseline);
        }

        // Hashing a different case in between must not perturb a repeat.
        let other = case_digest(&case("hero-banner", 1280, 720, "light"));
        assert_ne!(other, baseline);
        assert_eq!(case_digest(&first), baseline);

        assert_eq!(baseline.to_hex().len(), 32);
        assert_eq!(CaseDigest::from_hex(&baseline.to_hex()), Some(baseline));
        assert_eq!(
            CaseDigest::from_hex(&format!("0x{}", baseline.to_hex())),
            Some(baseline)
        );
        assert_eq!(CaseDigest::from_hex("deadbeef"), None);
        assert_eq!(CaseDigest::from_hex(&"zz".repeat(16)), None);
        assert_eq!(baseline.bit_distance(baseline), 0);
        assert_eq!(baseline.to_string(), baseline.to_hex());
    }

    /// PIN (REQ-575, size/theme stability): every baseline-key field is hashed,
    /// so changing only the name, only a dimension, or only the theme yields a
    /// different digest. A size-blind or theme-blind hash fails one of these.
    #[test]
    fn case_identity_tracks_name_size_and_theme() {
        let baseline = case_digest(&case("icon", 64, 64, "light"));
        let variants = [
            ("name", case("avatar", 64, 64, "light")),
            ("width", case("icon", 128, 64, "light")),
            ("height", case("icon", 64, 128, "light")),
            ("theme", case("icon", 64, 64, "dark")),
        ];
        for (label, changed) in variants {
            let digest = case_digest(&changed);
            assert_ne!(
                digest, baseline,
                "{label} change must alter the case digest"
            );
            assert!(
                digest.bit_distance(baseline) > 0,
                "{label}: zero bit distance"
            );
        }

        // Distinct sizes/themes must never share a baseline key.
        let small = case_digest(&case("icon", 64, 64, "light"));
        let large = case_digest(&case("icon", 256, 256, "light"));
        let themed = case_digest(&case("icon", 256, 256, "dark"));
        assert_ne!(small, large);
        assert_ne!(large, themed);
    }

    /// PIN (REQ-575, no unintended diff): comparing a buffer to an exact copy
    /// is clean with zero changed pixels, no bbox and a clean summary.
    #[test]
    fn identical_frames_produce_no_diff() {
        let baseline = solid(4, 3, 42);
        let copy = baseline.clone();
        let diff = compare_snapshots_cpu(&baseline, &copy, 4, &Tolerance::exact());
        assert_eq!(diff.expected_size, ImageSize::new(4, 3));
        assert_eq!(diff.actual_size, ImageSize::new(4, 3));
        assert_eq!(diff.changed_pixels, 0);
        assert_eq!(diff.max_channel_delta, 0);
        assert_eq!(diff.bbox, None);
        assert!(!diff.size_mismatch);
        assert!(diff.is_clean());
        assert!(diff.within(&Tolerance::exact()));
        assert!(diff.summary().contains("clean"));
        assert!(diff.summary().contains("0 changed pixels"));
    }

    /// PIN (REQ-575, diff detection): a single changed channel yields exactly
    /// one changed pixel, the true largest channel delta, and a 1x1 bbox at the
    /// right coordinate (not a conservative whole-image box).
    #[test]
    fn single_pixel_change_reports_exact_bbox_and_delta() {
        let mut baseline = solid(4, 3, 10);
        let mut actual = baseline.clone();
        set_pixel(&mut baseline, 4, 1, 1, [10, 20, 30, 255]);
        set_pixel(&mut actual, 4, 1, 1, [200, 25, 30, 255]); // deltas 190,5,0,0

        let diff = compare_snapshots_cpu(&baseline, &actual, 4, &Tolerance::exact());
        assert_eq!(diff.changed_pixels, 1);
        assert_eq!(diff.max_channel_delta, 190);
        assert_eq!(diff.bbox, Some(PixelRect::new(1, 1, 1, 1)));
        assert!(!diff.is_clean());
        assert!(!diff.within(&Tolerance::exact()));
        assert!(diff.summary().contains("1 changed pixels"));
        assert!(diff.summary().contains("max channel delta 190"));
    }

    /// PIN (REQ-575, bbox): scattered changes collapse into the tight bounding
    /// rectangle covering every changed pixel, and the count is per pixel.
    #[test]
    fn bbox_covers_all_changed_pixels() {
        let baseline = solid(4, 3, 7);
        let mut actual = baseline.clone();
        set_pixel(&mut actual, 4, 0, 2, [8, 7, 7, 7]); // bottom-left, red +1
        set_pixel(&mut actual, 4, 3, 0, [7, 7, 9, 7]); // top-right, blue +2

        let diff = compare_snapshots_cpu(&baseline, &actual, 4, &Tolerance::exact());
        assert_eq!(diff.changed_pixels, 2);
        assert_eq!(diff.max_channel_delta, 2);
        assert_eq!(diff.bbox, Some(PixelRect::new(0, 0, 4, 3)));
    }

    /// PIN (REQ-575, tolerance policy): the per-channel dead zone absorbs benign
    /// jitter, alpha can be ignored, and the residual budget gates acceptance
    /// independently of whether a diff was observed at all.
    #[test]
    fn tolerance_policy_suppresses_benign_diffs() {
        let baseline = solid(2, 2, 50);
        let mut drift = baseline.clone();
        drift[0] = 52; // +2 on red of pixel (0,0)
        let mut jump = baseline.clone();
        jump[0] = 53; // +3

        let dead_zone = Tolerance::new(2, 0, false);
        let quiet = compare_snapshots_cpu(&baseline, &drift, 2, &dead_zone);
        assert!(
            quiet.is_clean(),
            "delta within the dead zone must not count"
        );
        assert_eq!(quiet.changed_pixels, 0);
        assert_eq!(quiet.max_channel_delta, 2);

        let loud = compare_snapshots_cpu(&baseline, &jump, 2, &dead_zone);
        assert_eq!(loud.changed_pixels, 1);
        assert_eq!(loud.max_channel_delta, 3);
        assert!(!loud.is_clean());

        // Alpha-only changes vanish when the alpha lane is ignored.
        let mut alpha_base = solid(2, 2, 50);
        for pixel in alpha_base.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
        let mut alpha = alpha_base.clone();
        alpha[3] = 0; // alpha 255 -> 0
        let no_alpha = Tolerance::new(0, 0, true);
        let ignored = compare_snapshots_cpu(&alpha_base, &alpha, 2, &no_alpha);
        assert!(ignored.is_clean());
        assert_eq!(
            ignored.max_channel_delta, 0,
            "ignored channels must not skew max delta"
        );
        let counted = compare_snapshots_cpu(&alpha_base, &alpha, 2, &Tolerance::exact());
        assert_eq!(counted.changed_pixels, 1);
        assert_eq!(counted.max_channel_delta, 255);

        // Residual budget accepts some real changes but not too many.
        let mut two_pixels = baseline.clone();
        two_pixels[0] = 51;
        two_pixels[4] = 51;
        let budget_one = Tolerance::new(0, 1, false);
        let one = compare_snapshots_cpu(&baseline, &jump, 2, &budget_one);
        assert!(!one.is_clean());
        assert!(one.within(&budget_one));
        let two = compare_snapshots_cpu(&baseline, &two_pixels, 2, &budget_one);
        assert_eq!(two.changed_pixels, 2);
        assert!(!two.is_clean());
        assert!(!two.within(&budget_one));
        assert!(Tolerance::exact().is_exact());
        assert!(!budget_one.is_exact());
    }

    /// PIN (REQ-575, total function): malformed or unequal buffers are reported
    /// as a size mismatch with no bbox and no comparison, never a panic.
    #[test]
    fn mismatched_and_malformed_buffers_are_reported() {
        let four = solid(2, 2, 1); // 16 bytes
        let shorter = solid(1, 2, 1); // 8 bytes

        let mismatch = compare_snapshots_cpu(&four, &shorter, 2, &Tolerance::exact());
        assert!(mismatch.size_mismatch);
        assert_eq!(mismatch.expected_size, ImageSize::new(2, 2));
        assert_eq!(mismatch.actual_size, ImageSize::new(2, 1));
        assert!(mismatch.bbox.is_none());
        assert_eq!(mismatch.changed_pixels, 0);
        assert!(!mismatch.is_clean());
        assert!(!mismatch.within(&Tolerance::exact()));
        assert!(mismatch.summary().contains("size mismatch"));

        let zero_width = compare_snapshots_cpu(&four, &four, 0, &Tolerance::exact());
        assert!(zero_width.size_mismatch);

        let odd = [0_u8; 7];
        let odd_diff = compare_snapshots_cpu(&odd, &odd, 1, &Tolerance::exact());
        assert!(odd_diff.size_mismatch);

        let empty = compare_snapshots_cpu(&[], &[], 4, &Tolerance::exact());
        assert!(empty.size_mismatch);

        let partial_row = [0_u8; 20]; // 5 pixels for width 4
        let partial_diff =
            compare_snapshots_cpu(&partial_row, &partial_row, 4, &Tolerance::exact());
        assert!(partial_diff.size_mismatch);
    }
}
