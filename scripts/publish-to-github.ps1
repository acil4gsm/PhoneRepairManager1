[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$RepoRoot = Split-Path -Parent $PSScriptRoot
$ExpectedRemote = 'https://github.com/acil4gsm/PhoneRepairManager1.git'

if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
    throw 'Git is not installed or is not available in PATH.'
}

Push-Location $RepoRoot
try {
    if (-not (Test-Path -LiteralPath '.git')) {
        git init
        git branch -M main
    }

    $branch = (git branch --show-current).Trim()
    if ($branch -ne 'main') {
        throw "Expected branch 'main', found '$branch'. Stop and inspect the local repository before publishing."
    }

    $remoteOutput = git remote get-url origin 2>$null
    if ($LASTEXITCODE -ne 0) {
        git remote add origin $ExpectedRemote
    }
    else {
        $remote = ($remoteOutput | Select-Object -First 1).Trim()
        if ($remote -ne $ExpectedRemote) {
            throw "The existing origin is '$remote', not the approved repository. No push was attempted."
        }
    }

    # Never overwrite or force-update a remote branch that already has history.
    $remoteMain = git ls-remote --heads origin refs/heads/main
    if ($LASTEXITCODE -ne 0) {
        throw 'Could not inspect the remote main branch. Check network access and GitHub authentication.'
    }
    if ($remoteMain) {
        throw 'The remote main branch is no longer empty. This script will not overwrite it; fetch and reconcile first.'
    }

    git add --all
    if ($LASTEXITCODE -ne 0) { throw 'git add failed.' }

    git diff --cached --check
    if ($LASTEXITCODE -ne 0) { throw 'Whitespace validation failed; no commit or push was made.' }

    $staged = git diff --cached --name-only
    if (-not $staged) { throw 'There are no staged source files to publish.' }

    Write-Host "Files staged for the first commit: $($staged.Count)" -ForegroundColor Cyan
    git status --short

    git config user.name *> $null
    if ($LASTEXITCODE -ne 0) {
        throw "Configure your Git author first: git config --global user.name 'Your Name'"
    }
    git config user.email *> $null
    if ($LASTEXITCODE -ne 0) {
        throw "Configure your Git email first: git config --global user.email 'you@example.com'"
    }

    git commit -m 'chore: initialize Phone Repair Manager source'
    if ($LASTEXITCODE -ne 0) { throw 'git commit failed.' }

    git push --set-upstream origin main
    if ($LASTEXITCODE -ne 0) { throw 'Push failed. No force-push was attempted; inspect GitHub authentication and remote state.' }

    Write-Host 'Initial source commit pushed successfully to the approved private repository.' -ForegroundColor Green
}
finally {
    Pop-Location
}
