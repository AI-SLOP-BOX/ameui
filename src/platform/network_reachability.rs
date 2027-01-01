//! Network connectivity / offline reachability contract (`NWPathMonitor` / `ConnectivityManager`) (#860).
//!
//! Android hosts must declare `android.permission.ACCESS_NETWORK_STATE` in
//! their manifest; without it the backend reports [`NetworkStatus::Unknown`].

#![warn(clippy::undocumented_unsafe_blocks)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NetworkStatus {
    #[default]
    Unknown,
    Online,
    Offline,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NetworkState {
    pub status: NetworkStatus,
    pub is_metered: bool,
}

impl NetworkState {
    /// Returns `true` when the network is explicitly online.
    #[must_use]
    pub fn is_online(self) -> bool {
        self.status == NetworkStatus::Online
    }

    /// Returns `true` when the network is explicitly offline.
    #[must_use]
    pub fn is_offline(self) -> bool {
        self.status == NetworkStatus::Offline
    }

    /// Returns `true` when online over an unmetered connection.
    #[must_use]
    pub fn is_unmetered_online(self) -> bool {
        self.is_online() && !self.is_metered
    }
}

/// Host backend contract for querying current network reachability.
pub trait NetworkReachabilityBackend {
    fn current_state(&self) -> NetworkState;
}

/// Default no-op backend reporting [`NetworkState::default`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopNetworkReachabilityBackend;

impl NetworkReachabilityBackend for NoopNetworkReachabilityBackend {
    fn current_state(&self) -> NetworkState {
        NetworkState::default()
    }
}

/// Parses `/proc/net/route` and reports whether an up default route exists.
fn parse_proc_net_route_has_default_route(route: &str) -> bool {
    route.lines().skip(1).any(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        fields.get(1).is_some_and(|dest| *dest == "00000000")
            && fields
                .get(3)
                .and_then(|flags| u32::from_str_radix(flags, 16).ok())
                .is_some_and(|flags| flags & 1 != 0)
    })
}

/// Maps Android `NetworkCapabilities` capability flags to a [`NetworkState`].
///
/// A network is reported online when it has both `NET_CAPABILITY_INTERNET`
/// and `NET_CAPABILITY_VALIDATED`; connections without
/// `NET_CAPABILITY_NOT_METERED` are treated as metered.
#[must_use]
pub fn network_state_from_android_capabilities(
    has_internet: bool,
    has_validated: bool,
    not_metered: bool,
) -> NetworkState {
    NetworkState {
        status: if has_internet && has_validated {
            NetworkStatus::Online
        } else {
            NetworkStatus::Offline
        },
        is_metered: !not_metered,
    }
}

/// `kSCNetworkReachabilityFlagsReachable`.
pub const APPLE_REACHABILITY_FLAG_REACHABLE: u32 = 1 << 1;
/// `kSCNetworkReachabilityFlagsConnectionRequired`.
pub const APPLE_REACHABILITY_FLAG_CONNECTION_REQUIRED: u32 = 1 << 2;
/// `kSCNetworkReachabilityFlagsConnectionAutomatic` (same bit as
/// `kSCNetworkReachabilityFlagsConnectionOnTraffic`).
pub const APPLE_REACHABILITY_FLAG_CONNECTION_AUTOMATIC: u32 = 1 << 3;
/// `kSCNetworkReachabilityFlagsIsWWAN` (cellular on iOS).
pub const APPLE_REACHABILITY_FLAG_IS_WWAN: u32 = 1 << 18;

/// Maps Apple `SCNetworkReachability` flags to a [`NetworkState`].
#[must_use]
pub fn network_state_from_apple_reachability_flags(flags: u32) -> NetworkState {
    let reachable = flags & APPLE_REACHABILITY_FLAG_REACHABLE != 0;
    let connection_required = flags & APPLE_REACHABILITY_FLAG_CONNECTION_REQUIRED != 0;
    let connection_automatic = flags & APPLE_REACHABILITY_FLAG_CONNECTION_AUTOMATIC != 0;
    NetworkState {
        status: if reachable && (!connection_required || connection_automatic) {
            NetworkStatus::Online
        } else {
            NetworkStatus::Offline
        },
        is_metered: flags & APPLE_REACHABILITY_FLAG_IS_WWAN != 0,
    }
}

