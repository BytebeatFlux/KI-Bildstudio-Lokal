# Funktionsbeschreibung – KI-Bildstudio Lokal 0.9.0

## 1. Grundprinzip

KI-Bildstudio Lokal ist eine native Windows-Desktopanwendung. Die Benutzeroberfläche wird mit Slint dargestellt; Programmlogik, Dateizugriff, Bildverarbeitung, lokale Datenbank und Modellsteuerung bleiben in Rust.

## 2. Studio und Bildgenerierung

- Prompt-Eingabe mit Schnellbausteinen und Negativ-Prompt.
- Auswahl eines einsatzbereiten lokalen Bildmodells.
- Auswahl von Bildformat, Variantenanzahl, Schritten, CFG und Seed.
- Start, Statusanzeige und Abbruch der Bildgenerierung.
- Anzeige und Speicherung erzeugter Bilder.
- Bildverlauf mit Wiederherstellung von Prompt, Seed und Formateinstellungen.

Die verfügbaren Funktionen für Bildbearbeitung und Referenzinput hängen vom ausgewählten Modell ab. Die Anwendung prüft die hinterlegte Modellfähigkeit, bevor eine Referenzübernahme angeboten wird.

**Ideogram 4.6 Dev (0.9.0 neu):** Neben klassischer Text-zu-Bild-Generierung unterstützt die Familie `ideogram4_6` Precise/Multi-Step-Editing (Bild per Satz-Prompt verändern, unveränderte Bereiche bleiben erhalten), Referenzbilder als Conditioning und native 4K-Ausgabe bis 2048×2048. Bei Bildvorlagen (img2img) wird die Stärke automatisch auf 0,60 reduziert, damit der Originalinhalt erhalten bleibt. Strukturiertes JSON-Prompting wird wie bei Ideogram 4.0 automatisch angewendet; manuell eingegebene JSON-Prompts bleiben unverändert.

## 3. Web-Bildsuche

- Suchbegriff mit optionaler Auswahl von Quelle, Bildtyp, Seitenverhältnis und Trefferzahl.
- Bis zu 20 Treffer.
- Openverse und Wikimedia Commons als strukturierte Bildquellen, DuckDuckGo als zusätzliche Rückfallabfrage.
- Pexels und Brave können mit eigenen API-Schlüsseln aktiviert werden.
- Der Lizenzfilter verwendet bei Wikimedia nachweisbare CC0-, Public-Domain-, CC-BY- und CC-BY-SA-Lizenzen; nicht verifizierbare Quellen wie die DuckDuckGo-/Brave-Rückfallsuche werden unter diesem Filter ausgeschlossen.
- Treffer werden anhand von Titel, Tags, Kategorien und URL-Merkmalen bewertet.
- Das Hauptmotiv bleibt ein notwendiges Merkmal. Attribute wie Farbe, Altersbeschreibung, Wetter und Bildstil verbessern die Rangfolge, müssen aber nicht in jedem Providertag vorhanden sein.
- Modellnummern bei nummerierten Fahrzeug-/Produktbezeichnungen bleiben Pflichtmerkmale.
- Logos und nicht unterstützte Dokumentformate werden bei normalen Motivsuchen ausgeschlossen.
- Die Rückfallsuche zählt nur verwendbare Treffer und beachtet die ausgewählte Trefferzahl bis 20.
- Öffentliche Webdienste können 429-Rate-Limits, zeitweise Ausfälle, tote Bild-URLs oder Zugriffssperren zurückgeben.

## 4. Vorschau, Großansicht und Referenzübernahme

- Suchtreffer erscheinen in einer Miniaturgalerie.
- Ein Klick öffnet die zugehörige Großansicht.
- Das Originalbild wird bei Bedarf nachgeladen; eine verspätete Antwort darf nicht das aktuell ausgewählte Bild ersetzen.
- Referenzübernahme lädt das Originalbild und nicht nur die kleine Miniatur.
- Die Übernahme wird nur bei Modellen angeboten, die laut Modellmanifest Referenzbilder unterstützen.
- Aktive Referenzen lassen sich anzeigen, entfernen oder vollständig leeren.

## 5. Lokaler Bilderkatalog

### Auswahl und Suche

Im Studio kann ein lokaler Bilderordner gewählt werden. **Ähnliche lokal** durchsucht genau diesen Ordner rekursiv einschließlich Unterordnern und aktualisiert den Index bei Bedarf.

Die Suche berücksichtigt innerhalb des gewählten Ordnerbaums:

- Datei- und Unterordnernamen (der Name des ausgewählten Stammordners wird bewusst nicht als Treffermerkmal gewertet),
- auslesbare Textfelder aus EXIF/TIFF, IPTC-IIM, eingebettetem XMP und PNG-Textfeldern,
- gleichnamige Sidecar-Dateien (`.txt`, `.md`, `.json`, `.xmp`, `.nfo`).

Das Hauptmotiv wird als erforderlich bewertet; optionale Beschreibungsmerkmale beeinflussen die Rangfolge. Bei Modellbezeichnungen bleibt die konkrete Nummer verpflichtend.

### Indexierung und Speicherverbrauch

- Der Katalog verwendet SQLite im lokalen Benutzerprofil.
- Es wird jeweils nur eine Bilddatei zur Indexierung dekodiert.
- Die Dekodierung erhält Größen- und Speichergrenzen.
- Miniaturen werden als kleine JPEG-Dateien in einem lokalen Cache abgelegt.
- Die Datenbank speichert Pfad, Zeitstempel, Dateigröße, Textmetadaten und dHash – keine vollständigen Bilddateien.
- Unveränderte Dateien werden anhand von Dateigröße, hochauflösendem Änderungszeitstempel und Sidecar-Zeitstempeln übersprungen.
- Bei Zugriffsfehlern oder unvollständigen Verzeichnisdurchläufen wird der Index nicht vorschnell von vermeintlich fehlenden Dateien bereinigt.

