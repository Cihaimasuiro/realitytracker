# Security Policy

## Supported Versions

Security fixes are provided for the latest release on the active `rewrite-rust` branch:

| Version | Supported |
| --- | --- |
| `2.x` (Rust rewrite) | Yes |
| `< 2.0` (legacy JS mirror on `master`) | No |

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities (such as binary `.PRdemo` parser crashes/memory-exhaustion bugs, path traversal in map loading, or Android intent/JNI issues).

Instead, report vulnerabilities privately via **GitHub Security Advisories**:

1. Go to the **Security** tab of `Cihaimasuiro/realitytracker`.
2. Select **Advisories** → **Report a vulnerability**.
3. Include a minimal reproduction (for parser bugs, an anonymized/minimized `.PRdemo` sample or hex snippet), affected platform/version, and impact summary.

We aim to acknowledge reports within 72 hours and coordinate a fix before public disclosure.
