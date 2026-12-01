$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

Write-Host "KI BILDSTUDIO - BUILD-VORAUSSETZUNGEN" -ForegroundColor Cyan
Write-Host "Projekt: $PSScriptRoot`n"

$missing = $false
$rustc = Get-Command rustc -ErrorAction SilentlyContinue
$cargo = Get-Command cargo -ErrorAction SilentlyContinue
$rustup = Get-Command rustup -ErrorAction SilentlyContinue

if ($rustc) {
    & rustc --version
} else {
    Write-Host "FEHLT: rustc" -ForegroundColor Red
    $missing = $true
}

if ($cargo) {
    & cargo --version
} else {
    Write-Host "FEHLT: cargo" -ForegroundColor Red
    $missing = $true
}

if ($rustup) {
    Write-Host "`nRust-Toolchains:"
    & rustup show
    $targets = & rustup target list --installed
    if ($targets -contains "x86_64-pc-windows-msvc") {
        Write-Host "Windows-Ziel x86_64-pc-windows-msvc: vorhanden" -ForegroundColor Green
    } else {
        Write-Host "FEHLT: Windows-Ziel x86_64-pc-windows-msvc" -ForegroundColor Red
        Write-Host "Nach Installation mit diesem Befehl ergänzen: rustup target add x86_64-pc-windows-msvc" -ForegroundColor Yellow
        $missing = $true
    }
} else {
    Write-Host "FEHLT: rustup" -ForegroundColor Red
    $missing = $true
}

$vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
if (Test-Path $vswhere) {
    $vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if ($vs) {
        Write-Host "`nVisual C++ Build Tools: $vs" -ForegroundColor Green
    } else {
        Write-Host "FEHLT: Visual Studio C++ Build Tools (Desktopentwicklung mit C++)" -ForegroundColor Red
        $missing = $true
    }
} else {
    Write-Host "FEHLT: Visual Studio Installer / vswhere. C++ Build Tools bitte installieren oder reparieren." -ForegroundColor Red
    $missing = $true
}

if ($missing) {
    Write-Host "`nVORAUSSETZUNGSPRÜFUNG NICHT BESTANDEN. Noch fehlende Komponenten installieren und erneut starten." -ForegroundColor Red
    exit 1
}

Write-Host "`nALLE BUILD-VORAUSSETZUNGEN VORHANDEN" -ForegroundColor Green
exit 0
