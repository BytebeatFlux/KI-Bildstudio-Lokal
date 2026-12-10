# Prüfstatus GitHub-Update 0.8.0

## Lokal durch den Projektinhaber bestätigt
- cargo check --locked erfolgreich unter Windows 11 / MSVC.
- cargo test --locked: 56 bestanden, 0 fehlgeschlagen.
- git diff --cached --check ohne Whitespace-Fehler.

## Installer-Konzept und Release-Pipeline
- Windows-x64-Setup bündelt das Programm, die Microsoft Visual C++ Runtime sowie die stable-diffusion.cpp-Engines für Vulkan und CPU.
- Inno Setup richtet die Runtime automatisch ein und fordert die nötigen Administratorrechte an.
- Mitgelieferte Engines liegen geschützt neben der Anwendung unter Program Files; optionale Engine-Updates werden pro Benutzer unter LocalAppData abgelegt.
- Engine-Archive sind auf einen festen Upstream-Release gepinnt und werden per SHA-256 geprüft; das Microsoft-Paket wird per Authenticode geprüft.
- Portable ZIP enthält dieselben Runtime-/Engine-Komponenten und START-PORTABLE.cmd.
- Modellgewichte bleiben separat, da sie mehrere Gigabyte groß sind und unterschiedliche Lizenzbedingungen haben.

## Vor öffentlicher Veröffentlichung noch erforderlich
- GitHub Actions muss auf dem aktuellen PR-Commit grün sein.
- Installer auf einem frischen Windows 10/11 x64 Testsystem ohne Rust/Python/Node installieren und starten.
- Modell-Download und mindestens eine echte Bildgenerierung mit CPU oder Vulkan testen.
- Anschließend PR mergen und passenden v0.8.0-Tag erstellen.
