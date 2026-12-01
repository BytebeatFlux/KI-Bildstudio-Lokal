$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$ProjectRoot = Split-Path -Parent $PSScriptRoot
Set-Location $ProjectRoot

function Invoke-CheckedCommand {
    param(
        [Parameter(Mandatory = $true)][string]$File,
        [Parameter(Mandatory = $false)][string[]]$Arguments = @(),
        [Parameter(Mandatory = $true)][string]$Label
    )
    Write-Host "`n== $Label ==" -ForegroundColor Cyan
    & $File @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "$Label ist mit Exitcode $LASTEXITCODE fehlgeschlagen."
    }
}

$versionFile = Join-Path $ProjectRoot 'VERSION.txt'
if (!(Test-Path $versionFile)) { throw 'VERSION.txt fehlt.' }
$version = (Get-Content $versionFile -Raw).Trim()
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw "Ungültige Versionsnummer in VERSION.txt: $version" }

$cargoToml = Join-Path $ProjectRoot 'Cargo.toml'
if (!(Test-Path $cargoToml)) { throw 'Cargo.toml fehlt.' }
$cargoContent = Get-Content $cargoToml -Raw
if ($cargoContent -notmatch '(?ms)^\[package\].*?^version\s*=\s*"([^"]+)"') {
    throw 'Die Paketversion konnte in Cargo.toml nicht gelesen werden.'
}
if ($Matches[1] -ne $version) {
    throw "Versionskonflikt: VERSION.txt=$version, Cargo.toml=$($Matches[1])."
}

$requiredReleaseFiles = @(
    (Join-Path $ProjectRoot 'app_icon.ico'),
    (Join-Path $ProjectRoot 'LICENSE'),
    (Join-Path $ProjectRoot 'NOTICE'),
    (Join-Path $ProjectRoot 'installer\KI-Bildstudio-Lokal.iss')
)
foreach ($requiredFile in $requiredReleaseFiles) {
    if (!(Test-Path -LiteralPath $requiredFile -PathType Leaf)) {
        throw "Release-Datei fehlt: $requiredFile"
    }
}

if (!(Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw 'Cargo wurde nicht gefunden. Installiere Rust stable mit dem MSVC-Ziel und öffne PowerShell erneut.'
}

$lockPath = Join-Path $ProjectRoot 'Cargo.lock'
if (Test-Path $lockPath) {
    $lockText = Get-Content $lockPath -Raw
    $pattern = '(?ms)\[\[package\]\]\s*name = "ki-bild-studio"\s*version = "' + [regex]::Escape($version) + '"'
    if ($lockText -notmatch $pattern) {
        Write-Host 'Vorhandene Cargo.lock passt nicht zur Projektversion; sie wird neu aufgelöst.' -ForegroundColor Yellow
        Remove-Item $lockPath -Force
    }
}
if (!(Test-Path $lockPath)) {
    Invoke-CheckedCommand -File 'cargo' -Arguments @('generate-lockfile') -Label 'Cargo-Abhängigkeiten auflösen'
}

Invoke-CheckedCommand -File 'cargo' -Arguments @('check', '--locked') -Label 'Rust-Quellcode prüfen'
Invoke-CheckedCommand -File 'cargo' -Arguments @('test', '--locked') -Label 'Regressionstests ausführen'
Invoke-CheckedCommand -File 'cargo' -Arguments @('build', '--release', '--locked') -Label 'Windows-Release-Build erstellen'

$exePath = Join-Path $ProjectRoot 'target\release\ki-bild-studio.exe'
if (!(Test-Path $exePath)) { throw "Release-EXE wurde nicht gefunden: $exePath" }

$iscc = Get-Command 'ISCC.exe' -ErrorAction SilentlyContinue
if (!$iscc) {
    $candidates = @(
        'C:\Program Files (x86)\Inno Setup 6\ISCC.exe',
        'C:\Program Files\Inno Setup 6\ISCC.exe'
    )
    $found = $candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
    if ($found) { $isccPath = $found } else {
        throw 'Inno Setup 6 wurde nicht gefunden. Installiere Inno Setup 6 und starte Build-Release.cmd erneut.'
    }
} else {
    $isccPath = $iscc.Source
}

$dist = Join-Path $ProjectRoot 'dist'
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$iss = Join-Path $ProjectRoot 'installer\KI-Bildstudio-Lokal.iss'
Write-Host "`n== Inno Setup Installer erstellen ==" -ForegroundColor Cyan
& $isccPath "/DAppVersion=$version" $iss
if ($LASTEXITCODE -ne 0) { throw "Inno Setup ist mit Exitcode $LASTEXITCODE fehlgeschlagen." }

$portableStage = Join-Path $dist 'portable-staging'
if (Test-Path $portableStage) { Remove-Item $portableStage -Recurse -Force }
New-Item -ItemType Directory -Force -Path $portableStage | Out-Null
Copy-Item $exePath (Join-Path $portableStage 'ki-bild-studio.exe')
Copy-Item (Join-Path $ProjectRoot 'app_icon.ico') $portableStage
Copy-Item (Join-Path $ProjectRoot 'LICENSE') $portableStage
Copy-Item (Join-Path $ProjectRoot 'NOTICE') $portableStage
Copy-Item (Join-Path $ProjectRoot 'README.md') (Join-Path $portableStage 'README-DE.md')
Copy-Item (Join-Path $ProjectRoot 'README.en.md') (Join-Path $portableStage 'README-EN.md')
New-Item -ItemType Directory -Force -Path (Join-Path $portableStage 'Docs') | Out-Null
Copy-Item (Join-Path $ProjectRoot 'docs\FUNKTIONEN.md') (Join-Path $portableStage 'Docs')
Copy-Item (Join-Path $ProjectRoot 'docs\CHANGELOG.md') (Join-Path $portableStage 'Docs')

$portableZip = Join-Path $dist "KI-Bildstudio-Lokal-Portable-$version-x64.zip"
if (Test-Path $portableZip) { Remove-Item $portableZip -Force }
Compress-Archive -Path (Join-Path $portableStage '*') -DestinationPath $portableZip -CompressionLevel Optimal
Remove-Item $portableStage -Recurse -Force

$installer = Join-Path $dist "KI-Bildstudio-Lokal-Setup-$version-x64.exe"
if (!(Test-Path $installer)) { throw "Installer wurde nicht gefunden: $installer" }

$sumFile = Join-Path $dist 'SHA256SUMS.txt'
@($installer, $portableZip) | ForEach-Object {
    $hash = Get-FileHash -LiteralPath $_ -Algorithm SHA256
    "{0}  {1}" -f $hash.Hash.ToLowerInvariant(), (Split-Path $_ -Leaf)
} | Set-Content -Path $sumFile -Encoding UTF8

Write-Host "`nRELEASE-PAKETE ERFOLGREICH ERSTELLT" -ForegroundColor Green
Write-Host "Installer : $installer"
Write-Host "Portable  : $portableZip"
Write-Host "SHA-256   : $sumFile"
