# Production Strategy Vault

Strategy TOML files in this directory are encrypted with [SOPS](https://github.com/getsops/sops) using an age key.

## Prerequisites

```bash
# Install sops
brew install sops

# Install age
brew install age
```

## Setup

1. Generate an age key pair (one-time):

   ```bash
   age-keygen -o ~/.config/sops/age/keys.txt
   ```

2. Copy the public key from the output (starts with `age1...`) and set it in `.sops.yaml` at the repo root.

3. Set the private key for decryption:
   ```bash
   export SOPS_AGE_KEY_FILE=~/.config/sops/age/keys.txt
   # or export the key directly:
   export SOPS_AGE_KEY="AGE-SECRET-KEY-..."
   ```

## Encrypting a strategy file

```bash
sops --encrypt strategies/production/my-strategy.toml > strategies/production/my-strategy.enc.toml
```

Or encrypt in-place:

```bash
sops --encrypt --in-place strategies/production/my-strategy.toml
```

## Decrypting

```bash
sops --decrypt strategies/production/my-strategy.toml
```

The lab and engine automatically decrypt on load when `SOPS_AGE_KEY` is set.

## Security notes

- Never commit plaintext strategy files to this directory.
- The `.gitignore` should exclude `*.toml` in this directory except `.toml.example` files.
- Rotate the age key if it is ever exposed.
