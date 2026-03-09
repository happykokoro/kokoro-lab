// TODO(CIL): load_keypair() reads from filesystem. Move file I/O to app layer.
use anyhow::{Context, Result};
use solana_sdk::derivation_path::DerivationPath;
use solana_sdk::signer::keypair::{keypair_from_seed_and_derivation_path, Keypair};
use solana_sdk::signer::Signer;
use std::path::Path;
use tracing::info;

pub fn load_keypair(path: impl AsRef<Path>) -> Result<Keypair> {
    let path = path.as_ref();
    let data = std::fs::read_to_string(path)
        .with_context(|| format!("Failed to read keypair file: {}", path.display()))?;

    let bytes: Vec<u8> = serde_json::from_str(&data)
        .with_context(|| format!("Failed to parse keypair JSON: {}", path.display()))?;

    Keypair::try_from(bytes.as_slice()).map_err(|e| anyhow::anyhow!("Invalid keypair bytes: {}", e))
}

/// Derive a keypair from a 64-byte BIP39 seed using BIP44 path m/44'/501'/{index}'/0'
pub fn derive_keypair(seed: &[u8], keypair_index: u32) -> Result<Keypair> {
    anyhow::ensure!(
        seed.len() == 64,
        "Master seed must be 64 bytes, got {}",
        seed.len()
    );

    let path = DerivationPath::new_bip44(Some(keypair_index), Some(0));
    keypair_from_seed_and_derivation_path(seed, Some(path))
        .map_err(|e| anyhow::anyhow!("HD derivation failed for index {}: {}", keypair_index, e))
}

/// Resolve a keypair: use FLEET_MASTER_SEED env var for HD derivation, else load from file.
pub fn resolve_keypair(keypair_path: &str, keypair_index: u32) -> Result<Keypair> {
    if let Ok(seed_hex) = std::env::var("FLEET_MASTER_SEED") {
        let seed = hex::decode(&seed_hex).context("FLEET_MASTER_SEED is not valid hex")?;
        let kp = derive_keypair(&seed, keypair_index)?;
        info!(
            "HD-derived keypair for index {} -> {}",
            keypair_index,
            kp.pubkey()
        );
        Ok(kp)
    } else {
        info!("No FLEET_MASTER_SEED, loading keypair from file");
        load_keypair(keypair_path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use solana_sdk::signer::Signer;
    use std::io::Write;

    #[test]
    fn test_load_keypair_roundtrip() {
        let kp = Keypair::new();
        let bytes = kp.to_bytes();

        let mut tmp = tempfile::NamedTempFile::new().unwrap();
        write!(tmp, "{}", serde_json::to_string(&bytes.to_vec()).unwrap()).unwrap();

        let loaded = load_keypair(tmp.path()).unwrap();
        assert_eq!(loaded.pubkey(), kp.pubkey());
    }

    fn test_seed() -> Vec<u8> {
        let mut seed = vec![0u8; 64];
        for (i, byte) in seed.iter_mut().enumerate() {
            *byte = (i as u8).wrapping_mul(7).wrapping_add(42);
        }
        seed
    }

    #[test]
    fn test_derive_keypair_deterministic() {
        let seed = test_seed();
        let kp1 = derive_keypair(&seed, 0).unwrap();
        let kp2 = derive_keypair(&seed, 0).unwrap();
        assert_eq!(
            kp1.pubkey(),
            kp2.pubkey(),
            "same seed+index must produce same pubkey"
        );
    }

    #[test]
    fn test_derive_keypair_different_indices() {
        let seed = test_seed();
        let kp0 = derive_keypair(&seed, 0).unwrap();
        let kp1 = derive_keypair(&seed, 1).unwrap();
        let kp2 = derive_keypair(&seed, 2).unwrap();
        assert_ne!(kp0.pubkey(), kp1.pubkey());
        assert_ne!(kp1.pubkey(), kp2.pubkey());
        assert_ne!(kp0.pubkey(), kp2.pubkey());
    }

    #[test]
    fn test_derive_keypair_rejects_short_seed() {
        let short_seed = vec![0u8; 32];
        let result = derive_keypair(&short_seed, 0);
        assert!(result.is_err());
        assert!(
            result.unwrap_err().to_string().contains("64 bytes"),
            "error should mention expected seed length"
        );
    }

    #[test]
    fn test_resolve_keypair_file_fallback() {
        std::env::remove_var("FLEET_MASTER_SEED");

        let kp = Keypair::new();
        let bytes = kp.to_bytes();
        let mut tmp = tempfile::NamedTempFile::new().unwrap();
        write!(tmp, "{}", serde_json::to_string(&bytes.to_vec()).unwrap()).unwrap();

        let resolved = resolve_keypair(tmp.path().to_str().unwrap(), 5).unwrap();
        assert_eq!(
            resolved.pubkey(),
            kp.pubkey(),
            "should fall back to file-based loading"
        );
    }
}
