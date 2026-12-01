$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

Write-Host "KI BILDSTUDIO LOKAL - QUELLCODE- UND REGRESSIONSPRÜFUNG" -ForegroundColor Cyan
Write-Host "Projekt: $PSScriptRoot`n"

$requiredFiles = @(
    "Cargo.toml", "build.rs", "VERSION.txt",
    "src\main.rs", "src\config.rs", "src\events.rs", "src\engine.rs",
    "src\hardware.rs", "src\image_utils.rs", "src\models.rs", "src\runner.rs", "src\search.rs", "src\local_db.rs",
    "ui\main.slint", "docs\FUNKTIONEN.md", "docs\CHANGELOG.md"
)
foreach ($file in $requiredFiles) {
    if (!(Test-Path (Join-Path $PSScriptRoot $file))) {
        Write-Host "FEHLT: $file" -ForegroundColor Red
        exit 1
    }
}

if (!(Get-Command cargo -ErrorAction SilentlyContinue)) {
    Write-Host "Cargo wurde nicht gefunden. Rust mit rustup installieren und PowerShell neu öffnen." -ForegroundColor Red
    exit 1
}

# The ZIP intentionally contains no Cargo.lock. Cargo resolves dependencies against
# the registry index available to this Windows installation and writes a local lockfile.
$projectVersion = (Get-Content (Join-Path $PSScriptRoot "VERSION.txt") -Raw).Trim()
if ([string]::IsNullOrWhiteSpace($projectVersion)) {
    Write-Host "VERSION.txt ist leer oder ungültig." -ForegroundColor Red
    exit 1
}

$lockPath = Join-Path $PSScriptRoot "Cargo.lock"
$needsLock = $true
if (Test-Path $lockPath) {
    $lockContent = Get-Content $lockPath -Raw
    $lockPattern = '(?ms)\[\[package\]\]\s*name = "ki-bild-studio"\s*version = "' + [regex]::Escape($projectVersion) + '"'
    if ($lockContent -match $lockPattern) {
        $needsLock = $false
    } else {
        Write-Host "Vorhandene Cargo.lock gehört nicht zu Version $projectVersion und wird neu aufgelöst." -ForegroundColor Yellow
        Remove-Item $lockPath -Force
    }
}

if ($needsLock) {
    Write-Host "[1/3] Cargo.lock passend zum lokalen crates.io-Index erzeugen" -ForegroundColor Yellow
    cargo generate-lockfile
    if ($LASTEXITCODE -ne 0) {
        Write-Host "Abhängigkeitsauflösung fehlgeschlagen. Internetverbindung und crates.io-Zugriff prüfen." -ForegroundColor Red
        exit $LASTEXITCODE
    }
    if (!(Test-Path $lockPath)) {
        Write-Host "Cargo hat keine Cargo.lock erzeugt." -ForegroundColor Red
        exit 1
    }
} else {
    Write-Host "[1/3] Vorhandene Cargo.lock für Version $projectVersion wird beibehalten." -ForegroundColor Green
}

Write-Host "`n[2/3] cargo check --locked" -ForegroundColor Yellow
cargo check --locked
if ($LASTEXITCODE -ne 0) {
    Write-Host "cargo check fehlgeschlagen." -ForegroundColor Red
    exit $LASTEXITCODE
}

Write-Host "`n[3/3] cargo test --locked" -ForegroundColor Yellow
cargo test --locked
if ($LASTEXITCODE -ne 0) {
    Write-Host "Rust-Regressionstests fehlgeschlagen." -ForegroundColor Red
    exit $LASTEXITCODE
}

Write-Host "`nQUELLCODE-PRÜFUNG ERFOLGREICH" -ForegroundColor Green
Write-Host "Die lokale Cargo.lock wurde unter Verwendung des auf diesem PC verfügbaren crates.io-Index erstellt." -ForegroundColor Green
Write-Host "Hinweis: Engine, Modellgewichte und echter Bildgenerierungslauf werden separat in der Anwendung getestet." -ForegroundColor Yellow
exit 0
