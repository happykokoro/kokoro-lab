use super::config::{ChannelConfig, ChannelSettings};
use anyhow::{anyhow, Result};

/// Send a message through a configured channel.
pub async fn send(channel: &ChannelConfig, title: &str, body: &str) -> Result<()> {
    match &channel.settings {
        ChannelSettings::Telegram { bot_token, chat_id } => {
            send_telegram(bot_token, chat_id, title, body).await
        }
        ChannelSettings::Discord { webhook_url } => send_discord(webhook_url, title, body).await,
        ChannelSettings::Slack { webhook_url } => send_slack(webhook_url, title, body).await,
        ChannelSettings::Webhook { url, headers } => send_webhook(url, headers, title, body).await,
    }
}

// ─── Telegram ──────────────────────────────────────────────

async fn send_telegram(bot_token: &str, chat_id: &str, title: &str, body: &str) -> Result<()> {
    let text = format!("*{}*\n{}", escape_markdown(title), escape_markdown(body));
    let url = format!("https://api.telegram.org/bot{}/sendMessage", bot_token);

    let client = reqwest::Client::new();
    let resp = client
        .post(&url)
        .json(&serde_json::json!({
            "chat_id": chat_id,
            "text": text,
            "parse_mode": "MarkdownV2",
            "disable_web_page_preview": true,
        }))
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(anyhow!("Telegram API error {}: {}", status, body));
    }
    Ok(())
}

fn escape_markdown(text: &str) -> String {
    let special = [
        '_', '*', '[', ']', '(', ')', '~', '`', '>', '#', '+', '-', '=', '|', '{', '}', '.', '!',
    ];
    let mut result = String::with_capacity(text.len());
    for c in text.chars() {
        if special.contains(&c) {
            result.push('\\');
        }
        result.push(c);
    }
    result
}

// ─── Discord ───────────────────────────────────────────────

async fn send_discord(webhook_url: &str, title: &str, body: &str) -> Result<()> {
    let client = reqwest::Client::new();
    let resp = client
        .post(webhook_url)
        .json(&serde_json::json!({
            "embeds": [{
                "title": title,
                "description": body,
                "color": 0x6366f1, // indigo-500
                "footer": {
                    "text": "Kokoro Alpha Lab"
                }
            }]
        }))
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(anyhow!("Discord webhook error {}: {}", status, body));
    }
    Ok(())
}

// ─── Slack ─────────────────────────────────────────────────

pub async fn send_slack(webhook_url: &str, title: &str, body: &str) -> Result<()> {
    let text = format!("*{}*\n{}", title, body);
    let client = reqwest::Client::new();
    let resp = client
        .post(webhook_url)
        .json(&serde_json::json!({ "text": text }))
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(anyhow!("Slack webhook error {}: {}", status, body));
    }
    Ok(())
}

// ─── Generic Webhook ───────────────────────────────────────

async fn send_webhook(
    url: &str,
    headers: &std::collections::HashMap<String, String>,
    title: &str,
    body: &str,
) -> Result<()> {
    let client = reqwest::Client::new();
    let mut req = client
        .post(url)
        .json(&serde_json::json!({
            "title": title,
            "body": body,
            "source": "kokoro-lab",
            "timestamp": chrono::Utc::now().to_rfc3339(),
        }))
        .timeout(std::time::Duration::from_secs(10));

    for (key, value) in headers {
        req = req.header(key.as_str(), value.as_str());
    }

    let resp = req.send().await?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(anyhow!("Webhook error {}: {}", status, body));
    }
    Ok(())
}
