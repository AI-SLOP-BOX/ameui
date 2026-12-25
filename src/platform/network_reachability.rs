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
    pub fn is_online(self) -> bool {
        self.status == NetworkStatus::Online
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reports_online_and_metered_state() {
        assert!(!NetworkState::default().is_online());
        let cellular = NetworkState {
            status: NetworkStatus::Online,
            is_metered: true,
        };
        assert!(cellular.is_online());
        assert!(cellular.is_metered);
    }
}
