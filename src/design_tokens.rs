//! REQ-574 — general property transitions beyond opacity + reusable tokens.
//!
//! Opacity is not the only property worth animating. A card that lifts on hover
//! also changes its fill colour, its corner radius, its elevation/padding and so
//! on. This module is the small, deterministic, `std`-only core that makes those
//! *other* properties first-class:
//!
//! * [`Color`], [`Radius`] and [`PropertyValue`] are the interpolatable value
//!   kinds. [`PropertyTransition`] samples any of them over an explicit
//!   millisecond clock using the crate's shared [`Ease`] curves — there is no
//!   opacity-only special case.
//! * [`Token`] is a named `Color`/`f32` value (or an alias of another token),
//!   [`TokenSet`] is a set of tokens with live parent inheritance and
//!   name-based resolution. A token is declared once and reused by name, so a
//!   derived set can point at the same definition instead of duplicating a
//!   literal; updating the definition updates every consumer.
//! * [`PropertyTransition::from_tokens`] is the bridge: resolved tokens become
//!   the endpoints of a property transition, so a palette change flows into
//!   non-opacity animation without editing paint code.
//!
//! This module holds no clock, widget, renderer or `.ame` DSL wiring itself:
//! elapsed time is supplied by the caller in milliseconds (matching the rest
//! of the crate's pure animation slices). The renderer resolves an attached
//! `TokenSet` onto the active `Theme` each draw and samples property
//! transitions from its animation clock (`widgets::property_transitions`).
//!
//! Why the pins are discriminating:
//! * `pin_tokens_are_single_source_and_inherited` requires two independent
//!   derived sets and an alias to observe a *late* base-token change. A stub
//!   that snapshots tokens at derivation time, or duplicates the literal in
//!   each consumer, fails.
//! * `pin_non_opacity_properties_interpolate` requires exact colour and
//!   per-corner radius midpoints. A stub that only tweens opacity (or snaps to
//!   the nearest endpoint) fails immediately.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use crate::theme::Theme;
use crate::transition::Ease;

/// Maximum alias hops followed by [`TokenSet::resolve`] before a cycle (or an
/// accidentally long chain) fails closed to `None`.
const MAX_ALIAS_HOPS: usize = 64;

/// Clamp a channel/strength into `0..=1`; a non-finite channel is `0`.
fn finite_unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Clamp a length-like value into `0..`; a non-finite length is `0`.
fn finite_len(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

/// Clamp a fraction into `0..=1`, mapping NaN to `0.0`.
fn unit(t: f32) -> f32 {
    if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) }
}

/// Finite-safe weighted lerp: a non-finite operand fails closed to `0.0`.
fn lerp_component(a: f32, b: f32, t: f32) -> f32 {
    if a.is_finite() && b.is_finite() {
        a * (1.0 - t) + b * t
    } else {
        0.0
    }
}

/// A straight (non-premultiplied) sRGBA colour; each channel is in `0..=1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const TRANSPARENT: Self = Self::new_const(0.0, 0.0, 0.0, 0.0);
    pub const WHITE: Self = Self::new_const(1.0, 1.0, 1.0, 1.0);
    pub const BLACK: Self = Self::new_const(0.0, 0.0, 0.0, 1.0);

    const fn new_const(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Build a colour, clamping every channel into `0..=1`. Non-finite
    /// channels become `0`, so no NaN can ever reach a paint call site.
    pub fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self {
            r: finite_unit(r),
            g: finite_unit(g),
            b: finite_unit(b),
            a: finite_unit(a),
        }
    }

    /// Component-wise interpolation. Endpoints are exact; interior progress is
    /// clamped and finite-safe.
    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = unit(t);
        if t <= 0.0 {
            return self;
        }
        if t >= 1.0 {
            return other;
        }
        Self {
            r: lerp_component(self.r, other.r, t),
            g: lerp_component(self.g, other.g, t),
            b: lerp_component(self.b, other.b, t),
            a: lerp_component(self.a, other.a, t),
        }
    }

    /// Converts this color to [`vello::peniko::Color`] after finite-safe clamping.
    pub fn to_peniko(self) -> vello::peniko::Color {
        vello::peniko::Color::from_rgba8(
            (finite_unit(self.r) * 255.0).round() as u8,
            (finite_unit(self.g) * 255.0).round() as u8,
            (finite_unit(self.b) * 255.0).round() as u8,
            (finite_unit(self.a) * 255.0).round() as u8,
        )
    }
}