#[cfg(target_os = "android")]
fn android_current_state() -> NetworkState {
    use jni::objects::{JObject, JValue};
    use jni::{Env, JavaVM, jni_sig, jni_str};
    use std::mem::ManuallyDrop;

    const NET_CAPABILITY_NOT_METERED: i32 = 11;
    const NET_CAPABILITY_INTERNET: i32 = 12;
    const NET_CAPABILITY_VALIDATED: i32 = 16;

    let Some(app) = crate::platform::android::android_app() else {
        return NetworkState::default();
    };
    let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
    let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
    if vm_ptr.is_null() || act_ptr.is_null() {
        return NetworkState::default();
    }
    // SAFETY: the JVM pointer is owned by the live AndroidApp handle and remains valid for the call.
    let vm = unsafe { JavaVM::from_raw(vm_ptr) };
    struct JniErr;
    impl From<jni::errors::Error> for JniErr {
        fn from(_: jni::errors::Error) -> Self {
            Self
        }
    }
    let result = vm.attach_current_thread(|env: &mut Env<'_>| -> Result<NetworkState, JniErr> {
        let outcome = (|| -> Result<NetworkState, JniErr> {
            // SAFETY: the activity jobject pointer comes from the live AndroidApp handle.
            let activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
            let service_name = env.new_string("connectivity")?;
            let manager = env
                .call_method(
                    &*activity,
                    jni_str!("getSystemService"),
                    jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
                    &[JValue::Object(&service_name)],
                )?
                .l()?;
            if manager.is_null() {
                return Ok(NetworkState::default());
            }
            let network = env
                .call_method(
                    &manager,
                    jni_str!("getActiveNetwork"),
                    jni_sig!("()Landroid/net/Network;"),
                    &[],
                )?
                .l()?;
            if network.is_null() {
                return Ok(NetworkState {
                    status: NetworkStatus::Offline,
                    is_metered: false,
                });
            }
            let capabilities = env
                .call_method(
                    &manager,
                    jni_str!("getNetworkCapabilities"),
                    jni_sig!("(Landroid/net/Network;)Landroid/net/NetworkCapabilities;"),
                    &[JValue::Object(&network)],
                )?
                .l()?;
            if capabilities.is_null() {
                return Ok(NetworkState {
                    status: NetworkStatus::Offline,
                    is_metered: false,
                });
            }
            let mut has_capability = |capability: i32| -> Result<bool, jni::errors::Error> {
                Ok(env
                    .call_method(
                        &capabilities,
                        jni_str!("hasCapability"),
                        jni_sig!("(I)Z"),
                        &[JValue::Int(capability)],
                    )?
                    .z()?)
            };
            let has_internet = has_capability(NET_CAPABILITY_INTERNET)?;
            let has_validated = has_capability(NET_CAPABILITY_VALIDATED)?;
            let not_metered = has_capability(NET_CAPABILITY_NOT_METERED)?;
            Ok(network_state_from_android_capabilities(
                has_internet,
                has_validated,
                not_metered,
            ))
        })();
        if outcome.is_err() {
            // Leave no pending Java exception on the attached event-loop thread.
            let _ = crate::platform::clear_and_describe_exception(env);
        }
        outcome
    });
    result.unwrap_or_default()
}

#[cfg(target_os = "ios")]
fn ios_current_state() -> NetworkState {
    use core_foundation_sys::base::{CFAllocatorRef, CFRelease, CFTypeRef};

    #[repr(C)]
    struct SockAddrIn {
        sin_len: u8,
        sin_family: u8,
        sin_port: u16,
        sin_addr: [u8; 4],
        sin_zero: [u8; 8],
    }

    #[repr(C)]
    struct SCNetworkReachabilityRefOpaque {
        _private: [u8; 0],
    }
    type SCNetworkReachabilityRef = *const SCNetworkReachabilityRefOpaque;

    #[link(name = "SystemConfiguration", kind = "framework")]
    unsafe extern "C" {
        fn SCNetworkReachabilityCreateWithAddress(
            allocator: CFAllocatorRef,
            address: *const SockAddrIn,
        ) -> SCNetworkReachabilityRef;
        fn SCNetworkReachabilityGetFlags(target: SCNetworkReachabilityRef, flags: *mut u32) -> u8;
    }

    let address = SockAddrIn {
        sin_len: std::mem::size_of::<SockAddrIn>() as u8,
        sin_family: 2,
        sin_port: 0,
        sin_addr: [0; 4],
        sin_zero: [0; 8],
    };
    // SAFETY: `address` is a valid `sockaddr_in` for the lifetime of the call,
    // and the reachability ref is released before returning.
    unsafe {
        let reachability = SCNetworkReachabilityCreateWithAddress(std::ptr::null(), &address);
        if reachability.is_null() {
            return NetworkState::default();
        }
        let mut flags: u32 = 0;
        let ok = SCNetworkReachabilityGetFlags(reachability, &mut flags);
        CFRelease(reachability as CFTypeRef);
        if ok == 0 {
            NetworkState::default()
        } else {
            network_state_from_apple_reachability_flags(flags)
        }
    }
}

/// Native reachability backend.
///
/// - Linux: `/proc/net/route` default-route state.
/// - Android: `ConnectivityManager` / `NetworkCapabilities` via JNI.
/// - iOS: `SCNetworkReachability` flags (`IsWWAN` marks cellular as metered).
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeNetworkReachabilityBackend;

