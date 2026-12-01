# Änderungsprotokoll

## Version 0.7.8 – GitHub- und Windows-Release-Vorbereitung

- Ausführliche deutsche und englische Projektbeschreibung mit Einstellungen, Stapelverarbeitung, RAM-/Speicherstrategie, lokalem Bildkatalog und Funktionsvergleich ergänzt.
- Die drei bereitgestellten PNG-Screenshots für Studio, Modellkatalog und Bildstapel direkt unter `docs/screenshots/` aufgenommen.
- Inno-Setup-Skript für einen einfachen Windows-x64-Installer mit wenigen Installationsschritten ergänzt; Anwendung und mitgelieferte Engines liegen geschützt unter Program Files.
- Installer bündelt Microsoft Visual C++ Runtime sowie gepinnte CPU-/Vulkan-Engines; Modellgewichte bleiben wegen Größe und Einzel-Lizenzen separat.
- Engine-Archive werden per SHA-256, das Microsoft-Redistributable per Authenticode geprüft.
- Optionale Engine-Updates (z. B. CUDA) werden pro Benutzer in LocalAppData abgelegt.
- Downloadlinks stehen am Anfang der deutschen und englischen README; die drei Screenshots stehen direkt danach.
- Windows-Release-Buildskript erstellt: Compilerprüfung, Regressionstests, Release-Build, Installer, portable ZIP und SHA-256-Prüfsummen.
- GitHub-Actions-Workflow prüft Pull Requests und Release-Branches und veröffentlicht bei einem passenden `v*`-Tag Windows-x64-Pakete.
- Die bisherige Tauri-/HTML-Struktur wird durch die aktuelle native Rust-/Slint-Projektstruktur ersetzt. Der Inno-Setup-AppId-Fehler aus dem ersten CI-Lauf wurde korrigiert.
- Build-Ausgaben (`target/`, `dist/`) in `.gitignore` aufgenommen; `Cargo.lock` bleibt absichtlich versionierbar.

### Hinweis zum Status

Die Projektdateien, Screenshots und Release-Skripte sind vorbereitet. Der Windows-Installer wird durch den Windows-Build mit Inno Setup 6 erzeugt und enthält Runtime sowie CPU-/Vulkan-Engine. Ein erfolgreicher Windows-CI-Lauf und eine Installation auf einem frischen Testsystem bleiben vor Veröffentlichung erforderlich. Die Screenshots liegen bereits im Repository-Paket; das Skript `scripts/add-github-screenshots.ps1` prüft sie und kann bei Bedarf gleichnamige Dateien aus Downloads übernehmen. Der Release-Workflow veröffentlicht keine Dateien, solange der Windows-Build oder die Tests fehlschlagen.