impl From<Color> for vello::peniko::Color {
    fn from(color: Color) -> Self {
        color.to_peniko()
    }
}

impl Default for Color {
    fn default() -> Self {
        Self::WHITE
    }
}

/// Per-corner rounding of a rectangle, in logical pixels.
///
/// Keeping the four corners separate is what makes a radius transition
/// genuinely different from a scalar opacity/number tween: each corner has its
/// own trajectory. [`Radius::uniform`] is the common "all corners equal" case.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radius {
    pub top_left: f32,
    pub top_right: f32,
    pub bottom_right: f32,
    pub bottom_left: f32,
}

impl Radius {
    pub const ZERO: Self = Self {
        top_left: 0.0,
        top_right: 0.0,
        bottom_right: 0.0,
        bottom_left: 0.0,
    };

    /// Build from explicit corner lengths (sanitized into `0..`).
    pub fn new(top_left: f32, top_right: f32, bottom_right: f32, bottom_left: f32) -> Self {
        Self {
            top_left: finite_len(top_left),
            top_right: finite_len(top_right),
            bottom_right: finite_len(bottom_right),
            bottom_left: finite_len(bottom_left),
        }
    }

    /// The same length on every corner.
    pub fn uniform(length: f32) -> Self {
        let length = finite_len(length);
        Self {
            top_left: length,
            top_right: length,
            bottom_right: length,
            bottom_left: length,
        }
    }

    /// Component-wise interpolation with exact endpoints and finite-safe
    /// interior progress.
    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = unit(t);
        if t <= 0.0 {
            return self;
        }
        if t >= 1.0 {
            return other;
        }
        Self {
            top_left: lerp_component(self.top_left, other.top_left, t),
            top_right: lerp_component(self.top_right, other.top_right, t),
            bottom_right: lerp_component(self.bottom_right, other.bottom_right, t),
            bottom_left: lerp_component(self.bottom_left, other.bottom_left, t),
        }
    }
}

impl Default for Radius {
    fn default() -> Self {
        Self::ZERO
    }
}

impl From<f32> for Radius {
    fn from(length: f32) -> Self {
        Self::uniform(length)
    }
}

/// Value carried by a [`Token`]: a colour or an `f32` number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TokenValue {
    Color(Color),
    Number(f32),
}

impl TokenValue {
    /// The colour value, if this token carries one.
    pub fn as_color(self) -> Option<Color> {
        match self {
            TokenValue::Color(color) => Some(color),
            TokenValue::Number(_) => None,
        }
    }

    /// The numeric value, if this token carries one.
    pub fn as_number(self) -> Option<f32> {
        match self {
            TokenValue::Number(value) => Some(value),
            TokenValue::Color(_) => None,
        }
    }
}

impl From<Color> for TokenValue {
    fn from(color: Color) -> Self {
        TokenValue::Color(color)
    }
}

impl From<f32> for TokenValue {
    fn from(value: f32) -> Self {
        TokenValue::Number(value)
    }
}

/// The interpolatable kinds understood by [`PropertyTransition`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PropertyKind {
    Color,
    Number,
    Radius,
}

impl PropertyKind {
    /// Stable lowercase name, useful for diagnostics/paint dispatch.
    pub const fn as_str(self) -> &'static str {
        match self {
            PropertyKind::Color => "color",
            PropertyKind::Number => "number",
            PropertyKind::Radius => "radius",
        }
    }
}

/// A property value that can be interpolated over time.
///
/// Opacity would be one `Number` among many here; there is no privileged
/// "opacity" variant, so the same machinery drives colour, radius, spacing,
/// elevation, etc.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PropertyValue {
    Color(Color),
    Number(f32),
    Radius(Radius),
}

impl PropertyValue {
    /// The kind of this value, used to reject cross-kind lerps.
    pub const fn kind(self) -> PropertyKind {
        match self {
            PropertyValue::Color(_) => PropertyKind::Color,
            PropertyValue::Number(_) => PropertyKind::Number,
            PropertyValue::Radius(_) => PropertyKind::Radius,
        }
    }

