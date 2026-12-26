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

/// Queries the current network state via `backend`.
#[must_use]
pub fn current_network_state_with(backend: &dyn NetworkReachabilityBackend) -> NetworkState {
    backend.current_state()
}

/// Queries the current network state from the default backend.
#[must_use]
pub fn current_network_state() -> NetworkState {
    current_network_state_with(&NoopNetworkReachabilityBackend)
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
        assert!(!current_network_state().is_online());
        assert!(!current_network_state().is_offline());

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
