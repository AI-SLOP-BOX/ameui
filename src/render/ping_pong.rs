//! REQ-434 — opt-in ping-pong feedback buffer for multipass shaders.
//!
//! This is the **pure algorithm slice only**. It models the front/back index
//! dance of two offscreen textures and the per-texel feedback accumulation that
//! turns a single-pass shader (`REQ-427`) into a trail / afterimage / fluid
//! feedback effect. It performs **no GPU work**: there is no `wgpu` texture,
//! no bind-group, no `prev_frame` uniform binding and no `.ame` DSL wiring.
//! A host renderer is expected to feed the indices and scalar samples here and
//! mirror the resulting state onto its own textures. See the residual note at
//! the bottom of this module.
//!
//! The two halves compose and are pinned independently:
//!
//! * [`PingPongBuffers`] is a two-slot state machine. A pass reads the `front`
//!   slot (the texture holding the most recent output) and writes the `back`
//!   slot; [`PingPongBuffers::swap`] then promotes the freshly-written slot to
//!   `front`. Consequently the slot written on pass *N* is the slot read on
//!   pass *N+1* — that identity is the "previous frame becomes next frame's
//!   `prev_frame` input" completion condition, pinned headlessly.
//! * [`feedback_blend`] computes one accumulated sample:
//!   `out = next + prev * decay`. With `decay == 0` it is an exact identity
//!   (`out == next`); with `decay > 0` prior content survives and accumulates
//!   toward the finite limit `next / (1 - decay)`. The decay input is clamped
//!   to [`MAX_DECAY`] so the accumulation is always bounded and finite-safe.

/// Upper bound on the feedback decay factor.
///
/// Keeping `decay <= MAX_DECAY` (strictly below `1.0`) guarantees that a
/// constant input converges to the finite limit `next / (1 - decay)` instead
/// of growing without bound. Inputs above this are clamped; inputs that are not
/// finite fall back to `0.0` (no feedback).
pub const MAX_DECAY: f32 = 0.99;

/// Read/write texture slots for one pass of the ping-pong chain.
///
/// `read` is the slot that holds the previous output (bound as `prev_frame`);
/// `write` is the slot the shader renders into on this pass. They are always
/// distinct indices into the two-slot texture pair (`0` and `1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PassTargets {
    pub read: usize,
    pub write: usize,
}

impl PassTargets {
    /// The two slots must be distinct and address a two-slot pair.
    pub fn is_valid(&self) -> bool {
        self.read < 2 && self.write < 2 && self.read != self.write
    }
}

/// Two-slot ping-pong state machine for a chain of multipass shader passes.
///
/// Invariants (all enforced by construction and checked by the pins):
/// * `front != back` and both are in `0..2`.
/// * [`Self::targets`] always reports `read == front`, `write == back`.
/// * [`Self::swap`] exchanges them, so `read(N+1) == write(N)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PingPongBuffers {
    /// Slot holding the most recent completed output (read on the next pass).
    front: usize,
    /// Slot that is the render target of the upcoming pass.
    back: usize,
    /// Number of passes that have been swapped so far (diagnostic / pins).
    passes: u64,
}

impl Default for PingPongBuffers {
    fn default() -> Self {
        Self::new()
    }
}

impl PingPongBuffers {
    /// Start with slot `0` holding the (empty) previous output and slot `1` as
    /// the first write target.
    pub fn new() -> Self {
        Self {
            front: 0,
            back: 1,
            passes: 0,
        }
    }

    /// Slot holding the latest completed output — bind this as `prev_frame`.
    pub fn front(&self) -> usize {
        self.front
    }

    /// Slot that the next pass renders into.
    pub fn back(&self) -> usize {
        self.back
    }

    /// Number of passes completed via [`Self::swap`].
    pub fn passes(&self) -> u64 {
        self.passes
    }

    /// Read/write slots for the upcoming pass, without advancing state.
    pub fn targets(&self) -> PassTargets {
        PassTargets {
            read: self.front,
            write: self.back,
        }
    }

    /// Promote the just-written `back` slot to `front` and recycle the old
    /// `front` as the new write target. Call after a pass finishes rendering.
    pub fn swap(&mut self) {
        std::mem::swap(&mut self.front, &mut self.back);
        self.passes = self.passes.saturating_add(1);
    }

    /// Convenience: report the upcoming pass's targets, then [`Self::swap`].
    ///
    /// The returned targets describe the pass that was just performed, so the
    /// next call's `read` index equals this call's `write` index.
    pub fn run_pass(&mut self) -> PassTargets {
        let targets = self.targets();
        self.swap();
        targets
    }

    /// Reset to the initial state (slot `0` front, slot `1` back, 0 passes).
    pub fn reset(&mut self) {
        *self = Self::new();
    }
}

