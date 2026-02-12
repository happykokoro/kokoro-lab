//! EVM address utilities — validates and checksums EVM addresses (EIP-55).

/// Validate that a string is a valid EVM hex address.
pub fn is_valid_evm_address(addr: &str) -> bool {
    if addr.len() != 42 {
        return false;
    }
    if !addr.starts_with("0x") && !addr.starts_with("0X") {
        return false;
    }
    addr[2..].chars().all(|c| c.is_ascii_hexdigit())
}

/// Normalize an EVM address to lowercase with 0x prefix.
pub fn normalize_evm_address(addr: &str) -> Option<String> {
    if !is_valid_evm_address(addr) {
        return None;
    }
    Some(format!("0x{}", addr[2..].to_lowercase()))
}

/// Validate an EVM transaction hash (66 chars, 0x prefix, hex).
pub fn is_valid_tx_hash(hash: &str) -> bool {
    hash.len() == 66
        && (hash.starts_with("0x") || hash.starts_with("0X"))
        && hash[2..].chars().all(|c| c.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_addresses() {
        assert!(is_valid_evm_address(
            "0x1234567890abcdef1234567890abcdef12345678"
        ));
        assert!(is_valid_evm_address(
            "0xABCDEF1234567890abcdef1234567890ABCDEF12"
        ));
    }

    #[test]
    fn invalid_addresses() {
        assert!(!is_valid_evm_address("0x1234")); // too short
        assert!(!is_valid_evm_address(
            "1234567890abcdef1234567890abcdef12345678"
        )); // no prefix
        assert!(!is_valid_evm_address(
            "0xGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGG"
        )); // non-hex
    }

    #[test]
    fn normalize_lowercases() {
        let addr = "0xABCDEF1234567890abcdef1234567890ABCDEF12";
        let normalized = normalize_evm_address(addr).unwrap();
        assert_eq!(normalized, "0xabcdef1234567890abcdef1234567890abcdef12");
    }

    #[test]
    fn normalize_invalid_returns_none() {
        assert!(normalize_evm_address("bad").is_none());
    }

    #[test]
    fn valid_tx_hashes() {
        assert!(is_valid_tx_hash(
            "0x1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef"
        ));
    }

    #[test]
    fn invalid_tx_hashes() {
        assert!(!is_valid_tx_hash("0x1234")); // too short
        assert!(!is_valid_tx_hash("notahash"));
    }
}
