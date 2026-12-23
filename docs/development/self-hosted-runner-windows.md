# GitHub Actions runner strategy

Normal build and test workflows use GitHub-hosted standard runners so they do not consume the developer's local CPU, memory, or disk resources.

## Workflow allocation

- `frontend-ci.yml`: GitHub-hosted Ubuntu runner for npm installation, unit tests, ESLint, and production frontend build.
- `rust-ci.yml`: GitHub-hosted Windows runner for Rust formatting, tests, and Clippy.
- `windows-desktop-build.yml`: GitHub-hosted Windows runner for the production frontend build and Windows x64 Tauri compilation.
- `desktop-build-preview.yml`: GitHub-hosted Windows runner for the Windows NSIS preview installer.
- `pre-publication-secret-audit.yml`: a manual, one-off full-history scan that uses the repository-scoped Windows self-hosted runner. It is not triggered by pull requests or untrusted contributions.

For a public repository, GitHub-hosted standard runners are available without consuming the account's included Actions minutes, subject to GitHub's current fair-use and concurrency policies. Private-repository usage remains subject to the plan's included minutes and limits.

## Security boundary

- Never expose the self-hosted runner to public repositories or untrusted pull-request workflows.
- The self-hosted runner is reserved for the manually initiated pre-publication scan; normal builds and tests must remain on GitHub-hosted runners.
- Keep the runner offline when the pre-publication scan is not being performed. After the scan is complete, remove it from **Settings → Actions → Runners** if it is no longer needed.
- Never store production credentials, signing keys, database files, recovery codes, or customer data on a CI runner.
- Do not paste runner registration tokens into chat, source files, logs, or commits.
- Keep Windows Defender, Smart App Control, and normal Windows security protections enabled.

## Release verification

CI compilation is not a substitute for testing the installer and application on supported Windows 10 and Windows 11 (64-bit) systems. Record the exact commit, runner image, build result, installer hash, and manual compatibility test evidence before release.
