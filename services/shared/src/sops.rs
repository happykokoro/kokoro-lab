use anyhow::Result;

/// Check if a file appears to be SOPS-encrypted by looking for the "sops"
/// metadata key that SOPS injects into encrypted files (TOML, JSON, YAML).
fn looks_encrypted(contents: &str) -> bool {
    // SOPS adds a [sops] section in TOML, or a "sops" key in JSON/YAML
    contents.contains("[sops]")
        || contents.contains("\"sops\"")
        || contents.contains("'sops'")
        || contents.contains("sops:")
}

/// Decrypt a strategy file if SOPS_AGE_KEY is set and file is encrypted,
/// otherwise read plaintext.
///
/// If `SOPS_AGE_KEY` env var is set, first reads the file to check if it
/// looks encrypted. If not encrypted, returns the plaintext directly.
/// Falls back to plain `tokio::fs::read_to_string` if the env var is absent.
pub async fn decrypt_strategy_if_needed(path: &str) -> Result<String> {
    if std::env::var("SOPS_AGE_KEY").is_ok() {
        // Read file first to check if it's actually encrypted
        let raw = tokio::fs::read_to_string(path).await?;
        if !looks_encrypted(&raw) {
            return Ok(raw);
        }

        let output = tokio::process::Command::new("sops")
            .arg("--decrypt")
            .arg(path)
            .output()
            .await
            .map_err(|e| anyhow::anyhow!("failed to run sops: {e}"))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            anyhow::bail!("sops decryption failed for {path}: {stderr}");
        }

        Ok(String::from_utf8(output.stdout)
            .map_err(|e| anyhow::anyhow!("sops output is not valid UTF-8: {e}"))?)
    } else {
        Ok(tokio::fs::read_to_string(path).await?)
    }
}
