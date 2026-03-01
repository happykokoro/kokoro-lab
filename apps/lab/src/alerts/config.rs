use serde::{Deserialize, Serialize};
use std::path::Path;
use tokio::sync::RwLock;

const CONFIG_PATH: &str = "data/alert-config.json";

// ══════════════════════════════════════════════════════════════════
//  Alert Configuration
// ══════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AlertConfig {
    pub channels: Vec<ChannelConfig>,
    pub preferences: AlertPreferences,
    #[serde(default)]
    pub history: Vec<AlertHistoryEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelConfig {
    pub id: String,
    pub channel_type: ChannelType,
    pub name: String,
    pub enabled: bool,
    #[serde(flatten)]
    pub settings: ChannelSettings,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ChannelType {
    Telegram,
    Discord,
    Webhook,
    Slack,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ChannelSettings {
    Telegram {
        bot_token: String,
        chat_id: String,
    },
    Discord {
        webhook_url: String,
    },
    Slack {
        webhook_url: String,
    },
    Webhook {
        url: String,
        #[serde(default)]
        headers: std::collections::HashMap<String, String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlertPreferences {
    /// Notify on new trading signals above this confidence threshold
    #[serde(default = "default_signal_threshold")]
    pub signal_threshold: f64,
    /// Notify on position opened/closed
    #[serde(default = "default_true")]
    pub position_alerts: bool,
    /// Notify on risk rejections
    #[serde(default)]
    pub risk_alerts: bool,
    /// Notify on system errors
    #[serde(default = "default_true")]
    pub system_alerts: bool,
    /// Max alerts per minute (rate limiting)
    #[serde(default = "default_rate_limit")]
    pub max_per_minute: u32,
}

impl Default for AlertPreferences {
    fn default() -> Self {
        Self {
            signal_threshold: 0.7,
            position_alerts: true,
            risk_alerts: false,
            system_alerts: true,
            max_per_minute: 10,
        }
    }
}

fn default_signal_threshold() -> f64 {
    0.7
}
fn default_true() -> bool {
    true
}
fn default_rate_limit() -> u32 {
    10
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlertHistoryEntry {
    pub timestamp: i64,
    pub channel_id: String,
    pub alert_type: String,
    pub message: String,
    pub success: bool,
    pub error: Option<String>,
}

// ══════════════════════════════════════════════════════════════════
//  Persistent Store
// ══════════════════════════════════════════════════════════════════

pub struct AlertConfigStore {
    inner: RwLock<AlertConfig>,
}

impl AlertConfigStore {
    pub async fn load() -> Self {
        let config = match tokio::fs::read_to_string(CONFIG_PATH).await {
            Ok(contents) => serde_json::from_str(&contents).unwrap_or_default(),
            Err(_) => AlertConfig::default(),
        };
        Self {
            inner: RwLock::new(config),
        }
    }

    pub async fn get(&self) -> AlertConfig {
        self.inner.read().await.clone()
    }

    pub async fn get_channels(&self) -> Vec<ChannelConfig> {
        self.inner.read().await.channels.clone()
    }

    pub async fn get_preferences(&self) -> AlertPreferences {
        self.inner.read().await.preferences.clone()
    }

    pub async fn get_history(&self, limit: usize) -> Vec<AlertHistoryEntry> {
        let config = self.inner.read().await;
        config.history.iter().rev().take(limit).cloned().collect()
    }

    pub async fn upsert_channel(&self, channel: ChannelConfig) {
        let mut config = self.inner.write().await;
        if let Some(existing) = config.channels.iter_mut().find(|c| c.id == channel.id) {
            *existing = channel;
        } else {
            config.channels.push(channel);
        }
        drop(config);
        self.persist().await;
    }

    pub async fn remove_channel(&self, id: &str) -> bool {
        let mut config = self.inner.write().await;
        let before = config.channels.len();
        config.channels.retain(|c| c.id != id);
        let removed = config.channels.len() < before;
        drop(config);
        if removed {
            self.persist().await;
        }
        removed
    }

    pub async fn update_preferences(&self, prefs: AlertPreferences) {
        let mut config = self.inner.write().await;
        config.preferences = prefs;
        drop(config);
        self.persist().await;
    }

    pub async fn push_history(&self, entry: AlertHistoryEntry) {
        let mut config = self.inner.write().await;
        config.history.push(entry);
        // Keep last 500 entries
        if config.history.len() > 500 {
            let drain = config.history.len() - 500;
            config.history.drain(..drain);
        }
        drop(config);
        self.persist().await;
    }

    async fn persist(&self) {
        let config = self.inner.read().await;
        if let Some(parent) = Path::new(CONFIG_PATH).parent() {
            tokio::fs::create_dir_all(parent).await.ok();
        }
        if let Ok(json) = serde_json::to_string_pretty(&*config) {
            tokio::fs::write(CONFIG_PATH, json).await.ok();
        }
    }
}
