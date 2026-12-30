//! Network connectivity / offline reachability contract (`NWPathMonitor` / `ConnectivityManager`) (#860).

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

/// Native Linux reachability backend using `/proc/net/route` default-route state.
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
        #[cfg(not(target_os = "linux"))]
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
    #[cfg(target_os = "linux")]
    {
        current_network_state_with(&NativeNetworkReachabilityBackend)
    }
    #[cfg(not(target_os = "linux"))]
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
}
