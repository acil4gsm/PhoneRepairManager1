# GitHub Actions runner strategy

The project uses GitHub-hosted standard runners for CI so builds and tests do not consume the developer's local CPU, memory, or disk resources.

## Workflow allocation

- `frontend-ci.yml`: GitHub-hosted Ubuntu runner for npm installation, unit tests, ESLint, and production frontend build.
- `rust-ci.yml`: GitHub-hosted Windows runner for Rust formatting, tests, and Clippy.
- `windows-desktop-build.yml`: GitHub-hosted Windows runner for the production frontend build and Windows x64 Tauri compilation.
- `desktop-build-preview.yml`: GitHub-hosted Windows and Ubuntu runners for preview installer/package builds on its configured triggers.

For a public repository, GitHub-hosted standard runners are available without consuming the account's included Actions minutes, subject to GitHub's current fair-use and concurrency policies. Private-repository usage remains subject to the plan's included minutes and limits.

## Security boundary

- Do not expose a self-hosted runner to public repositories or untrusted pull-request workflows.
- The current CI workflows do not require a self-hosted runner.
- If a self-hosted runner was previously registered for this repository, it can remain offline or be removed from **Settings → Actions → Runners** after confirming no active jobs depend on it.
- Never store production credentials, signing keys, database files, recovery codes, or customer data on a CI runner.
- Do not paste runner registration tokens into chat, source files, logs, or commits.
- Keep Windows Defender, Smart App Control, and normal Windows security protections enabled.

## Release verification

CI compilation is not a substitute for testing the installer and application on supported Windows 10 and Windows 11 (64-bit) systems. Record the exact commit, runner image, build result, installer hash, and manual compatibility test evidence before release.
