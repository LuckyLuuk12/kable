use std::sync::Arc;

use dashmap::DashMap;
use once_cell::sync::Lazy;
use tokio::sync::Mutex;

static LOCKS: Lazy<DashMap<String, Arc<Mutex<()>>>> = Lazy::new(DashMap::new);

/// Unused locks are removed once there are more than this.
const MAX_IDLE_LOCKS: usize = 1_000;

pub fn get_lock(key: &str) -> Arc<Mutex<()>> {
    if LOCKS.len() > MAX_IDLE_LOCKS {
        // Others can only get hold of a lock through this map, so one without other owners is not in use.
        LOCKS.retain(|_, lock| Arc::strong_count(lock) > 1);
    }

    LOCKS.entry(key.to_string()).or_insert_with(|| Arc::new(Mutex::new(()))).clone()
}