Die lokale Namens-/Metadatensuche benötigt kein zusätzliches KI-Modell und ist keine semantische Objekterkennung. Ein Bild ohne beschreibenden Namen oder Textmetadaten kann anhand seines visuellen Motivs nicht über die Textsuche gefunden werden.

## 6. Bildmustervergleich (dHash)

**Bildmuster vergleichen (dHash)** vergleicht ein aktives Referenzbild mit bereits indexierten lokalen Bildern über einen kompakten perceptual hash. Das erkennt ähnliche Bildmuster, ist aber kein semantisches Verständnis des Bildinhalts.

## 7. Bildstapel

- Mehrere Einzelbilder können ausgewählt oder per Drag-and-drop hinzugefügt werden.
- Für jedes Bild kann ein eigener Prompt aktiviert werden.
- Gemeinsamer Negativ-Prompt und ausgewählte Modellparameter werden für den Stapel verwendet.
- Der Fortschritt wird pro Datei gemeldet; laufende Stapel können abgebrochen werden.

## 8. Modelle und Einstellungen

- Modellordner und Ausgabeordner lassen sich auswählen und später ändern.
- Lokaler Bilderordner wird gespeichert und kann aktualisiert werden.
- Engine-Backend kann automatisch oder manuell gewählt werden (Vulkan, CUDA 12 oder CPU), soweit Engine, Treiber und Gerät es unterstützen.
- Suchvorgaben speichern bevorzugte Quelle, Bildtyp, Seitenverhältnis, Trefferzahl und optionalen Lizenzfilter.
- Eigene Bildquellen-URLs sowie optionale Pexels-/Brave-API-Schlüssel können lokal verwaltet werden.
- Modelldiagnose und Katalogfilter zeigen verfügbare beziehungsweise nicht passende Modelle.
- Der Modellkatalog enthält hinterlegte Downloadgrößen, Mindest-RAM-Richtwerte, Aufgabenbereiche, Lizenzhinweise und Referenzbild-Unterstützung.
- Prompt-Zusätze und Schnellprofile verkürzen wiederkehrende Eingaben; Werte bleiben manuell anpassbar.

## 9. Speicher- und Ressourcenverhalten

- Die UI ist eine native Rust-/Slint-Anwendung und benötigt keine Python-WebUI oder eingebettete Browseroberfläche.
- Die lokale Textsuche lädt kein zusätzliches semantisches Bildmodell.
- Indexierung und Thumbnail-Erstellung arbeiten mit begrenzter Bilddekodierung und getrenntem kleinen Cache.
- SQLite hält Metadaten und Bildmerkmale, nicht die vollständigen Originale.
- Gemeinsame Gewichtsdateien können auf geeigneten NTFS-Laufwerken per Hardlink wiederverwendet werden.
- Die Generierung bleibt modellabhängig: große Modelle, hohe Auflösung und mehrere Varianten benötigen deutlich mehr RAM/VRAM.

## 9. Projekt- und Buildform

Das Projekt wird als vollständige Quellcode-ZIP ohne vorkompilierte Release-EXE bereitgestellt. PowerShell-Prüfung unter Windows:

```powershell
cd\
Set-ExecutionPolicy -Scope Process Bypass -Force
Set-Location 'C:\KI\KI-Bildstudio-Lokal'
.\PRUEFE-VORAUSSETZUNGEN.ps1
.\PRUEFE-QUELLCODE.ps1
cargo run --locked
```

Die `cargo`-Prüfungen sind die verbindlichen Compiler- und Regressionstests. Ein statischer Paketcheck ersetzt sie nicht.


## 10. Windows-Installer und Erstinstallation

Der Setup-Installer ist als Ein-Datei-Installation für Windows 10/11 x64 ausgelegt. Er installiert die Anwendung geschützt unter Program Files, prüft/aktualisiert die Microsoft Visual C++ v14 x64 Runtime und enthält die stable-diffusion.cpp-Engines für Vulkan und CPU. Das Runtime-Paket wird während des Release-Builds von Microsoft geladen und vor der Aufnahme per Authenticode-Signatur geprüft. Die Engine-Archive sind auf einen konkreten Upstream-Release-Tag gepinnt und werden per SHA-256 kontrolliert.

Die mitgelieferten CPU-/Vulkan-Engines liegen geschützt neben dem Programm unter Program Files. Optionale Engine-Updates (z. B. CUDA) werden pro Benutzer unter LocalAppData gespeichert. Einstellungen, Modellbibliothek und Ausgabeordner bleiben im jeweiligen Windows-Benutzerprofil. Die Portable ZIP enthält dieselben Runtime- und Engine-Dateien und wird über START-PORTABLE.cmd gestartet.

Modellgewichte werden nicht mitgeliefert: Sie sind je Modell mehrere Gigabyte groß und haben unterschiedliche Lizenzbedingungen. Der Anwender wählt ein Modell nach der Installation im Programm aus und lädt es dort herunter. Grafiktreiber werden nicht durch den Installer ersetzt; für Vulkan muss ein passender aktueller Hersteller-Treiber installiert sein. Als universeller Rückfall ist die CPU-Engine enthalten. NVIDIA-CUDA kann bei Bedarf in der Anwendung zusätzlich installiert werden.
