$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$projectRoot = Split-Path -Parent $PSScriptRoot
$legacyPaths = @(
    'src-tauri',
    'ui\app.js',
    'ui\index.html',
    'ui\style.css',
    'docs\screenshot1.jpg',
    'docs\screenshot2.jpg'
)

Write-Host 'KI-BILDSTUDIO – ALTE REPOSITORY-STRUKTUR BEREINIGEN' -ForegroundColor Cyan
Write-Host "Projekt: $projectRoot"

foreach ($relativePath in $legacyPaths) {
    $target = Join-Path $projectRoot $relativePath
    if (Test-Path -LiteralPath $target) {
        $resolvedRoot = (Resolve-Path -LiteralPath $projectRoot).Path.TrimEnd('\') + '\'
        $resolvedTarget = (Resolve-Path -LiteralPath $target).Path
        if (!$resolvedTarget.StartsWith($resolvedRoot, [System.StringComparison]::OrdinalIgnoreCase)) {
            throw "Sicherheitsprüfung fehlgeschlagen: $resolvedTarget liegt außerhalb des Projektordners."
        }
        Remove-Item -LiteralPath $resolvedTarget -Recurse -Force
        Write-Host "Entfernt: $relativePath" -ForegroundColor Yellow
    }
}

Write-Host 'Alte Tauri-/HTML-Dateien wurden entfernt. .git, README, LICENSE und Benutzerdateien außerhalb der genannten Pfade bleiben unangetastet.' -ForegroundColor Green
