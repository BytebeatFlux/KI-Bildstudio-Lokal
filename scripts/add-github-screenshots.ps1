$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$projectRoot = Split-Path -Parent $PSScriptRoot
$destination = Join-Path $projectRoot 'docs\screenshots'
New-Item -ItemType Directory -Force -Path $destination | Out-Null

$names = @('SC1.png', 'SC2.png', 'SC3.png')
$expected = [byte[]](0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A)

foreach ($name in $names) {
    $localPath = Join-Path $destination $name
    $source = $localPath
    if (!(Test-Path -LiteralPath $source -PathType Leaf)) {
        throw "Screenshot fehlt im Projektpaket: $source"
    }

    $bytes = [System.IO.File]::ReadAllBytes($source)
    if ($bytes.Length -lt 8) { throw "Datei ist zu klein für eine PNG-Datei: $source" }
    for ($i = 0; $i -lt 8; $i++) {
        if ($bytes[$i] -ne $expected[$i]) { throw "Datei besitzt keine gültige PNG-Signatur: $source" }
    }

    $hash = Get-FileHash -LiteralPath $localPath -Algorithm SHA256
    Write-Host ("OK: {0} ({1:N0} KB) SHA256 {2}" -f $name, ((Get-Item $localPath).Length / 1KB), $hash.Hash) -ForegroundColor Green
}

Write-Host "`nAlle drei im Update enthaltenen Screenshot-Dateien sind vorhanden und gültige PNG-Dateien." -ForegroundColor Green