    /// Interpolate toward `other` by eased fraction `t`.
    ///
    /// Endpoints are exact even for mismatched kinds (so a transition always
    /// terminates on its target); a cross-kind *interior* sample fails closed
    /// to `None` rather than producing a nonsensical colour/number hybrid.
    pub fn lerp(self, other: Self, t: f32) -> Option<Self> {
        let t = unit(t);
        if t <= 0.0 {
            return Some(self);
        }
        if t >= 1.0 {
            return Some(other);
        }
        if self.kind() != other.kind() {
            return None;
        }
        match (self, other) {
            (PropertyValue::Color(a), PropertyValue::Color(b)) => {
                Some(PropertyValue::Color(a.lerp(b, t)))
            }
            (PropertyValue::Number(a), PropertyValue::Number(b)) => {
                Some(PropertyValue::Number(lerp_component(a, b, t)))
            }
            (PropertyValue::Radius(a), PropertyValue::Radius(b)) => {
                Some(PropertyValue::Radius(a.lerp(b, t)))
            }
            _ => None,
        }
    }
}

impl From<TokenValue> for PropertyValue {
    fn from(value: TokenValue) -> Self {
        match value {
            TokenValue::Color(color) => PropertyValue::Color(color),
            TokenValue::Number(number) => PropertyValue::Number(number),
        }
    }
}

/// How a [`Token`] gets its value.
#[derive(Clone, Debug, PartialEq)]
enum TokenDef {
    /// A literal colour/number declared here (the single source of truth).
    Value(TokenValue),
    /// Reuse another token by name, resolved in this token's scope.
    Alias(String),
}

/// A named design token: `name -> Color/f32 value` (or an alias of one).
#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    name: String,
    def: TokenDef,
}

impl Token {
    /// A colour token.
    pub fn color(name: impl Into<String>, color: Color) -> Self {
        Self {
            name: name.into(),
            def: TokenDef::Value(TokenValue::Color(color)),
        }
    }

    /// A numeric token. Non-finite numbers fail closed to `0`.
    pub fn number(name: impl Into<String>, value: f32) -> Self {
        let value = if value.is_finite() { value } else { 0.0 };
        Self {
            name: name.into(),
            def: TokenDef::Value(TokenValue::Number(value)),
        }
    }

    /// A token that reuses another token by name.
    pub fn alias(name: impl Into<String>, target: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            def: TokenDef::Alias(target.into()),
        }
    }

    /// This token's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The literal value, or `None` for an alias (follow [`TokenSet::resolve`]).
    pub fn value(&self) -> Option<TokenValue> {
        match self.def {
            TokenDef::Value(value) => Some(value),
            TokenDef::Alias(_) => None,
        }
    }

    /// Whether this token is an alias of another token.
    pub fn is_alias(&self) -> bool {
        matches!(self.def, TokenDef::Alias(_))
    }
}

/// A set of named tokens with live parent inheritance.
///
/// A child set resolves a name from its own tokens first, then follows aliases
/// in that scope, then walks to its parent. Because the parent is held shared,
/// a late change to a base token is observed by every derived set and alias —
/// the "single source of truth" property that makes tokens reusable instead of
/// copied. A local token only *shadows* the parent; it never mutates it.
#[derive(Debug, Default)]
pub struct TokenSet {
    tokens: Vec<Token>,
    parent: Option<Rc<RefCell<TokenSet>>>,
}

impl TokenSet {
    /// An empty root token set.
    pub fn new() -> Self {
        Self::default()
    }

    /// A derived set that inherits from `parent`.
    pub fn with_parent(parent: &Rc<RefCell<TokenSet>>) -> Self {
        Self {
            tokens: Vec::new(),
            parent: Some(Rc::clone(parent)),
        }
    }

    /// The parent set, if this is a derived set.
    pub fn parent(&self) -> Option<&Rc<RefCell<TokenSet>>> {
        self.parent.as_ref()
    }

    /// Insert (or shadow) a token by name. Returns `self` for chaining.
    pub fn insert(&mut self, token: Token) -> &mut Self {
        if let Some(slot) = self.tokens.iter_mut().find(|t| t.name == token.name) {
            *slot = token;
        } else {
            self.tokens.push(token);
        }
        self
    }

