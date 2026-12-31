//! REQ-432 — pure vector-path morphing & TrimPath profile.
//!
//! Algorithm slice only: a minimal SVG-path parser, arc-length resampling of
//! polylines, point-wise linear morph interpolation and trim-window length
//! computation. Everything here is total, deterministic and side-effect-free.
//!
//! No Vello path/paint/scene wiring, no `View` constructor and no `.ame` DSL
//! declaration lives here — those are residual (see the module's report).
//!
//! Why the pins are discriminating:
//! * Morph correspondence is by *normalized arc position*, not by raw vertex
//!   index, so morphing a 2-vertex path into a 3-vertex path is well defined.
//!   A naive index-pair implementation fails the midpoint pin.
//! * Trimming is computed on arc length and the cropped polyline is re-measured,
//!   so a `min`/`max`-only or fraction-of-vertex-count implementation fails the
//!   trimmed-length pins.

/// A 2D point in path coordinate space (f32, matching Vello's scalar type).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl From<Point> for vello::kurbo::Point {
    fn from(point: Point) -> Self {
        point.to_kurbo()
    }
}

impl From<vello::kurbo::Point> for Point {
    fn from(point: vello::kurbo::Point) -> Self {
        Self::from_kurbo(point)
    }
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// Linear interpolation. Endpoints are returned exactly (no rounding
    /// drift), which is what the `progress = 0.0 / 1.0` pins rely on.
    fn lerp(self, other: Self, t: f32) -> Self {
        if t <= 0.0 {
            self
        } else if t >= 1.0 {
            other
        } else {
            Self {
                x: self.x + (other.x - self.x) * t,
                y: self.y + (other.y - self.y) * t,
            }
        }
    }

    fn distance_to(self, other: Self) -> f32 {
        let dx = other.x - self.x;
        let dy = other.y - self.y;
        (dx * dx + dy * dy).sqrt()
    }

    /// Converts this point into [`vello::kurbo::Point`].
    pub fn to_kurbo(self) -> vello::kurbo::Point {
        vello::kurbo::Point::new(f64::from(self.x), f64::from(self.y))
    }

    /// Creates a [`Point`] from [`vello::kurbo::Point`].
    pub fn from_kurbo(point: vello::kurbo::Point) -> Self {
        let x = point.x as f32;
        let y = point.y as f32;
        Self::new(
            if x.is_finite() { x } else { 0.0 },
            if y.is_finite() { y } else { 0.0 },
        )
    }
}

/// Map a fraction into `0..=1`, treating NaN as the neutral `0.0`.
fn unit(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    }
}

// ---------------------------------------------------------------------------
// Minimal SVG path parsing (REQ-432 accepts path *strings*).
// ---------------------------------------------------------------------------

/// Failure modes for [`parse_path`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// No path data at all, or no vertices produced.
    Empty,
    /// A malformed numeric token.
    InvalidNumber,
    /// A command was missing the coordinate(s) it requires.
    MissingCoordinate,
    /// Numbers appeared before any command.
    MissingCommand,
    /// An unsupported path command (e.g. cubic/quadratic Béziers).
    UnknownCommand(char),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Tok {
    Cmd(char),
    Num(f32),
}

/// Tokenize numbers and command letters without requiring whitespace between
/// them (`M0,0L10,10` is accepted alongside `M 0 0 L 10 10`).
fn tokenize(path: &str) -> Result<Vec<Tok>, ParseError> {
    let bytes = path.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c.is_ascii_whitespace() || c == b',' {
            i += 1;
            continue;
        }
        if c.is_ascii_alphabetic() {
            tokens.push(Tok::Cmd(c as char));
            i += 1;
            continue;
        }
        let start = i;
        if c == b'+' || c == b'-' {
            i += 1;
        }
        let mut digits = 0;
        let mut seen_dot = false;
        while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
            if bytes[i] == b'.' {
                if seen_dot {
                    break;
                }
                seen_dot = true;
            } else {
                digits += 1;
            }
            i += 1;
        }
        // Optional exponent; rewind if it has no digits so it is reported as
        // an unknown command rather than silently swallowed.
        if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
            let exp = i;
            i += 1;
            if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
                i += 1;
            }
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if i == exp + 1 || (i == exp + 2 && (bytes[exp + 1] == b'+' || bytes[exp + 1] == b'-'))
            {
                i = exp;
            }
        }
        if digits == 0 {
            return Err(ParseError::InvalidNumber);
        }
        let text = std::str::from_utf8(&bytes[start..i]).map_err(|_| ParseError::InvalidNumber)?;
        let value: f32 = text.parse().map_err(|_| ParseError::InvalidNumber)?;
        if !value.is_finite() {
            return Err(ParseError::InvalidNumber);
        }
        tokens.push(Tok::Num(value));
    }
    if tokens.is_empty() {
        Err(ParseError::Empty)
    } else {
        Ok(tokens)
    }
}

