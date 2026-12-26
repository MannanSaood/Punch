# Builds Punch from this copy of the source code and installs it for you only.
# Run with: powershell -ExecutionPolicy Bypass -File install.ps1
# Plain ASCII on purpose: Windows PowerShell 5.1 misreads other characters.
$ErrorActionPreference = 'Stop'

function Invoke-Step($Folder, $Program, $Arguments) {
    Push-Location (Join-Path $PSScriptRoot $Folder)
    try {
        & $Program @Arguments
        if ($LASTEXITCODE -ne 0) { throw "$Program $Arguments failed" }
    } finally {
        Pop-Location
    }
}

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Write-Host 'Punch is built with Rust, which was not found.' -ForegroundColor Yellow
    Write-Host 'Install it from https://rustup.rs, open a new terminal and run this again.'
    exit 1
}

if (Get-Command npm.cmd -ErrorAction SilentlyContinue) {
    Write-Host 'Building the dashboard...'
    Invoke-Step 'dashboard' 'npm.cmd' @('ci', '--no-audit', '--no-fund')
    Invoke-Step 'dashboard' 'npm.cmd' @('run', 'build')
} else {
    Write-Host "Node.js was not found, so 'punch dashboard' will not work. The rest will." -ForegroundColor Yellow
}

Write-Host 'Building Punch. The first time takes several minutes...'
# From inside core, so that rustup uses the Rust version Punch is tested with.
Invoke-Step 'core' 'cargo' @('install', '--locked', '--path', 'punch-cli')

Write-Host ''
Write-Host 'Punch is installed. Try it:' -ForegroundColor Green
Write-Host '  punch send <file>      get a code for a file'
Write-Host '  punch receive <code>   type the code on the other device'
