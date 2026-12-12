use crate::config::Config;
use crate::pairing::PairingSession;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const SHARE_ACCESS_TTL: Duration = Duration::from_secs(15 * 60);

pub struct DaemonState {
    pub config: Mutex<Config>,
    pub pairing: Mutex<Option<PairingSession>>,
    pub wifi_busy: Arc<AtomicBool>,
    pub started_at: Instant,
    pub config_path: PathBuf,
    share_access: Mutex<Option<Instant>>,
}

pub type SharedState = Arc<DaemonState>;

impl DaemonState {
    pub fn with_path(config: Config, config_path: PathBuf) -> SharedState {
        Arc::new(Self {
            config: Mutex::new(config),
            pairing: Mutex::new(None),
            wifi_busy: Arc::new(AtomicBool::new(false)),
            started_at: Instant::now(),
            config_path,
            share_access: Mutex::new(None),
        })
    }

    pub fn approve_share_access(&self) -> Duration {
        self.approve_share_access_for(SHARE_ACCESS_TTL)
    }

    pub fn approve_share_access_for(&self, ttl: Duration) -> Duration {
        let mut share_access = self
            .share_access
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        *share_access = Some(Instant::now() + ttl);
        ttl
    }

    pub fn share_access_remaining(&self) -> Option<Duration> {
        let mut share_access = self
            .share_access
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let now = Instant::now();
        match *share_access {
            Some(expires_at) if expires_at > now => Some(expires_at - now),
            Some(_) => {
                *share_access = None;
                None
            }
            None => None,
        }
    }

    pub fn clear_share_access(&self) {
        let mut share_access = self
            .share_access
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        *share_access = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_state() -> SharedState {
        DaemonState::with_path(Config::default(), PathBuf::from("config.json"))
    }

    #[test]
    fn share_access_can_be_granted_and_expires() {
        let state = test_state();
        assert!(state.share_access_remaining().is_none());

        state.approve_share_access_for(Duration::from_secs(5));
        let remaining = state.share_access_remaining().unwrap();
        assert!(remaining <= Duration::from_secs(5));
        assert!(remaining > Duration::ZERO);

        state.clear_share_access();
        assert!(state.share_access_remaining().is_none());
    }

    #[test]
    fn expired_share_access_is_cleared() {
        let state = test_state();
        state.approve_share_access_for(Duration::ZERO);
        assert!(state.share_access_remaining().is_none());
    }
}