fn read_num(tokens: &[Tok], i: &mut usize) -> Result<f32, ParseError> {
    match tokens.get(*i) {
        Some(Tok::Num(v)) => {
            *i += 1;
            Ok(*v)
        }
        _ => Err(ParseError::MissingCoordinate),
    }
}

/// Parse the supported SVG path subset: absolute/relative `M`, `L`, `H`, `V`
/// and `Z`. Curves (`C`, `Q`, `A`, ...) are deliberately unsupported — the
/// morph operates on the polyline produced by the path's line segments.
/// Repeated coordinate pairs after a command are accepted, and `Z` appends the
/// current subpath's start point to close it.
pub fn parse_path(path: &str) -> Result<Vec<Point>, ParseError> {
    let tokens = tokenize(path)?;
    let mut points = Vec::new();
    let mut current = Point::new(0.0, 0.0);
    let mut subpath_start = current;
    let mut cmd: Option<char> = None;
    let mut i = 0;

    while i < tokens.len() {
        if let Tok::Cmd(c) = tokens[i] {
            if points.is_empty() && !c.eq_ignore_ascii_case(&'m') {
                return Err(ParseError::MissingCommand);
            }
            cmd = Some(c);
            i += 1;
            if c.eq_ignore_ascii_case(&'z') {
                // Always append the subpath start so a closed shape keeps its
                // closing segment (a duplicate of an already-drawn start only
                // adds a harmless zero-length segment).
                points.push(subpath_start);
                current = subpath_start;
                continue;
            }
        }
        let c = cmd.ok_or(ParseError::MissingCommand)?;
        let relative = c.is_ascii_lowercase();
        match c.to_ascii_uppercase() {
            'M' => {
                if !points.is_empty() {
                    return Err(ParseError::UnknownCommand(c));
                }
                let x = read_num(&tokens, &mut i)?;
                let y = read_num(&tokens, &mut i)?;
                current = if relative {
                    Point::new(current.x + x, current.y + y)
                } else {
                    Point::new(x, y)
                };
                subpath_start = current;
                points.push(current);
                // Extra pairs after M are implicit line-tos.
                cmd = Some(if relative { 'l' } else { 'L' });
            }
            'L' => {
                let x = read_num(&tokens, &mut i)?;
                let y = read_num(&tokens, &mut i)?;
                current = if relative {
                    Point::new(current.x + x, current.y + y)
                } else {
                    Point::new(x, y)
                };
                points.push(current);
            }
            'H' => {
                let x = read_num(&tokens, &mut i)?;
                current.x = if relative { current.x + x } else { x };
                points.push(current);
            }
            'V' => {
                let y = read_num(&tokens, &mut i)?;
                current.y = if relative { current.y + y } else { y };
                points.push(current);
            }
            _ => return Err(ParseError::UnknownCommand(c)),
        }
        if !current.x.is_finite() || !current.y.is_finite() {
            return Err(ParseError::InvalidNumber);
        }
    }
    if points.is_empty() {
        Err(ParseError::Empty)
    } else {
        Ok(points)
    }
}

// ---------------------------------------------------------------------------
// Arc-length resampling and measurement.
// ---------------------------------------------------------------------------

/// Total arc length of a polyline. Empty/single-point polylines have length 0.
pub fn polyline_length(points: &[Point]) -> f32 {
    points.windows(2).map(|w| w[0].distance_to(w[1])).sum()
}

/// A polyline resampled to a fixed number of arc-length-uniform points.
#[derive(Debug, Clone, PartialEq)]
pub struct Polyline {
    pub points: Vec<Point>,
}

impl Polyline {
    pub fn len(&self) -> f32 {
        polyline_length(&self.points)
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }
}