impl NetworkReachabilityBackend for NativeNetworkReachabilityBackend {
    fn current_state(&self) -> NetworkState {
        #[cfg(target_os = "linux")]
        {
            let route = std::fs::read_to_string("/proc/net/route").unwrap_or_default();
            NetworkState {
                status: if parse_proc_net_route_has_default_route(&route) {
                    NetworkStatus::Online
                } else {
                    NetworkStatus::Offline
                },
                is_metered: false,
            }
        }
        #[cfg(target_os = "android")]
        {
            android_current_state()
        }
        #[cfg(target_os = "ios")]
        {
            ios_current_state()
        }
        #[cfg(not(any(target_os = "linux", target_os = "android", target_os = "ios")))]
        {
            NetworkState::default()
        }
    }
}

/// Queries the current network state via `backend`.
#[must_use]
pub fn current_network_state_with(backend: &dyn NetworkReachabilityBackend) -> NetworkState {
    backend.current_state()
}

/// Queries the current network state from the default backend.
#[must_use]
pub fn current_network_state() -> NetworkState {
    #[cfg(any(target_os = "linux", target_os = "android", target_os = "ios"))]
    {
        current_network_state_with(&NativeNetworkReachabilityBackend)
    }
    #[cfg(not(any(target_os = "linux", target_os = "android", target_os = "ios")))]
    {
        current_network_state_with(&NoopNetworkReachabilityBackend)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FixedNet(NetworkState);
    impl NetworkReachabilityBackend for FixedNet {
        fn current_state(&self) -> NetworkState {
            self.0
        }
    }

    #[test]
    fn proc_route_parser_handles_short_and_hex_lines() {
        assert!(!parse_proc_net_route_has_default_route(""));
        assert!(!parse_proc_net_route_has_default_route(
            "Iface\tDestination\tGateway\tFlags\n"
        ));
        // Truncated data rows must not index past the parsed columns.
        assert!(!parse_proc_net_route_has_default_route(
            "Iface\tDestination\tGateway\tFlags\neth0\t00000000\t0102A8C0\n"
        ));
        assert!(parse_proc_net_route_has_default_route(
            "Iface\tDestination\tGateway\tFlags\n\
             eth0\t00000000\t0102A8C0\t0003\t0\t0\t0\t00000000\t0\t0\t0\n"
        ));
        assert!(!parse_proc_net_route_has_default_route(
            "Iface\tDestination\tGateway\tFlags\n\
             eth0\t00000000\t0102A8C0\t0002\t0\t0\t0\t00000000\t0\t0\t0\n"
        ));
    }

    #[test]
    fn reports_online_and_metered_state() {
        let native = current_network_state();
        assert!(native.status != NetworkStatus::Unknown || cfg!(not(target_os = "linux")));

        let cellular = NetworkState {
            status: NetworkStatus::Online,
            is_metered: true,
        };
        assert!(cellular.is_online());
        assert!(cellular.is_metered);
        assert!(!cellular.is_unmetered_online());

        let wifi = FixedNet(NetworkState {
            status: NetworkStatus::Online,
            is_metered: false,
        });
        assert!(current_network_state_with(&wifi).is_unmetered_online());
    }

    #[test]
    fn maps_android_network_capabilities() {
        let wifi = network_state_from_android_capabilities(true, true, true);
        assert_eq!(wifi.status, NetworkStatus::Online);
        assert!(!wifi.is_metered);
        assert!(wifi.is_unmetered_online());

        let cellular = network_state_from_android_capabilities(true, true, false);
        assert_eq!(cellular.status, NetworkStatus::Online);
        assert!(cellular.is_metered);

        let unvalidated = network_state_from_android_capabilities(true, false, true);
        assert_eq!(unvalidated.status, NetworkStatus::Offline);

        let no_internet = network_state_from_android_capabilities(false, true, true);
        assert_eq!(no_internet.status, NetworkStatus::Offline);
    }

    #[test]
    fn maps_apple_reachability_flags() {
        let offline = network_state_from_apple_reachability_flags(0);
        assert_eq!(offline.status, NetworkStatus::Offline);
        assert!(!offline.is_metered);

        let wifi = network_state_from_apple_reachability_flags(APPLE_REACHABILITY_FLAG_REACHABLE);
        assert_eq!(wifi.status, NetworkStatus::Online);
        assert!(!wifi.is_metered);

        let required = network_state_from_apple_reachability_flags(
            APPLE_REACHABILITY_FLAG_REACHABLE | APPLE_REACHABILITY_FLAG_CONNECTION_REQUIRED,
        );
        assert_eq!(required.status, NetworkStatus::Offline);

        let automatic = network_state_from_apple_reachability_flags(
            APPLE_REACHABILITY_FLAG_REACHABLE
                | APPLE_REACHABILITY_FLAG_CONNECTION_REQUIRED
                | APPLE_REACHABILITY_FLAG_CONNECTION_AUTOMATIC,
        );
        assert_eq!(automatic.status, NetworkStatus::Online);

        let cellular = network_state_from_apple_reachability_flags(
            APPLE_REACHABILITY_FLAG_REACHABLE | APPLE_REACHABILITY_FLAG_IS_WWAN,
        );
        assert_eq!(cellular.status, NetworkStatus::Online);
        assert!(cellular.is_metered);
    }
}