    /// Convenience: declare/replace a colour token by name.
    pub fn set_color(&mut self, name: impl Into<String>, color: Color) -> &mut Self {
        self.insert(Token::color(name, color))
    }

    /// Convenience: declare/replace a numeric token by name.
    pub fn set_number(&mut self, name: impl Into<String>, value: f32) -> &mut Self {
        self.insert(Token::number(name, value))
    }

    /// Convenience: declare/replace an alias token by name.
    pub fn set_alias(&mut self, name: impl Into<String>, target: impl Into<String>) -> &mut Self {
        self.insert(Token::alias(name, target))
    }

    /// Remove a locally declared token by name, returning it if present.
    pub fn remove(&mut self, name: &str) -> Option<Token> {
        let index = self.tokens.iter().position(|t| t.name == name)?;
        Some(self.tokens.remove(index))
    }

    /// Remove all locally declared tokens without mutating the parent set.
    pub fn clear(&mut self) {
        self.tokens.clear();
    }

    /// Number of tokens declared locally (parents are not counted).
    pub fn len(&self) -> usize {
        self.tokens.len()
    }

    /// Whether no tokens are declared locally.
    pub fn is_empty(&self) -> bool {
        self.tokens.is_empty()
    }

    /// Names of the locally declared tokens, in declaration order.
    pub fn names(&self) -> Vec<&str> {
        self.tokens
            .iter()
            .map(|token| token.name.as_str())
            .collect()
    }

    /// The locally declared token with `name` (no inheritance/alias lookup).
    pub fn local(&self, name: &str) -> Option<&Token> {
        self.tokens.iter().find(|token| token.name == name)
    }

    /// Resolve `name` to a concrete value, following aliases and parent sets.
    ///
    /// A missing name, a type-mismatched alias chain or an alias cycle resolves
    /// to `None` rather than panicking or returning a partial value.
    pub fn resolve(&self, name: &str) -> Option<TokenValue> {
        self.resolve_inner(name, 0)
    }

    /// Resolve `name` as a colour, or `None` if it is missing or not a colour.
    pub fn resolve_color(&self, name: &str) -> Option<Color> {
        self.resolve(name).and_then(TokenValue::as_color)
    }

    /// Resolve `name` as a number, or `None` if it is missing or not a number.
    pub fn resolve_number(&self, name: &str) -> Option<f32> {
        self.resolve(name).and_then(TokenValue::as_number)
    }

    fn resolve_inner(&self, name: &str, hops: usize) -> Option<TokenValue> {
        if hops > MAX_ALIAS_HOPS {
            return None;
        }
        match self.local(name) {
            Some(token) => match &token.def {
                TokenDef::Value(value) => Some(*value),
                TokenDef::Alias(target) => {
                    // Clone the target so the shared borrow of `self.tokens`
                    // ends before the recursive resolve starts.
                    let target = target.clone();
                    self.resolve_inner(&target, hops + 1)
                }
            },
            None => self
                .parent
                .as_ref()
                .and_then(|parent| parent.borrow().resolve_inner(name, hops + 1)),
        }
    }
}

/// A time-based interpolation of one property between two values.
///
/// The endpoints are already-resolved property values; elapsed time is fed in
/// by the host in milliseconds. The same spec drives colour, number and radius
/// transitions, so adding a new animatable property does not require a new
/// timing implementation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PropertyTransition {
    from: PropertyValue,
    to: PropertyValue,
    duration_ms: u64,
    ease: Ease,
}

impl PropertyTransition {
    /// Build a linear transition from `from` to `to` over `duration_ms`.
    pub const fn new(from: PropertyValue, to: PropertyValue, duration_ms: u64) -> Self {
        Self {
            from,
            to,
            duration_ms,
            ease: Ease::Linear,
        }
    }

    /// Build a transition directly from two resolved token values.
    pub const fn from_tokens(from: TokenValue, to: TokenValue, duration_ms: u64) -> Self {
        let from = match from {
            TokenValue::Color(color) => PropertyValue::Color(color),
            TokenValue::Number(number) => PropertyValue::Number(number),
        };
        let to = match to {
            TokenValue::Color(color) => PropertyValue::Color(color),
            TokenValue::Number(number) => PropertyValue::Number(number),
        };
        Self::new(from, to, duration_ms)
    }