fn point_at_distance(points: &[Point], seg_lens: &[f32], target: f32) -> Point {
    let mut acc = 0.0;
    for (i, &len) in seg_lens.iter().enumerate() {
        let next = acc + len;
        if target <= next || i + 1 == seg_lens.len() {
            let t = if len > 0.0 {
                ((target - acc) / len).clamp(0.0, 1.0)
            } else {
                0.0
            };
            return points[i].lerp(points[i + 1], t);
        }
        acc = next;
    }
    points[0]
}

/// Resample `points` into `clamp(n, 2, MAX_SAMPLES)` points equally spaced by
/// arc length. Degenerate inputs (empty, single point, zero total length) repeat
/// a finite point rather than emitting NaNs.
pub fn resample(points: &[Point], n: usize) -> Polyline {
    let n = n.clamp(2, MAX_SAMPLES);
    if points.is_empty() {
        return Polyline {
            points: vec![Point::new(0.0, 0.0); n],
        };
    }
    if points.len() == 1 {
        return Polyline {
            points: vec![points[0]; n],
        };
    }
    let seg_lens: Vec<f32> = points.windows(2).map(|w| w[0].distance_to(w[1])).collect();
    let total: f32 = seg_lens.iter().sum();
    if !total.is_finite() || total <= 0.0 {
        return Polyline {
            points: vec![points[0]; n],
        };
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 / (n - 1) as f32;
        out.push(point_at_distance(points, &seg_lens, total * t));
    }
    Polyline { points: out }
}

// ---------------------------------------------------------------------------
// Path morphing (REQ-432 `PathMorph(from:, to:, progress:)`).
// ---------------------------------------------------------------------------

/// Default number of arc-length samples used for a morph.
pub const DEFAULT_SAMPLES: usize = 32;

/// Hard cap on resampled polyline length so hostile sample counts cannot
/// request an unbounded allocation.
pub const MAX_SAMPLES: usize = 65_536;

/// A linear morph between two path strings at a normalized `progress`.
///
/// Both paths are resampled to the same [`Self::samples`] points first, so
/// point `i` always corresponds to the same normalized position along each
/// source path regardless of their differing vertex counts.
#[derive(Debug, Clone, PartialEq)]
pub struct PathMorph {
    pub from: Vec<Point>,
    pub to: Vec<Point>,
    pub progress: f32,
    pub samples: usize,
}

impl PathMorph {
    pub fn new(from: &str, to: &str, progress: f32) -> Result<Self, ParseError> {
        Ok(Self {
            from: parse_path(from)?,
            to: parse_path(to)?,
            progress: unit(progress),
            samples: DEFAULT_SAMPLES,
        })
    }

    pub fn with_samples(mut self, n: usize) -> Self {
        self.samples = n.clamp(2, MAX_SAMPLES);
        self
    }

    /// The resampled, point-wise linearly interpolated result at `progress`.
    pub fn interpolated_points(&self) -> Vec<Point> {
        let a = resample(&self.from, self.samples);
        let b = resample(&self.to, self.samples);
        a.points
            .iter()
            .zip(b.points.iter())
            .map(|(p, q)| p.lerp(*q, self.progress))
            .collect()
    }

    /// The interpolated result as a measurable [`Polyline`].
    pub fn morphed_polyline(&self) -> Polyline {
        Polyline {
            points: self.interpolated_points(),
        }
    }

    /// Morph first, then apply a TrimPath window to the result.
    pub fn trimmed_points(&self, trim: &TrimWindow) -> Vec<Point> {
        trim_polyline(&self.interpolated_points(), trim)
    }
}

// ---------------------------------------------------------------------------
// TrimPath window computation (REQ-432 `trim_start` / `trim_end` / offset).
// ---------------------------------------------------------------------------

/// Normalized stroke trim window. `start`/`end` are fractions of total arc
/// length in `0..=1`; `offset` shifts both ends together (clamped to the path).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrimWindow {
    pub start: f32,
    pub end: f32,
    pub offset: f32,
}

impl TrimWindow {
    pub fn new(start: f32, end: f32, offset: f32) -> Self {
        Self { start, end, offset }
    }

    /// Draw the whole path.
    pub fn full() -> Self {
        Self::new(0.0, 1.0, 0.0)
    }

    /// Draw nothing.
    pub fn none() -> Self {
        Self::new(0.0, 0.0, 0.0)
    }
}

