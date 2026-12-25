//! Display HDR / EDR headroom query and surface configuration (#958).
//!
//! Creative apps on macOS, Windows, and Linux can query the active display's
//! extended dynamic range headroom via [`hdr_output_capabilities`] and opt into
//! HDR surface formats with graceful SDR fallback via
//! [`HdrSurfacePreference::resolve_format`].

use std::sync::RwLock;

/// Active display's HDR / EDR headroom capabilities.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HdrOutputCapabilities {
    /// Whether the display supports extended dynamic range output.
    pub hdr_supported: bool,
    /// Current peak luminance multiplier relative to SDR reference white (`>= 1.0`).
    pub edr_headroom: f32,
    /// Maximum potential headroom supported by the display (`>= edr_headroom`).
    pub max_edr_headroom: f32,
}

impl Default for HdrOutputCapabilities {
    fn default() -> Self {
        Self::sdr()
    }
}

impl HdrOutputCapabilities {
    /// Standard dynamic range display with no headroom beyond reference white.
    pub const fn sdr() -> Self {
        Self {
            hdr_supported: false,
            edr_headroom: 1.0,
            max_edr_headroom: 1.0,
        }
    }

    /// Creates a sanitized capabilities snapshot, clamping invalid/non-finite
    /// headroom values safely to at least `1.0`.
    pub fn new(hdr_supported: bool, edr_headroom: f32, max_edr_headroom: f32) -> Self {
        if !hdr_supported {
            return Self::sdr();
        }
        let current = if edr_headroom.is_finite() {
            edr_headroom.max(1.0)
        } else {
            1.0
        };
        let maximum = if max_edr_headroom.is_finite() {
            max_edr_headroom.max(current)
        } else {
            current
        };
        Self {
            hdr_supported: true,
            edr_headroom: current,
            max_edr_headroom: maximum,
        }
    }
}

/// Requested swapchain surface range mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HdrSurfacePreference {
    /// Always use an SDR surface format.
    #[default]
    SdrOnly,
    /// Request an HDR/scRGB extended-range surface when available, falling back to SDR.
    PreferHdr,
}

/// Resolved swapchain surface format class after applying display capabilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedSurfaceRange {
    /// Standard 8-bit/10-bit sRGB / SDR surface.
    Sdr,
    /// Extended-range linear/scRGB HDR surface.
    HdrExtended,
}

impl HdrSurfacePreference {
    /// Resolve the requested preference against live display capabilities.
    pub const fn resolve(self, caps: HdrOutputCapabilities) -> ResolvedSurfaceRange {
        match self {
            Self::PreferHdr if caps.hdr_supported && caps.edr_headroom > 1.0 => {
                ResolvedSurfaceRange::HdrExtended
            }
            _ => ResolvedSurfaceRange::Sdr,
        }
    }
}

static HDR_CAPABILITIES: RwLock<HdrOutputCapabilities> = RwLock::new(HdrOutputCapabilities::sdr());

/// Returns the most recently reported HDR/EDR display capabilities.
pub fn hdr_output_capabilities() -> HdrOutputCapabilities {
    HDR_CAPABILITIES
        .read()
        .map(|guard| *guard)
        .unwrap_or_default()
}

/// Updates the host-reported HDR/EDR capabilities.
pub fn set_hdr_output_capabilities(caps: HdrOutputCapabilities) {
    if let Ok(mut guard) = HDR_CAPABILITIES.write() {
        *guard = HdrOutputCapabilities::new(
            caps.hdr_supported,
            caps.edr_headroom,
            caps.max_edr_headroom,
        );
    }
}

/// Resets HDR capabilities back to SDR default.
pub fn clear_hdr_output_capabilities() {
    if let Ok(mut guard) = HDR_CAPABILITIES.write() {
        *guard = HdrOutputCapabilities::sdr();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn hdr_capabilities_clamp_and_resolve_with_sdr_fallback() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_hdr_output_capabilities();
        assert_eq!(hdr_output_capabilities(), HdrOutputCapabilities::sdr());
        assert_eq!(
            HdrSurfacePreference::PreferHdr.resolve(hdr_output_capabilities()),
            ResolvedSurfaceRange::Sdr
        );

        let sanitized = HdrOutputCapabilities::new(true, f32::NAN, 4.0);
        assert_eq!(sanitized.edr_headroom, 1.0);
        assert_eq!(sanitized.max_edr_headroom, 4.0);
        assert_eq!(
            HdrSurfacePreference::PreferHdr.resolve(sanitized),
            ResolvedSurfaceRange::Sdr
        );

        set_hdr_output_capabilities(HdrOutputCapabilities::new(true, 2.5, 4.0));
        let active = hdr_output_capabilities();
        assert!(active.hdr_supported);
        assert_eq!(active.edr_headroom, 2.5);
        assert_eq!(
            HdrSurfacePreference::PreferHdr.resolve(active),
            ResolvedSurfaceRange::HdrExtended
        );
        assert_eq!(
            HdrSurfacePreference::SdrOnly.resolve(active),
            ResolvedSurfaceRange::Sdr
        );

        clear_hdr_output_capabilities();
    }
}
