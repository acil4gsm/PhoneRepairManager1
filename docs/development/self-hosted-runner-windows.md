# Windows self-hosted GitHub Actions runner

This repository uses a repository-scoped Windows x64 self-hosted runner for trusted branch pushes and manual workflow dispatches.

## Security boundary

- Register the runner for this repository only: `acil4gsm/PhoneRepairManager1`.
- Keep the repository private.
- Do not expose this runner to public repositories or untrusted pull-request workflows.
- Rust CI and the Windows desktop build intentionally do not use the self-hosted runner for `pull_request` events. Pushes to authorized branches and manual dispatches are the supported triggers.
- Do not store production credentials, signing keys, database files, recovery codes, or customer data on the runner account.
- Prefer a dedicated Windows 11 machine or VM. If sharing the development PC, use a separate standard local Windows account with access only to the runner directory and disposable build workspace. Do not run builds as an administrator.
- Keep Windows Defender, Smart App Control, and normal Windows security protections enabled.
- Never paste the runner registration token into chat, source files, logs, or a commit. The token is short-lived and must be entered only in the local runner configuration prompt.

## Register the runner

1. Open the repository on GitHub.
2. Go to **Settings → Actions → Runners → New self-hosted runner**.
3. Select **Windows** and **x64**.
4. On the Windows machine, create and use a dedicated runner directory such as `C:\actions-runner`.
5. Follow the current download and extraction commands shown by GitHub. Do not reuse an old runner package or token.
6. In the configuration step, add the custom label `prm-windows` while retaining the default labels `self-hosted`, `windows`, and `x64`. Use the repository URL and the temporary token shown by GitHub locally.
7. Configure the runner under the dedicated non-administrator account. Install it as a Windows service only if the service identity and directory permissions are correctly restricted; otherwise run it interactively while logged into that account.
8. Start the runner and confirm GitHub shows it as **Idle** and online.

GitHub's registration token expires after one hour. Generate a fresh token from the repository runner setup page if it expires.

## Workflows

The following jobs require all four labels:

- `rust-ci.yml`: Rust formatting, tests, and Clippy.
- `windows-desktop-build.yml`: frontend production build and Windows x64 Rust compilation.

The separate frontend CI workflow remains on GitHub-hosted Ubuntu.

## First-run verification

After the runner is online, push a trusted commit to `feature/mvp-windows-foundation` or manually dispatch the Rust CI and Windows Desktop Build workflows from that branch. Confirm both jobs execute on the expected runner and finish successfully. A queued job means no online runner currently matches all required labels.
