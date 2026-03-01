use dashmap::DashMap;
use serde::Serialize;
use std::any::Any;
use std::sync::Arc;

/// Observable shared state store.
///
/// Components write their state here; the dashboard and backtest engine read it.
/// Thread-safe via DashMap. Values are type-erased with `Any`.
pub struct Blackboard {
    store: DashMap<String, Box<dyn Any + Send + Sync>>,
}

impl Blackboard {
    pub fn new() -> Self {
        Self {
            store: DashMap::new(),
        }
    }

    /// Insert or update a typed value.
    pub fn set<T: Any + Send + Sync>(&self, key: &str, value: T) {
        self.store.insert(key.to_string(), Box::new(value));
    }

    /// Read a typed value by key. Returns None if missing or wrong type.
    pub fn get<T: Any + Send + Sync + Clone>(&self, key: &str) -> Option<T> {
        self.store
            .get(key)
            .and_then(|v| v.value().downcast_ref::<T>().cloned())
    }

    /// Check if a key exists.
    pub fn contains(&self, key: &str) -> bool {
        self.store.contains_key(key)
    }

    /// Remove a key. Returns true if it existed.
    pub fn remove(&self, key: &str) -> bool {
        self.store.remove(key).is_some()
    }

    /// List all keys (snapshot).
    pub fn keys(&self) -> Vec<String> {
        self.store.iter().map(|e| e.key().clone()).collect()
    }

    /// Serialize a value to JSON if it implements Serialize.
    /// Useful for dashboard API endpoints.
    pub fn get_json<T: Any + Send + Sync + Clone + Serialize>(
        &self,
        key: &str,
    ) -> Option<serde_json::Value> {
        let val = self.get::<T>(key)?;
        serde_json::to_value(val).ok()
    }
}

impl Default for Blackboard {
    fn default() -> Self {
        Self::new()
    }
}

/// Convenience wrapper for shared ownership.
pub type SharedBlackboard = Arc<Blackboard>;

pub fn new_shared_blackboard() -> SharedBlackboard {
    Arc::new(Blackboard::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_set_and_get_string() {
        let bb = Blackboard::new();
        bb.set("key1", "hello".to_string());
        assert_eq!(bb.get::<String>("key1"), Some("hello".to_string()));
    }

    #[test]
    fn test_remove() {
        let bb = Blackboard::new();
        bb.set("key1", 1u32);
        assert!(bb.contains("key1"));
        assert!(bb.remove("key1"));
        assert!(!bb.contains("key1"));
        assert!(!bb.remove("key1"));
    }

    #[test]
    fn test_overwrite() {
        let bb = Blackboard::new();
        bb.set("key1", 1u32);
        bb.set("key1", 2u32);
        assert_eq!(bb.get::<u32>("key1"), Some(2));
    }

    #[test]
    fn test_keys() {
        let bb = Blackboard::new();
        bb.set("a", 1u32);
        bb.set("b", 2u32);
        let mut keys = bb.keys();
        keys.sort();
        assert_eq!(keys, vec!["a", "b"]);
    }

    #[test]
    fn test_shared_blackboard() {
        let bb = new_shared_blackboard();
        bb.set("x", 99u64);
        let bb2 = bb.clone();
        assert_eq!(bb2.get::<u64>("x"), Some(99));
    }

    #[test]
    fn test_get_json() {
        let bb = Blackboard::new();
        bb.set("count", 42u64);
        let json = bb.get_json::<u64>("count").unwrap();
        assert_eq!(json, serde_json::json!(42));
    }
}