    /// Override the easing curve applied to progress.
    pub const fn with_ease(mut self, ease: Ease) -> Self {
        self.ease = ease;
        self
    }

    /// The start value.
    pub const fn from(&self) -> PropertyValue {
        self.from
    }

    /// The destination value.
    pub const fn to(&self) -> PropertyValue {
        self.to
    }

    /// Duration in milliseconds.
    pub const fn duration_ms(&self) -> u64 {
        self.duration_ms
    }

    /// The easing curve.
    pub const fn ease(&self) -> Ease {
        self.ease
    }

    /// Eased progress in `0..=1` at `elapsed_ms`.
    ///
    /// A zero duration (or reaching the duration) yields `1.0` immediately, so
    /// one spec covers both "animate" and "jump" without a divide-by-zero.
    pub fn progress_ms(&self, elapsed_ms: u64) -> f32 {
        if self.duration_ms == 0 || elapsed_ms >= self.duration_ms {
            return 1.0;
        }
        let linear = (elapsed_ms as f64 / self.duration_ms as f64) as f32;
        self.ease.apply(linear.clamp(0.0, 1.0))
    }

    /// Sample the property value at `elapsed_ms`.
    ///
    /// Endpoints are exact. A cross-kind interior sample fails closed to the
    /// start value; a non-finite progress fails closed through [`Ease::apply`].
    pub fn sample_ms(&self, elapsed_ms: u64) -> PropertyValue {
        self.sample(self.progress_ms(elapsed_ms))
    }

    /// Sample at an already-computed eased fraction (useful for a shared clock
    /// or a manually driven scrubber).
    pub fn sample(&self, progress: f32) -> PropertyValue {
        self.from.lerp(self.to, progress).unwrap_or(self.from)
    }

    /// Whether the transition has reached (or passed) its destination.
    pub fn is_complete(&self, elapsed_ms: u64) -> bool {
        elapsed_ms >= self.duration_ms
    }
}

impl Default for PropertyTransition {
    fn default() -> Self {
        Self::new(PropertyValue::Number(0.0), PropertyValue::Number(1.0), 160)
    }
}

/// The paint properties a renderer can animate with a [`PropertyTransition`].
///
/// Each property declares the [`PropertyKind`] its target must carry; a
/// transition whose target has the wrong kind is ignored rather than producing
/// a nonsensical paint value. `Opacity` is listed only for completeness — the
/// existing opacity path remains — while the remaining variants are the
/// general, non-opacity set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TransitionProperty {
    FillColor,
    BorderColor,
    BorderWidth,
    Radius,
    PositionX,
    PositionY,
    Width,
    Height,
    Opacity,
}

impl TransitionProperty {
    /// The property value kind this channel requires.
    pub const fn expected_kind(self) -> PropertyKind {
        match self {
            TransitionProperty::FillColor | TransitionProperty::BorderColor => PropertyKind::Color,
            TransitionProperty::Radius => PropertyKind::Radius,
            TransitionProperty::BorderWidth
            | TransitionProperty::PositionX
            | TransitionProperty::PositionY
            | TransitionProperty::Width
            | TransitionProperty::Height
            | TransitionProperty::Opacity => PropertyKind::Number,
        }
    }

    /// Stable lowercase name for diagnostics.
    pub const fn as_str(self) -> &'static str {
        match self {
            TransitionProperty::FillColor => "fill_color",
            TransitionProperty::BorderColor => "border_color",
            TransitionProperty::BorderWidth => "border_width",
            TransitionProperty::Radius => "radius",
            TransitionProperty::PositionX => "position_x",
            TransitionProperty::PositionY => "position_y",
            TransitionProperty::Width => "width",
            TransitionProperty::Height => "height",
            TransitionProperty::Opacity => "opacity",
        }
    }
}

/// A retargetable transition between two [`PropertyValue`]s.
///
/// Unlike [`PropertyTransition`] (a stateless pair of endpoints), this keeps
/// the current sampled value so a new target can start *from wherever the
/// animation is right now*. That is what makes interruption and reversal
/// continuous: the caller supplies the millisecond clock, retargets at any
/// instant, and every sample stays pinned to an explicit `u64` time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PropertyTransitionState {
    transition: PropertyTransition,
    started_ms: u64,
    current: PropertyValue,
}