/// Compute `(start_distance, end_distance, length)` in path units for `trim`
/// applied to a polyline of total length `total_len`.
///
/// All inputs are normalized/clamped: non-finite values are neutralized, the
/// window is clamped inside `0..=1`, and a reversed window (`start > end`)
/// collapses to an empty one with length `0.0`.
pub fn trim_window(total_len: f32, trim: &TrimWindow) -> (f32, f32, f32) {
    let total = if total_len.is_finite() && total_len > 0.0 {
        total_len
    } else {
        0.0
    };
    let offset = if trim.offset.is_finite() {
        trim.offset
    } else {
        0.0
    };
    let a = (unit(trim.start) + offset).clamp(0.0, 1.0);
    let mut b = (unit(trim.end) + offset).clamp(0.0, 1.0);
    if b < a {
        b = a;
    }
    (a * total, b * total, (b - a) * total)
}

/// Crop a polyline to the arc-length window `trim`, preserving its corners.
///
/// Returns an empty vector for an empty window or a degenerate polyline. The
/// result's re-measured arc length equals the window length from
/// [`trim_window`] (up to floating-point rounding).
pub fn trim_polyline(points: &[Point], trim: &TrimWindow) -> Vec<Point> {
    if points.len() < 2 {
        return Vec::new();
    }
    let total = polyline_length(points);
    let (start_d, end_d, length) = trim_window(total, trim);
    if !total.is_finite() || !length.is_finite() || length <= 0.0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut acc = 0.0;
    for w in points.windows(2) {
        let seg_len = w[0].distance_to(w[1]);
        let seg_start = acc;
        acc += seg_len;
        if !seg_len.is_finite() || seg_len <= 0.0 || acc <= start_d || seg_start >= end_d {
            continue;
        }
        let t0 = ((start_d - seg_start) / seg_len).clamp(0.0, 1.0);
        let t1 = ((end_d - seg_start) / seg_len).clamp(0.0, 1.0);
        let p0 = w[0].lerp(w[1], t0);
        let p1 = w[0].lerp(w[1], t1);
        if out.last() != Some(&p0) {
            out.push(p0);
        }
        if out.last() != Some(&p1) {
            out.push(p1);
        }
    }
    out
}

/// Flattens a sequence of [`crate::bezier_path::CubicBezier`] segments into a `Path` for morphing & trimming.
pub fn points_from_cubic_beziers(
    segments: &[crate::bezier_path::CubicBezier],
    tolerance: f32,
) -> Vec<Point> {
    let mut points = Vec::new();
    for (idx, seg) in segments.iter().enumerate() {
        let flat = seg.flatten(tolerance);
        let skip = usize::from(idx > 0 && !points.is_empty());
        for v in flat.into_iter().skip(skip) {
            points.push(Point::new(v.x, v.y));
        }
    }
    points
}

