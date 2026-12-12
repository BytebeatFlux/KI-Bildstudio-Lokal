# Änderungsprotokoll

## Version 0.9.0 – Ideogram 4.6 Dev (Precise Edit, 4K & Typografie)

- Neuer Katalog-Eintrag „Ideogram 4.6 Dev" (Q4_K_M, 12 Steps Flow-Matching ohne CFG, Euler-Sampling) und „Ideogram 4.6 Dev Light" (Q4_K_S, ab 8 GB VRAM). Textencoder (Qwen3-VL-8B) und VAE (FLUX.2) werden mit bestehenden Modellen geteilt.
- Neue 4.6-Funktionen in der App nutzbar: Precise/Multi-Step-Editing über Bildvorlage (img2img, Strength automatisch auf 0,60 reduziert, damit unveränderte Bildbereiche erhalten bleiben), Referenzbilder als Conditioning, native 2K/4K-Auflösungen bis 2048×2048.
- Automatisches strukturiertes JSON-Prompting jetzt auch für die Familie `ideogram4_6` (wie bei Ideogram 4.0); manuell als JSON eingegebene Prompts bleiben unverändert.
- 57 Rust-Regressionstests (neu: JSON-Prompting-Test für ideogram4_6).

## Version 0.8.0 – UI-Überarbeitung, Suchqualität und GPU-Stabilität

- Studio-Oberfläche neu aufgebaut (absolutes Layout): kein Überlappen von Elementen mehr; linker Steuerungs- und rechter Vorschau-Bereich sind unabhängig in der Breite einstellbar („◀ Schmaler" / „Breiter ▶" / „Halbe Breite").
- Hilfe-Seite als gegliederte Karten (9 Abschnitte) statt fortlaufender Textwand.
- Online-Bildsuche: nicht erreichbare Vorschaubilder werden automatisch ausgeblendet; nur klickbare Treffer bleiben sichtbaren. Reichen die Treffer nicht für die gewünschte Anzahl, startet automatisch bis zu zwei Nachschub-Runden mit weiterem Suchversatz (Wikimedia-Offset bzw. Openverse-Seiten); Duplikate werden gefiltert.
- Suchtreffer-Raster, Modellkatalog und Bildstapel scrollen stabil (keine verschachtelten Scroll-Container mehr); Thumbnail-Dekodierung ist auf max. drei Bilder pro UI-Takt gedrosselt, damit die Oberfläche auch bei 100+ Treffern bedienbar bleibt.
- Modellkatalog: FLUX.3.1 Image Klein (ungestillt, NSFW-fähig, Q6) ergänzt; Karten mit klaren Textzeilen statt kleiner Badges, größere Schriften.
- GPU-Stabilität: Bei Vulkan auf integrierten Grafikeinheiten wird ein definiertes VRAM-Budget gesetzt; die Hilfe erklärt den Windows-Treiber-Timeout-Fehler 0x119 (VIDEO_SCHEDULER_INTERNAL_ERROR) und die Gegenmaßnahme TdrDelay=10 in der Registry.
- Bildstapel: Schnellbausteine für Stapel-Zwecke neu zusammengestellt (S/W kolorieren + Upscale, Foto restaurieren, Details hochrechnen, Gesichter restaurieren, Rauschen entfernen).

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
