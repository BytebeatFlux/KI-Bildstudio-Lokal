# Bestehendes GitHub-Repository aktualisieren

Repository: https://github.com/BytebeatFlux/KI-Bildstudio-Lokal

Dieses Update ersetzt den bisherigen Repository-Quellstand durch die aktuelle native Rust-/Slint-Anwendung. Das Paket enthält keinen `.git`-Ordner. Der vorhandene Git-Verlauf bleibt erhalten. Der alte Tauri-/HTML-Quellbaum wird im Update bewusst durch `src/` und `ui/main.slint` abgelöst.

## PowerShell – immer ab C:\ starten

```powershell
cd\
Set-ExecutionPolicy -Scope Process Bypass -Force

# Falls noch kein lokaler Checkout existiert, einmalig klonen:
# git clone https://github.com/BytebeatFlux/KI-Bildstudio-Lokal.git 'C:\KI\KI-Bildstudio-Lokal'

$Repo = 'C:\KI\KI-Bildstudio-Lokal'
if (!(Test-Path (Join-Path $Repo '.git'))) {
    git clone https://github.com/BytebeatFlux/KI-Bildstudio-Lokal.git $Repo
}
Set-Location $Repo

# Der Release-Branch wurde bereits auf GitHub angelegt. Den vorhandenen Branch auschecken.
git fetch origin
$Branch = 'release/v0.8.0-native-rust-slint'
if (git branch --list $Branch) {
    git switch $Branch
} else {
    git switch --track -c $Branch "origin/$Branch"
}

Expand-Archive -LiteralPath "$env:USERPROFILE\Downloads\KI-Bildstudio-Lokal-GitHub-Update-v0.8.0-All-in-One-Installer.zip" -DestinationPath $Repo -Force
Set-Location $Repo

# Alte Tauri-/HTML-Dateien dieses bekannten v0.5-Repository-Stands entfernen:
.\scripts\migrate-existing-repo.ps1

# Die drei Screenshots sind bereits enthalten; das Skript prüft sie.
.\scripts\add-github-screenshots.ps1

# Vor dem Commit prüfen:
git status
git diff --stat
git diff --check

# Build- und Regressionstests:
.\PRUEFE-VORAUSSETZUNGEN.ps1
.\PRUEFE-QUELLCODE.ps1
```

## Release-Vorbereitung

Erst wenn `cargo check --locked` und `cargo test --locked` erfolgreich sind, den Branch committen und pushen. Für den GitHub-Release wird anschließend der Tag `v0.8.0` angelegt. Der Workflow baut Windows x64, erstellt mit Inno Setup 6 den Installer, packt zusätzlich eine portable ZIP und veröffentlicht die SHA-256-Prüfsummen. Ein Release wird nur nach erfolgreichem Windows-Workflow angelegt.

```powershell
git add -A
git commit -m "Update KI-Bildstudio Lokal to native Rust/Slint 0.8.0"
git push -u origin release/v0.8.0-native-rust-slint

# Danach auf GitHub einen Pull Request dieses Branches gegen main öffnen.
# Erst nach erfolgreicher Windows-CI und Merge von main den Release-Tag setzen:
git switch main
git pull --ff-only origin main
git tag v0.8.0
git push origin v0.8.0
```

Der Setup-Installer enthält das Programm, die Microsoft-Visual-C++-Laufzeit und die stable-diffusion.cpp-Engines für Vulkan und CPU. Die Engines liegen geschützt neben dem Programm unter Program Files; optionale Engine-Updates werden im lokalen Benutzerprofil gespeichert. Die Portable ZIP enthält dieselben Engines und einen Starter START-PORTABLE.cmd. Nur Modellgewichte bleiben wegen Größe und unterschiedlichen Lizenzen separat; sie werden nach der Installation gezielt im Programm ausgewählt.
