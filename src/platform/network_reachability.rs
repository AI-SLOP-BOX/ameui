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


/// Native Linux reachability backend using `/proc/net/route` default-route state.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeNetworkReachabilityBackend;

impl NetworkReachabilityBackend for NativeNetworkReachabilityBackend {
    fn current_state(&self) -> NetworkState {
        #[cfg(target_os = "linux")]
        {
            let route = std::fs::read_to_string("/proc/net/route").unwrap_or_default();
            let online = route.lines().skip(1).any(|line| {
                let fields: Vec<&str> = line.split_whitespace().collect();
                fields.len() > 3
                    && fields[1] == "00000000"
                    && fields[7].parse::<u32>().is_ok_and(|flags| flags & 1 != 0)
            });
            NetworkState {
                status: if online {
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
