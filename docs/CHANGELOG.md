# Änderungsprotokoll

## Version 0.7.8 – GitHub- und Windows-Release-Vorbereitung

- Ausführliche deutsche und englische Projektbeschreibung mit Einstellungen, Stapelverarbeitung, RAM-/Speicherstrategie, lokalem Bildkatalog und Funktionsvergleich ergänzt.
- Die drei bereitgestellten PNG-Screenshots für Studio, Modellkatalog und Bildstapel direkt unter `docs/screenshots/` aufgenommen.
- Inno-Setup-Skript für einen benutzerbezogenen Windows-x64-Installer ergänzt.
- Windows-Release-Buildskript erstellt: Compilerprüfung, Regressionstests, Release-Build, Installer, portable ZIP und SHA-256-Prüfsummen.
- GitHub-Actions-Workflow ergänzt, der Pull Requests und manuelle Läufe prüft und bei einem passenden `v*`-Tag Windows x64 baut, testet und die Pakete als GitHub Release veröffentlicht.
- Das bisherige Tauri-/HTML-Grundgerüst des alten Repository-Stands wird durch die aktuelle native Rust-/Slint-Projektstruktur ersetzt.
- Build-Ausgaben (`target/`, `dist/`) in `.gitignore` aufgenommen; `Cargo.lock` bleibt absichtlich versionierbar.

### Hinweis zum Status

Die Projektdateien, Screenshots und Release-Skripte sind vollständig vorbereitet. Der Windows-Installer wird erst durch einen erfolgreichen Windows-Build mit Inno Setup 6 erzeugt. Die Screenshots liegen bereits im Repository-Paket; das Skript `scripts/add-github-screenshots.ps1` prüft sie und kann bei Bedarf gleichnamige Dateien aus Downloads übernehmen. Der Release-Workflow veröffentlicht keine Dateien, solange der Windows-Build oder die Tests fehlschlagen.