/// Accumulate one feedback sample: `out = next + prev * decay`.
///
/// * `prev` — the corresponding texel sampled from the previous output slot
///   (the `prev_frame` uniform).
/// * `next` — the freshly computed shader value for this pass/frame.
/// * `decay` — how much of `prev` survives. Clamped to `0..=MAX_DECAY`; non-finite
///   inputs become `0.0` (no feedback).
///
/// With `decay == 0` this is an exact identity (`out == next`). With `decay > 0`
/// it accumulates prior content and converges toward `next / (1 - decay)` for
/// a constant `next`. The result is always finite: overflow saturates to
/// `±f32::MAX` and NaN inputs are treated as `0.0`.
pub fn feedback_blend(prev: f32, next: f32, decay: f32) -> f32 {
    let prev = finite_or_saturate(prev);
    let next = finite_or_saturate(next);
    let decay = sanitize_decay(decay);
    let out = next + prev * decay;
    finite_or_saturate(out)
}

/// Map a scalar to a finite value: NaN -> 0, infinities -> saturated bounds.
fn finite_or_saturate(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else if value == f32::INFINITY {
        f32::MAX
    } else if value == f32::NEG_INFINITY {
        -f32::MAX
    } else {
        value
    }
}

/// Clamp `decay` into `0..=MAX_DECAY`; non-finite means "no feedback".
fn sanitize_decay(decay: f32) -> f32 {
    if !decay.is_finite() {
        return 0.0;
    }
    decay.clamp(0.0, MAX_DECAY)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-4;

    /// PIN (REQ-434): successive passes alternate between the two slots, the
    /// read and write indices are always distinct, and the slot written on one
    /// pass is exactly the slot read on the next (the feedback identity).
    #[test]
    fn successive_passes_alternate_read_and_write_targets() {
        let mut buffers = PingPongBuffers::new();
        let mut targets = Vec::new();
        for _ in 0..6 {
            let t = buffers.run_pass();
            assert!(t.is_valid(), "invalid targets: {t:?}");
            targets.push(t);
        }

        assert_eq!(
            targets,
            vec![
                PassTargets { read: 0, write: 1 },
                PassTargets { read: 1, write: 0 },
                PassTargets { read: 0, write: 1 },
                PassTargets { read: 1, write: 0 },
                PassTargets { read: 0, write: 1 },
                PassTargets { read: 1, write: 0 },
            ],
            "passes must alternate 0->1 / 1->0"
        );

        // The discriminating part: each pass reads what the previous wrote.
        for pair in targets.windows(2) {
            assert_eq!(
                pair[1].read, pair[0].write,
                "next frame must sample the texture written by the prior frame"
            );
        }
        assert_eq!(buffers.passes(), 6);
    }

    /// PIN (REQ-434): a fresh machine reads slot 0 / writes slot 1, and `reset`
    /// restores that exact state.
    #[test]
    fn initial_and_reset_state_are_stable() {
        let mut buffers = PingPongBuffers::new();
        assert_eq!(buffers.front(), 0);
        assert_eq!(buffers.back(), 1);
        assert_eq!(buffers.targets(), PassTargets { read: 0, write: 1 });
        assert_eq!(buffers.passes(), 0);

        buffers.run_pass();
        buffers.run_pass();
        assert!(buffers.passes() > 0);
        buffers.reset();
        assert_eq!(buffers, PingPongBuffers::new());
    }

    /// PIN (REQ-434): zero decay is an exact identity — no feedback whatsoever.
    #[test]
    fn zero_decay_is_exact_identity() {
        for &(prev, next) in &[(0.0, 0.5), (7.0, 0.25), (-3.0, 9.0), (f32::MAX, 1.0)] {
            assert_eq!(feedback_blend(prev, next, 0.0), next);
        }
        // With no previous content, the fresh value wins for any decay.
        assert_eq!(feedback_blend(0.0, 0.7, MAX_DECAY), 0.7);
    }

    /// PIN (REQ-434): feedback accumulates across frames and is decay-limited
    /// — a constant input converges to `next / (1 - decay)` and stays finite.
    #[test]
    fn accumulation_grows_then_converges_to_finite_limit() {
        let (next, decay) = (0.1_f32, 0.9_f32);
        let limit = next / (1.0 - decay); // == 1.0

        // A decay=0 chain never accumulates: every frame is just `next`.
        let mut flat = 0.0_f32;
        for _ in 0..200 {
            flat = feedback_blend(flat, next, 0.0);
        }
        assert!((flat - next).abs() < EPS, "decay=0 must not accumulate");

        // A decay>0 chain accumulates monotonically toward the finite limit.
        let mut acc = 0.0_f32;
        let mut previous = acc;
        for _ in 0..200 {
            acc = feedback_blend(acc, next, decay);
            assert!(acc >= previous - EPS, "accumulation must not decrease");
            assert!(acc.is_finite());
            previous = acc;
        }
        assert!(
            acc > next * 3.0,
            "feedback must accumulate beyond a single frame: {acc}"
        );
        assert!(
            (acc - limit).abs() < 1e-2,
            "accumulation must converge to next/(1-decay)={limit}: {acc}"
        );

        // Discriminating: the decaying chain differs from the no-feedback one.
        assert!(acc > flat + 0.5);
    }

    /// PIN (REQ-434): decay is clamped/finite-safe and the output never becomes
    /// non-finite, even for pathological inputs.
    #[test]
    fn decay_is_clamped_and_output_is_finite_safe() {
        // Above the cap behaves exactly as the cap; below zero behaves as zero.
        assert_eq!(
            feedback_blend(3.0, 0.5, 5.0),
            feedback_blend(3.0, 0.5, MAX_DECAY)
        );
        assert_eq!(
            feedback_blend(3.0, 0.5, -2.0),
            feedback_blend(3.0, 0.5, 0.0)
        );
        // Non-finite decay collapses to "no feedback".
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(feedback_blend(3.0, 0.5, bad), 0.5);
        }

        // No combination of hostile texels / decay yields NaN or infinity.
        let hostile = [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::MAX,
            f32::MIN,
            0.0,
        ];
        for &prev in &hostile {
            for &next in &hostile {
                for &decay in &hostile {
                    let out = feedback_blend(prev, next, decay);
                    assert!(
                        out.is_finite(),
                        "out={out} prev={prev} next={next} decay={decay}"
                    );
                }
            }
        }
    }

    /// Run one frame: sample `front` as `prev_frame`, blend with `next`, write
    /// into `back`, then swap. Returns the pass's targets and its output row.
    fn run_frame(
        buffers: &mut PingPongBuffers,
        slots: &mut [Vec<f32>; 2],
        next: &[f32],
        decay: f32,
    ) -> (PassTargets, Vec<f32>) {
        let targets = buffers.targets();
        let prev_row = &slots[targets.read];
        let out: Vec<f32> = next
            .iter()
            .enumerate()
            .map(|(i, &n)| feedback_blend(prev_row[i], n, decay))
            .collect();
        slots[targets.write].copy_from_slice(&out);
        buffers.swap();
        (targets, out)
    }

    /// PIN (REQ-434, completion condition): an impulse written on frame 1 is
    /// read back as the `prev_frame` texture input on frame 2 and survives,
    /// decayed, on frame 3 — using the ping-pong slot indices end to end.
    #[test]
    fn previous_frame_output_feeds_next_frame_texture_input() {
        let decay = 0.9_f32;
        let mut buffers = PingPongBuffers::new();
        let mut slots = [vec![0.0_f32; 4], vec![0.0_f32; 4]];

        // Frame 1: inject an impulse at texel 1 into the fresh (zero) buffer.
        let (t1, out1) = run_frame(&mut buffers, &mut slots, &[0.0, 1.0, 0.0, 0.0], decay);
        assert_eq!(t1, PassTargets { read: 0, write: 1 });
        assert_eq!(out1[1], 1.0);

        // Frame 2: no new input, yet texel 1 is non-zero because frame 1's
        // output slot is now the read slot. This is the core completion pin.
        let (t2, out2) = run_frame(&mut buffers, &mut slots, &[0.0; 4], decay);
        assert_eq!(t2.read, t1.write, "frame 2 must read frame 1's write slot");
        assert!(
            (out2[1] - decay).abs() < EPS,
            "prior frame must feed back: {:?}",
            out2
        );
        assert!(
            out2[1] > 0.0 && out2[1] < 1.0,
            "impulse must be decayed, frozen, and bounded"
        );

        // Frame 3: the afterimage decays again rather than vanishing or growing.
        let (t3, out3) = run_frame(&mut buffers, &mut slots, &[0.0; 4], decay);
        assert_eq!(t3.read, t2.write);
        assert!(
            (out3[1] - decay * decay).abs() < EPS,
            "feedback must keep decaying: {:?}",
            out3
        );
        assert!(out3[1] < out2[1], "afterimage must fade across frames");

        // A decay=0 run leaves no trace: frame 2 is entirely dark.
        let mut flat = PingPongBuffers::new();
        let mut flat_slots = [vec![0.0_f32; 4], vec![0.0_f32; 4]];
        run_frame(&mut flat, &mut flat_slots, &[0.0, 1.0, 0.0, 0.0], 0.0);
        let (_, flat_out2) = run_frame(&mut flat, &mut flat_slots, &[0.0; 4], 0.0);
        assert_eq!(flat_out2, vec![0.0; 4], "no decay => no feedback trail");
    }
}

// ---------------------------------------------------------------------------
// Residual (REQ-434): this module deliberately stops at the pure state machine
// and scalar accumulation. The following remain out of scope here and are NOT
// implemented: allocation/binding of real wgpu textures, a `prev_frame`
// uniform bind group, WGSL shader variants for trails/ripples/fluids, `.ame`
// DSL declarations/modifiers, and the GPU/headless *pixel* snapshot test that
// the upstream request describes. Index alternation and feedback accumulation
// are pinned here at the CPU level; a renderer host must mirror them onto GPU
// textures and add the pixel-level snapshot verification separately.
