$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$ProjectRoot = Split-Path -Parent $PSScriptRoot
Set-Location $ProjectRoot
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

function Prepare-InstallerPayload {
    param([Parameter(Mandatory = $true)][string]$Root)

    $engineTag = 'master-1163-0915ceb'
    $packages = @(
        @{
            Folder = 'engine-vulkan'
            Asset = 'sd-master-0915ceb-bin-win-vulkan-x64.zip'
            Sha256 = 'd80bee487de133f62f8fff672030791cca8b8c8a8cc9e2dfc18c956a5e0f0512'
        },
        @{
            Folder = 'engine-cpu'
            Asset = 'sd-master-0915ceb-bin-win-cpu-x64.zip'
            Sha256 = 'd614a3e70b6f4bce6a8d0232deb1b4dee63b2e77601dfb2c8882eecfa3bdc3e7'
        }
    )

    $payload = Join-Path $Root 'installer\payload'
    if (Test-Path $payload) { Remove-Item $payload -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $payload | Out-Null
    $work = Join-Path ([System.IO.Path]::GetTempPath()) ("KI-Bildstudio-Installer-" + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Force -Path $work | Out-Null

    try {
        foreach ($package in $packages) {
            $url = "https://github.com/leejet/stable-diffusion.cpp/releases/download/$engineTag/$($package.Asset)"
            $archive = Join-Path $work $package.Asset
            $extract = Join-Path $work $package.Folder
            $destination = Join-Path $payload $package.Folder

            Write-Host ("Engine-Paket laden: " + $package.Folder) -ForegroundColor Cyan
            Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $archive
            $actualHash = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
            if ($actualHash -ne $package.Sha256) {
                throw "SHA-256-Prüfung für $($package.Asset) fehlgeschlagen: $actualHash"
            }

            Expand-Archive -LiteralPath $archive -DestinationPath $extract -Force
            $serverExe = Get-ChildItem -LiteralPath $extract -Filter 'sd-server.exe' -File -Recurse | Select-Object -First 1
            if (!$serverExe) { throw "sd-server.exe fehlt in $($package.Asset)." }

            $engineSourceRoot = $serverExe.Directory.FullName
            $files = @(Get-ChildItem -LiteralPath $engineSourceRoot -File -Recurse)
            New-Item -ItemType Directory -Force -Path $destination | Out-Null
            foreach ($file in $files) {
                $relative = $file.FullName.Substring($engineSourceRoot.Length).TrimStart([char]92, [char]47)
                $target = Join-Path $destination $relative
                $targetDir = Split-Path -Parent $target
                if (!(Test-Path $targetDir)) { New-Item -ItemType Directory -Force -Path $targetDir | Out-Null }
                Copy-Item -LiteralPath $file.FullName -Destination $target -Force
            }
            if (!(Test-Path (Join-Path $destination 'sd-server.exe'))) {
                throw "sd-server.exe konnte nicht nach $destination übernommen werden."
            }
            Write-Host ("OK: " + $package.Folder + " - " + $files.Count + " Dateien, SHA-256 bestätigt") -ForegroundColor Green
        }

        $redist = Join-Path $payload 'vc_redist.x64.exe'
        Write-Host 'Microsoft Visual C++ Redistributable laden und prüfen' -ForegroundColor Cyan
        Invoke-WebRequest -UseBasicParsing -Uri 'https://aka.ms/vc14/vc_redist.x64.exe' -OutFile $redist
        $signature = Get-AuthenticodeSignature -FilePath $redist
        if ($signature.Status -ne 'Valid' -or !$signature.SignerCertificate -or $signature.SignerCertificate.Subject -notmatch 'Microsoft') {
            throw "Microsoft-Authenticode-Signatur ungültig: $($signature.Status)"
        }

        $licenseUrl = "https://raw.githubusercontent.com/leejet/stable-diffusion.cpp/$engineTag/LICENSE"
        $engineLicense = Join-Path $payload 'stable-diffusion.cpp-LICENSE.txt'
        Invoke-WebRequest -UseBasicParsing -Uri $licenseUrl -OutFile $engineLicense
        $licenseText = Get-Content -LiteralPath $engineLicense -Raw
        if ($licenseText -notmatch 'MIT License' -or $licenseText -notmatch 'leejet') {
            throw 'Die stable-diffusion.cpp MIT-Lizenzdatei ist nicht plausibel.'
        }

        @"
Bundled image-generation engine
Project: stable-diffusion.cpp
Release: $engineTag
Upstream: https://github.com/leejet/stable-diffusion.cpp/releases/tag/$engineTag
Included backends: Windows x64 Vulkan and CPU
Vulkan SHA-256: d80bee487de133f62f8fff672030791cca8b8c8a8cc9e2dfc18c956a5e0f0512
CPU SHA-256: d614a3e70b6f4bce6a8d0232deb1b4dee63b2e77601dfb2c8882eecfa3bdc3e7
"@ | Set-Content -LiteralPath (Join-Path $payload 'ENGINE-BUILD-INFO.txt') -Encoding UTF8
    }
    finally {
        if (Test-Path $work) { Remove-Item $work -Recurse -Force }
    }
}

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

Prepare-InstallerPayload -Root $ProjectRoot

$iscc = Get-Command 'ISCC.exe' -ErrorAction SilentlyContinue
if (!$iscc) {
    $candidates = @(
        'C:\Program Files (x86)\Inno Setup 6\ISCC.exe',
        'C:\Program Files\Inno Setup 6\ISCC.exe',
        (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe')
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
Copy-Item (Join-Path $ProjectRoot 'installer\THIRD-PARTY-NOTICES.md') $portableStage
Copy-Item (Join-Path $ProjectRoot 'installer\payload\stable-diffusion.cpp-LICENSE.txt') (Join-Path $portableStage 'stable-diffusion.cpp-LICENSE.txt')
Copy-Item (Join-Path $ProjectRoot 'installer\payload\ENGINE-BUILD-INFO.txt') (Join-Path $portableStage 'ENGINE-BUILD-INFO.txt')
Copy-Item (Join-Path $ProjectRoot 'installer\payload\vc_redist.x64.exe') (Join-Path $portableStage 'vc_redist.x64.exe')
$portableVulkan = Join-Path $portableStage 'engine-vulkan'
$portableCpu = Join-Path $portableStage 'engine-cpu'
New-Item -ItemType Directory -Force -Path $portableVulkan, $portableCpu | Out-Null
Copy-Item (Join-Path $ProjectRoot 'installer\payload\engine-vulkan\*') $portableVulkan -Recurse -Force
Copy-Item (Join-Path $ProjectRoot 'installer\payload\engine-cpu\*') $portableCpu -Recurse -Force
$portableLauncher = @'
@echo off
setlocal EnableExtensions EnableDelayedExpansion
cd /d "%~dp0"
reg query "HKLM\SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64" /v Installed >nul 2>nul
if errorlevel 1 (
  echo Microsoft Visual C++ Runtime wird einmalig installiert. Bitte die Windows-Abfrage bestaetigen.
  start "" /wait "%~dp0vc_redist.x64.exe" /install /quiet /norestart
  set "RUNTIME_EXIT=!ERRORLEVEL!"
  if not "!RUNTIME_EXIT!"=="0" if not "!RUNTIME_EXIT!"=="1638" if not "!RUNTIME_EXIT!"=="3010" (
    echo Runtime-Installation fehlgeschlagen. Bitte erneut starten und die Windows-Abfrage bestaetigen.
    pause
    exit /b 1
  )
)
start "" "%~dp0ki-bild-studio.exe"
'@
Set-Content -LiteralPath (Join-Path $portableStage 'START-PORTABLE.cmd') -Value $portableLauncher -Encoding ASCII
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