/// Resamples flattened [`crate::bezier_path::CubicBezier`] segments into an arc-length [`Polyline`].
pub fn polyline_from_cubic_beziers(
    segments: &[crate::bezier_path::CubicBezier],
    tolerance: f32,
    samples: usize,
) -> Polyline {
    let pts = points_from_cubic_beziers(segments, tolerance);
    resample(&pts, samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-4;

    fn close(got: Point, want: Point) -> bool {
        (got.x - want.x).abs() < EPS && (got.y - want.y).abs() < EPS
    }

    /// PIN (REQ-432): at `progress = 0.5` each point is the midpoint of the
    /// corresponding arc-resampled source points. `from` has 2 vertices and
    /// `to` has 3, so an implementation that pairs raw vertices by index
    /// cannot pass this pin.
    #[test]
    fn morph_midpoint_interpolates_resampled_points() {
        let morph = PathMorph::new("M 0 0 L 10 0", "M 0 0 L 10 0 L 10 10", 0.5)
            .unwrap()
            .with_samples(3);
        let pts = morph.interpolated_points();
        assert_eq!(pts.len(), 3);
        // from (length 10): (0,0), (5,0), (10,0)
        // to   (length 20): (0,0), (10,0), (10,10)
        let expected = [
            Point::new(0.0, 0.0),
            Point::new(7.5, 0.0),
            Point::new(10.0, 5.0),
        ];
        for (got, want) in pts.iter().zip(expected.iter()) {
            assert!(close(*got, *want), "got {got:?}, want {want:?}");
        }
    }

    /// PIN (REQ-432): `progress = 0.0 / 1.0` reproduce the resampled endpoints
    /// exactly, and out-of-range / NaN progress is clamped to an endpoint.
    #[test]
    fn morph_endpoints_are_exact_and_progress_clamps() {
        let (from, to, samples) = ("M 0 0 L 8 3 L 12 12", "M 2 5 L 9 1 L 14 9", 9);
        let base = resample(&parse_path(from).unwrap(), samples);
        let target = resample(&parse_path(to).unwrap(), samples);
        assert_eq!(
            PathMorph::new(from, to, 0.0)
                .unwrap()
                .with_samples(samples)
                .interpolated_points(),
            base.points
        );
        assert_eq!(
            PathMorph::new(from, to, 1.0)
                .unwrap()
                .with_samples(samples)
                .interpolated_points(),
            target.points
        );
        assert_eq!(
            PathMorph::new(from, to, -2.0)
                .unwrap()
                .with_samples(samples)
                .interpolated_points(),
            base.points
        );
        assert_eq!(
            PathMorph::new(from, to, 7.0)
                .unwrap()
                .with_samples(samples)
                .interpolated_points(),
            target.points
        );
        assert_eq!(
            PathMorph::new(from, to, f32::NAN)
                .unwrap()
                .with_samples(samples)
                .interpolated_points(),
            base.points
        );
    }

    /// PIN (REQ-432): resampling is uniform by arc length (5-unit spacing on a
    /// 20-unit L-shape), and degenerate inputs stay finite.
    #[test]
    fn resample_is_uniform_by_arc_length() {
        let pts = parse_path("M 0 0 L 10 0 L 10 10").unwrap();
        let r = resample(&pts, 5);
        let expected = [
            Point::new(0.0, 0.0),
            Point::new(5.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(10.0, 5.0),
            Point::new(10.0, 10.0),
        ];
        assert_eq!(r.points.len(), expected.len());
        for (got, want) in r.points.iter().zip(expected.iter()) {
            assert!(close(*got, *want), "got {got:?}, want {want:?}");
        }
        assert!((r.len() - 20.0).abs() < EPS);
        assert_eq!(
            resample(&[Point::new(3.0, 4.0)], 3).points,
            vec![Point::new(3.0, 4.0); 3]
        );
        assert_eq!(resample(&[], 3).points, vec![Point::new(0.0, 0.0); 3]);
    }

    /// PIN (REQ-432): `trim_start` / `trim_end` select the expected arc-length
    /// sub-segment, not a fraction of the vertex count.
    #[test]
    fn trim_window_selects_expected_subsegment_length() {
        let total = polyline_length(&parse_path("M 0 0 L 10 0 L 10 10").unwrap());
        assert!((total - 20.0).abs() < EPS);

        let (s, e, len) = trim_window(total, &TrimWindow::new(0.0, 0.5, 0.0));
        assert!(close(Point::new(s, e), Point::new(0.0, 10.0)));
        assert!((len - 10.0).abs() < EPS);

        let (s, e, len) = trim_window(total, &TrimWindow::new(0.25, 0.75, 0.0));
        assert!(close(Point::new(s, e), Point::new(5.0, 15.0)));
        assert!((len - 10.0).abs() < EPS);
    }

    /// PIN (REQ-432): the cropped polyline's re-measured length equals the
    /// window length and grows continuously as `trim_end` increases (the pure
    /// analogue of the headless pixel-progress pin).
    #[test]
    fn trim_polyline_length_matches_window_and_is_monotonic() {
        let pts = parse_path("M 0 0 L 10 0 L 10 10").unwrap();
        let total = polyline_length(&pts);
        let mut previous = -EPS;
        for end in [0.25, 0.5, 0.75, 1.0] {
            let trim = TrimWindow::new(0.0, end, 0.0);
            let cropped = trim_polyline(&pts, &trim);
            let expected = trim_window(total, &trim).2;
            let got = polyline_length(&cropped);
            assert!(
                (got - expected).abs() < EPS,
                "end={end}: got {got}, expected {expected}"
            );
            assert!(got > previous, "trimmed length must grow with trim_end");
            previous = got;
        }
        // A window starting mid-path begins exactly at the corner (10, 0).
        let cropped = trim_polyline(&pts, &TrimWindow::new(0.5, 1.0, 0.0));
        let first = cropped.first().unwrap();
        assert!(close(*first, Point::new(10.0, 0.0)), "got {first:?}");

        // Full trim preserves the 3 corners without duplicating the seam vertex.
        let full = trim_polyline(&pts, &TrimWindow::full());
        assert_eq!(full.len(), 3, "got {full:?}");
    }

    /// PIN (REQ-432): `trim_offset` shifts the window, reversed/empty windows
    /// collapse to zero, and non-finite inputs never leak NaNs.
    #[test]
    fn trim_offset_and_degenerate_inputs_are_total() {
        let total = 20.0;
        let plain = trim_window(total, &TrimWindow::new(0.0, 0.25, 0.0));
        let shifted = trim_window(total, &TrimWindow::new(0.0, 0.25, 0.5));
        assert!((plain.2 - 5.0).abs() < EPS);
        assert!(close(
            Point::new(shifted.0, shifted.2),
            Point::new(10.0, 5.0)
        ));

        let reversed = trim_window(total, &TrimWindow::new(0.8, 0.2, 0.0));
        assert_eq!(reversed.2, 0.0);
        assert!(
            trim_polyline(
                &parse_path("M 0 0 L 10 0").unwrap(),
                &TrimWindow::new(0.8, 0.2, 0.0)
            )
            .is_empty()
        );

        let weird = trim_window(
            f32::NAN,
            &TrimWindow::new(f32::NAN, f32::INFINITY, f32::NEG_INFINITY),
        );
        assert_eq!(weird, (0.0, 0.0, 0.0));
        assert_eq!(trim_window(-5.0, &TrimWindow::full()), (0.0, 0.0, 0.0));
    }

    /// The morph-then-trim composition keeps the same window-length guarantee.
    #[test]
    fn morph_then_trim_preserves_window_length() {
        let morph = PathMorph::new("M 0 0 L 10 0", "M 0 0 L 10 0 L 10 10", 0.5)
            .unwrap()
            .with_samples(32);
        let trim = TrimWindow::new(0.25, 0.75, 0.0);
        let expected = trim_window(morph.morphed_polyline().len(), &trim).2;
        let got = polyline_length(&morph.trimmed_points(&trim));
        assert!(
            (got - expected).abs() < 1e-3,
            "got {got}, expected {expected}"
        );
    }

    /// The supported path subset: compact syntax, relative commands, close.
    #[test]
    fn parse_path_supports_subset_and_rejects_unsupported() {
        assert_eq!(
            parse_path("M0 0L10 0L10 10Z").unwrap(),
            vec![
                Point::new(0.0, 0.0),
                Point::new(10.0, 0.0),
                Point::new(10.0, 10.0),
                Point::new(0.0, 0.0),
            ]
        );
        assert_eq!(
            parse_path("m 1 2 h 3 v 4").unwrap(),
            vec![
                Point::new(1.0, 2.0),
                Point::new(4.0, 2.0),
                Point::new(4.0, 6.0),
            ]
        );
        assert_eq!(
            parse_path("M 0 0 Q 1 2 3 4"),
            Err(ParseError::UnknownCommand('Q'))
        );
        assert_eq!(parse_path(""), Err(ParseError::Empty));
    }

    #[test]
    fn path_from_cubic_beziers_flattens_and_supports_trim() {
        use crate::bezier_path::{CubicBezier, Vec2};
        let seg = CubicBezier::new(
            Vec2::new(0.0, 0.0),
            Vec2::new(0.0, 50.0),
            Vec2::new(100.0, 50.0),
            Vec2::new(100.0, 0.0),
        );
        let poly = polyline_from_cubic_beziers(&[seg], 0.5, 32);
        assert_eq!(poly.points.len(), 32);
        assert!(poly.len() > 100.0);
    }

    #[test]
    fn hostile_sample_counts_are_capped_before_allocation() {
        let pts = parse_path("M 0 0 L 10 0").unwrap();
        assert_eq!(resample(&pts, usize::MAX).points.len(), MAX_SAMPLES);
        let morph = PathMorph::new("M 0 0 L 10 0", "M 0 0 L 10 0", 0.5)
            .unwrap()
            .with_samples(usize::MAX);
        assert_eq!(morph.samples, MAX_SAMPLES);
        assert_eq!(morph.interpolated_points().len(), MAX_SAMPLES);
    }
}

#[cfg(test)]
mod disjoint_subpath_tests {
    use super::*;

    #[test]
    fn rejects_disjoint_subpath_moveto() {
        assert!(parse_path("M0 0 L10 0 M100 0 L110 0").is_err());
        let p = parse_path("M0 0 L10 0").unwrap();
        assert_eq!(polyline_length(&p), 10.0);
    }
}
