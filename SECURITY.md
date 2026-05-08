# Security Policy

## Reporting a vulnerability

If you believe you have found a security vulnerability in Kokoro Lab,
please report it privately. **Do not open a public issue or pull request.**

Email: `security@${PUBLIC_DOMAIN}`

(The placeholder above is intentional. The deployer of this repository
substitutes their own contact address before publishing the repo.)

When reporting, please include:

- A description of the vulnerability and the affected component
  (crate, app, service, or script).
- Steps to reproduce, including any minimum proof-of-concept code or
  inputs.
- The version (commit hash or release tag) you tested against.
- Your assessment of impact and severity.
- Whether you would like to be credited in the public advisory.

We will acknowledge your report within **5 business days** and aim to
provide an initial assessment within **15 business days**.

## Coordinated disclosure timeline

We follow a 90-day coordinated-disclosure model:

| Phase              | Target                              |
|--------------------|-------------------------------------|
| Acknowledgement    | within 5 business days              |
| Initial assessment | within 15 business days             |
| Fix or mitigation  | within 90 days of report            |
| Public advisory    | after fix is shipped, or at 90 days |

If a fix is not feasible within 90 days, we will coordinate an extension
with the reporter before public disclosure.

## Supported versions

Only the latest minor release line receives security updates. Older
release lines are not maintained.

| Version | Status        |
|---------|---------------|
| 1.0.x   | supported     |
| < 1.0   | not supported |

## Scope

In scope:

- All Rust crates, applications, and services in this repository.
- The `lab-py/` Python workbench.
- Docker manifests and deployment templates in `docker/` and `deploy/`.
- Build, CI, and release tooling.

Out of scope:

- External services referenced by the framework
  (wallet-monitor, pricing-service, third-party LLM APIs, exchange
  adapters' upstream services).
- Operator-specific configuration provided at deploy time.

## Hardening

When operating Kokoro Lab in any networked context, we recommend:

- Enabling TLS termination at the edge.
- Restricting access to the Lab and Engine HTTP/WS endpoints behind
  authentication and a private network.
- Rotating any LLM API keys and exchange API keys at least every 90
  days.
- Pinning Rust toolchain and dependency versions and enabling
  `cargo deny` in CI.

This policy may be updated without notice. Refer to the repository's
HEAD copy for the current version.