impl PropertyTransitionState {
    /// Start a transition at `start_ms` from one property value to another.
    pub fn new(
        from: PropertyValue,
        to: PropertyValue,
        duration_ms: u64,
        ease: Ease,
        start_ms: u64,
    ) -> Self {
        Self {
            transition: PropertyTransition::new(from, to, duration_ms).with_ease(ease),
            started_ms: start_ms,
            current: from,
        }
    }

    /// Start a transition from a resolved token value to another token value.
    pub fn from_tokens(
        from: TokenValue,
        to: TokenValue,
        duration_ms: u64,
        ease: Ease,
        start_ms: u64,
    ) -> Self {
        let from: PropertyValue = from.into();
        let to: PropertyValue = to.into();
        Self::new(from, to, duration_ms, ease, start_ms)
    }

    /// The current destination.
    pub const fn target(&self) -> PropertyValue {
        self.transition.to()
    }

    /// The value at the previous sample.
    pub const fn current(&self) -> PropertyValue {
        self.current
    }

    /// The millisecond at which the current leg began.
    pub const fn started_ms(&self) -> u64 {
        self.started_ms
    }

    /// Duration of the current leg in milliseconds.
    pub const fn duration_ms(&self) -> u64 {
        self.transition.duration_ms()
    }

    /// Sample and advance the stored current value at `now_ms`.
    ///
    /// Clocks that run backwards (or samples before the start) fail closed to
    /// the start of the current leg instead of wrapping elapsed time.
    pub fn sample_at(&mut self, now_ms: u64) -> PropertyValue {
        let elapsed = now_ms.saturating_sub(self.started_ms);
        self.current = self.transition.sample_ms(elapsed);
        self.current
    }

    /// Whether the current leg has reached its target at `now_ms`.
    pub fn is_complete(&self, now_ms: u64) -> bool {
        now_ms.saturating_sub(self.started_ms) >= self.transition.duration_ms()
    }

    /// Whether the state is settled on its target at `now_ms`.
    pub fn is_settled(&mut self, now_ms: u64) -> bool {
        self.sample_at(now_ms) == self.transition.to()
    }

    /// Retarget to `to`, starting from the value currently sampled at
    /// `now_ms`. Returns `false` when `to` has the wrong kind for this state's
    /// property, leaving the existing transition untouched.
    ///
    /// A retarget while still in flight is the interruption case: the current
    /// in-between value becomes the new leg's start, so the value never jumps.
    /// Retargeting to the original start mid-flight is the reversal case; the
    /// same rule sends it smoothly back from the current sample.
    pub fn retarget(
        &mut self,
        to: PropertyValue,
        duration_ms: u64,
        ease: Ease,
        now_ms: u64,
    ) -> bool {
        if to.kind() != self.transition.to().kind() {
            return false;
        }
        let current = self.sample_at(now_ms);
        self.transition = PropertyTransition::new(current, to, duration_ms).with_ease(ease);
        self.started_ms = now_ms;
        self.current = current;
        true
    }
}

impl TokenSet {
    /// Resolve this token set onto a base [`Theme`], returning the effective
    /// theme used by widget paint paths.
    ///
    /// Precedence (low to high): the base theme's own field value, inherited
    /// parent tokens, local tokens and aliases (local shadows parent). Only
    /// tokens present in this set override the theme; a missing token or a
    /// wrong-kind token leaves the base field untouched. An explicit app
    /// [`Theme`] override therefore wins for any field the token set does not
    /// bind, while a bound token always takes precedence over the base value.
    pub fn apply_to_theme(&self, theme: &Theme) -> Theme {
        let mut effective = *theme;
        for &name in Theme::COLOR_TOKEN_NAMES {
            if let Some(color) = self.resolve_color(name)
                && effective.set_token_color(name, color.to_peniko())
            {
                continue;
            }
        }
        for &name in Theme::NUMBER_TOKEN_NAMES {
            if let Some(value) = self.resolve_number(name)
                && effective.set_token_number(name, f64::from(value))
            {
                continue;
            }
        }
        effective
    }
}

#[cfg(test)]
#[path = "design_tokens/tests.rs"]
mod design_tokens_tests;
