use std::fmt;

/// A 2-D vector in Lottie's composition coordinate space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

impl Default for Vec2 {
    fn default() -> Self {
        Self::ZERO
    }
}

/// Normalized RGBA colour; Lottie stores channels in `0.0..=1.0`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const WHITE: Self = Self {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    pub const TRANSPARENT: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };

    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Converts this color into [`vello::peniko::Color`] after finite-safe clamping.
    pub fn to_peniko(self) -> vello::peniko::Color {
        let c = |v: f32| {
            let v = if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            };
            (v * 255.0).round() as u8
        };
        vello::peniko::Color::from_rgba8(c(self.r), c(self.g), c(self.b), c(self.a))
    }

    /// Creates an [`Rgba`] from [`vello::peniko::Color`].
    pub fn from_peniko(color: vello::peniko::Color) -> Self {
        let c = color.to_rgba8();
        Self::new(
            f32::from(c.r) / 255.0,
            f32::from(c.g) / 255.0,
            f32::from(c.b) / 255.0,
            f32::from(c.a) / 255.0,
        )
    }
}

impl From<Rgba> for vello::peniko::Color {
    fn from(color: Rgba) -> Self {
        color.to_peniko()
    }
}

impl From<vello::peniko::Color> for Rgba {
    fn from(color: vello::peniko::Color) -> Self {
        Self::from_peniko(color)
    }
}

impl Default for Rgba {
    fn default() -> Self {
        Self::WHITE
    }
}

/// Animated transform of a shape layer at one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    /// Position in composition pixels.
    pub position: Vec2,
    /// `0.0..=100.0` (Lottie's opacity scale).
    pub opacity: f32,
    /// Percent scale; `100.0` is identity.
    pub scale: Vec2,
}

/// Linear interpolation between two keyframe values.
pub trait Lerp: Copy {
    fn lerp(self, to: Self, t: f32) -> Self;
}

impl Lerp for f32 {
    fn lerp(self, to: Self, t: f32) -> Self {
        self + (to - self) * t
    }
}

impl Lerp for Vec2 {
    fn lerp(self, to: Self, t: f32) -> Self {
        Self::new(self.x.lerp(to.x, t), self.y.lerp(to.y, t))
    }
}

impl Lerp for Rgba {
    fn lerp(self, to: Self, t: f32) -> Self {
        Self::new(
            self.r.lerp(to.r, t),
            self.g.lerp(to.g, t),
            self.b.lerp(to.b, t),
            self.a.lerp(to.a, t),
        )
    }
}

/// Replace NaN / infinities with a finite fallback before any math touches a
/// value, so every emitted sample is finite.
pub(super) fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

/// One keyframe of a [`Track`], at an absolute composition frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Keyframe<T> {
    pub frame: f32,
    pub value: T,
}

impl<T> Keyframe<T> {
    pub fn new(frame: f32, value: T) -> Self {
        Self {
            frame: finite_or(frame, 0.0),
            value,
        }
    }
}

/// A sorted, linearly-interpolated sequence of [`Keyframe`]s.
#[derive(Debug, Clone, PartialEq)]
pub struct Track<T> {
    keyframes: Vec<Keyframe<T>>,
}

impl<T: Lerp + Default> Track<T> {
    /// Build a track, sorting keyframes by frame (host JSON need not be sorted).
    pub fn new(mut keyframes: Vec<Keyframe<T>>) -> Self {
        keyframes.sort_by(|a, b| a.frame.total_cmp(&b.frame));
        Self { keyframes }
    }

    /// A track whose value never changes.
    pub fn constant(value: T) -> Self {
        Self::new(vec![Keyframe::new(0.0, value)])
    }

    pub fn keyframes(&self) -> &[Keyframe<T>] {
        &self.keyframes
    }

    pub fn len(&self) -> usize {
        self.keyframes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keyframes.is_empty()
    }

    /// Value at `frame`, linearly interpolated and clamped to the keyframe
    /// range. Equal/duplicate frames resolve to the later value.
    pub fn sample(&self, frame: f32) -> T {
        if self.keyframes.is_empty() {
            return T::default();
        }
        let frame = finite_or(frame, self.keyframes[0].frame);
        let first = &self.keyframes[0];
        if frame <= first.frame {
            return first.value;
        }
        let last = &self.keyframes[self.keyframes.len() - 1];
        if frame >= last.frame {
            return last.value;
        }
        for pair in self.keyframes.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            if frame >= a.frame && frame <= b.frame {
                let span = b.frame - a.frame;
                let t = if span > 0.0 {
                    ((frame - a.frame) / span).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                return a.value.lerp(b.value, t);
            }
        }
        last.value
    }
}

/// Reasons a Lottie document cannot be parsed into a [`crate::lottie::LottieView`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LottieError {
    MalformedJson,
    MissingLayers,
    MissingField(&'static str),
}

impl fmt::Display for LottieError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MalformedJson => write!(f, "malformed Lottie JSON"),
            Self::MissingLayers => write!(f, "Lottie composition has no `layers` array"),
            Self::MissingField(name) => write!(f, "Lottie property missing `{name}`"),
        }
    }
}

impl std::error::Error for LottieError {}
