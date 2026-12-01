# Statische Paketprüfung – GitHub-Update 0.7.8

- Projektversion: 0.7.8
- App-Quellstruktur: Rust + Slint (native Windows-Anwendung)
- Windows-Installer: Inno-Setup-Skript und Release-Build vorhanden
- GitHub Actions: Pull-Request-Prüfung, manueller Build und tagbasierter Release-Workflow vorbereitet
- Screenshots: SC1.png, SC2.png und SC3.png sind direkt unter `docs/screenshots/` enthalten
- PNG-Dateien: Signaturen geprüft; Bilder entsprechen den drei bereitgestellten Screenshots
- README: deutsch und englisch, ausführliche Funktionsbeschreibung, Einstellungen, RAM-Konzept, Stapelverarbeitung und sachliche Abgrenzung zu anderen Projekten

## Noch nicht ausgeführt

- Windows-Compilerlauf (`cargo check`, `cargo test`, `cargo build --release`) für v0.7.8
- Inno-Setup-Kompilierung und Installer-Smoke-Test
- GitHub-Actions-Lauf
- Veröffentlichung eines GitHub Releases

Der GitHub-Release-Workflow veröffentlicht Installer, portable ZIP und Prüfsummen nur nach erfolgreichem Windows-Build und bestandenen Tests. Der Installer enthält keine Engine-Binaries oder Modellgewichte.
