# KI-Bildstudio Lokal

**Native Windows-KI-Bildgenerierung, Referenzsuche und lokale Bildverwaltung – in einer schlanken Rust-/Slint-Desktopanwendung.**

[![Windows 10/11 x64](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-0078D6?logo=windows&logoColor=white)](#systemanforderungen)
[![Rust](https://img.shields.io/badge/Engine-Rust%20%2B%20Slint-orange?logo=rust&logoColor=white)](#technik)
[![Lizenz](https://img.shields.io/badge/Code-Apache--2.0-green)](LICENSE)
[![Release](https://img.shields.io/github/v/release/BytebeatFlux/KI-Bildstudio-Lokal?display_name=tag)](https://github.com/BytebeatFlux/KI-Bildstudio-Lokal/releases)
[![Windows Build](https://github.com/BytebeatFlux/KI-Bildstudio-Lokal/actions/workflows/release-windows.yml/badge.svg)](https://github.com/BytebeatFlux/KI-Bildstudio-Lokal/actions/workflows/release-windows.yml)

**Projekt:** [BytebeatFlux/KI-Bildstudio-Lokal](https://github.com/BytebeatFlux/KI-Bildstudio-Lokal) · **Hersteller:** Bytebeat Flux Software · **Version:** siehe [`VERSION.txt`](VERSION.txt)

KI-Bildstudio Lokal richtet sich an Anwender, die Bildmodelle auf dem eigenen Windows-PC nutzen möchten, ohne dafür zuerst eine komplexe Browser- oder Node-Umgebung aufzubauen. Die Anwendung verbindet Modellkatalog, Hardware-Erkennung, Bildgenerierung, Web-Referenzsuche, einen durchsuchbaren lokalen Bildbestand und eine Stapelverarbeitung in einer nativen Desktop-Oberfläche.

## Download & Installation

**[Windows-Installer herunterladen (.exe)](https://github.com/BytebeatFlux/KI-Bildstudio-Lokal/releases/latest/download/KI-Bildstudio-Lokal-Setup-0.9.0-x64.exe)** · **[Portable ZIP herunterladen](https://github.com/BytebeatFlux/KI-Bildstudio-Lokal/releases/latest/download/KI-Bildstudio-Lokal-Portable-0.9.0-x64.zip)** · [SHA-256-Prüfsummen](https://github.com/BytebeatFlux/KI-Bildstudio-Lokal/releases/latest/download/SHA256SUMS.txt) · [Alle Releases](https://github.com/BytebeatFlux/KI-Bildstudio-Lokal/releases)

Der Setup-Assistent installiert das Programm, prüft und installiert/aktualisiert die Microsoft-Visual-C++-Laufzeit und richtet die beiden mitgelieferten stable-diffusion.cpp-Engines für **Vulkan und CPU** ein. Auf dem Ziel-PC werden weder Rust, Cargo, Python, Node.js noch eine Browser-WebUI benötigt. Der Installer fordert einmalig Administratorrechte an, um Programm und Systemlaufzeit einzurichten. Die mitgelieferten Engines liegen geschützt neben dem Programm unter Program Files; optionale Engine-Updates (z. B. CUDA) werden bei Bedarf im lokalen Benutzerprofil abgelegt.

**Nur die KI-Modellgewichte bleiben getrennt:** Sie sind je nach Modell mehrere Gigabyte groß und haben unterschiedliche Lizenzbedingungen. Das gewünschte Modell wird nach der Installation direkt im Programm ausgewählt und heruntergeladen. NVIDIA-CUDA kann bei Bedarf später aus der Anwendung nachinstalliert werden; Vulkan und CPU sind bereits enthalten. Für Vulkan-Betrieb muss ein aktueller Grafiktreiber des jeweiligen GPU-Herstellers vorhanden sein. Auf PCs ohne nutzbares Vulkan kann die CPU-Engine verwendet werden.

> Die Bildgenerierung läuft lokal. Die optionale Web-Bildsuche sendet Suchbegriffe an die ausgewählten Bildanbieter.

## Screenshots

Die drei aktuellen PNG-Screenshots sind Bestandteil des Repositorys und dokumentieren die Oberfläche der 0.9.0-Reihe. Sie zeigen die drei zentralen Arbeitsbereiche:

<p align="center">
  <a href="docs/screenshots/SC1.png"><img src="docs/screenshots/SC1.png" alt="KI-Bildstudio Lokal – Studio mit Ideogram 4.6, Prompt und Ausgabe" width="32%" /></a>
  <a href="docs/screenshots/SC2.png"><img src="docs/screenshots/SC2.png" alt="KI-Bildstudio Lokal – hardwarebewusster Modellkatalog mit Ideogram 4.6" width="32%" /></a>
  <a href="docs/screenshots/SC3.png"><img src="docs/screenshots/SC3.png" alt="KI-Bildstudio Lokal – Stapelverarbeitung und Referenzbilder" width="32%" /></a>
</p>

Die Screenshots sind Projektansichten der Version 0.9.0. Sie sind keine Behauptung, dass jede gezeigte Modellinstallation bereits im Installer enthalten ist – Modellgewichte werden wegen Größe und Lizenz nach der Installation gezielt im Programm ausgewählt.

## Auf einen Blick

- **Native Desktop-App:** Oberfläche und Anwendungslogik laufen mit Slint und Rust – kein eingebettetes Browser-Frontend und kein Python-WebUI als Benutzeroberfläche.
- **RAM-bewusste lokale Bildverwaltung:** Ordner werden rekursiv indexiert; gespeichert werden Textmetadaten, Dateiinformationen, kompakte Bildmerkmale und kleine Vorschaubilder statt vollständiger Bildkopien in der Datenbank.
- **Web- und lokale Referenzsuche:** Bildquellen, Lizenzfilter, Vorschauen, Großansicht und Referenzübernahme sind in den Generierungsablauf eingebunden.
- **Stapelverarbeitung bis 50 Bilder:** gemeinsamer Prompt oder Einzelprompt pro Bild, Fortschritt, Abbruch und Option zum Überspringen bereits vorhandener Ergebnisse.
- **Hardwarebewusster Modellkatalog:** erkennt Arbeitsspeicher und Grafikadapter und blendet Modelle aus, deren hinterlegte Mindestanforderungen nicht zur erkannten Hardware passen.
- **Weniger doppelter Modell-Speicherplatz:** bereits vorhandene gemeinsame Modellkomponenten werden – wenn Dateisystem und Laufwerk es erlauben – per NTFS-Hardlink wiederverwendet.
- **Direkter Export:** JPG und SVG aus dem Studio, mit SVG-Vektorisierung über `vtracer`.


## Funktionen im Detail

### 1. Studio und Prompt-Steuerung

- Freie Prompt-Eingabe und separater Negativ-Prompt.
- Einsteiger-Kacheln für neue Motive, Schwarz-Weiß-Kolorierung, Fotorestauration, Logo/Vektor und Produktfotos.
- Verstellbare Studio-Teilung: der linke Steuerungsbereich und der rechte Vorschau-/Verlaufsbereich lassen sich per „◀ Schmaler" / „Breiter ▶" in 60-Pixel-Schritten anpassen; „Halbe Breite" teilt das Studio dynamisch mittig zur aktuellen Fensterbreite.
- Prompt-Zusätze für Fotorealismus, Kino-Licht, 35-mm-Film, Illustration, Architektur, Produktfotografie, Poster/Text und Vektor.
- Modellabhängige Prompt-Präfixe und spezielle Prompt-Aufbereitung für einzelne Modellfamilien.
- Generierungsstatus, Fortschritt und Abbruch.
- Bildverlauf mit Wiederherstellung von Prompt, Negativ-Prompt, Seed, Größe, Schritten und CFG-Wert.

### 2. Viele konkrete Generierungsoptionen

| Einstellung | Auswahl / Bereich |
|---|---|
| Bildformat | Quadrat 1:1, 16:9, 9:16, 4:3, 3:4, 16:8, Breitformat und Testformat |
| Varianten | 1, 2 oder 4 Bilder |
| Schritte | 1 bis 100 |
| CFG-Skala | 1,0 bis 15,0 in 0,1-Schritten |
| Seed | `-1` für zufällig oder eine feste Seed-Zahl |
| Schnellprofile | Turbo (8), Mittel (16), Detail (28) – als Startwerte, anschließend manuell anpassbar |
| Negativ-Prompt | Separates Eingabefeld |
| Referenzbilder | Mehrere aktive Referenzen, sofern das gewählte Modell diese Funktion unterstützt |

Die tatsächlich sinnvollen Werte hängen vom Modell ab. Die Profile sind praktische Ausgangswerte und keine Garantie, dass jedes Modell mit identischen Einstellungen gleich reagiert.

### 2a. Einstellungsbereich und persönliche Arbeitsumgebung

Die Anwendung lässt sich an den eigenen Rechner und Arbeitsablauf anpassen. Zu den dauerhaft speicherbaren Einstellungen gehören:

- **Modell-Speicherort:** frei wählbarer Ordner für Engine-Modelle und Gewichte; der Benutzer kann ihn später wieder ändern.
- **Ausgabeordner:** eigener Speicherort für generierte Bilder, der direkt aus der Anwendung geöffnet werden kann.
- **Lokaler Bildkatalog:** auswählbarer Stammordner für die rekursive Archivsuche und den SQLite-Index.
- **Rechen-Backend:** Automatik, Vulkan, NVIDIA CUDA 12 oder CPU – soweit Engine, Treiber und installierte Geräte dies unterstützen.
- **Suchvorgaben:** bevorzugte Bildquelle, Bildtyp, Seitenverhältnis und Standard-Trefferzahl (8/12/20).
- **Lizenzvorgabe:** optionaler Filter für kommerziell nutzbare und bearbeitbare Treffer, sofern die Quelle eine nachvollziehbare Lizenzangabe liefert.
- **Eigene Bildquellen:** mehrere benutzerdefinierte Webseiten sowie optionale Pexels- und Brave-API-Schlüssel. Schlüssel werden lokal in den Anwendungseinstellungen verwaltet und gehören nicht in öffentliche Screenshots, Logs oder Git-Commits.
- **Modellkatalog-Filter:** Suche nach Modellnamen und Auswahl nach bereits installiert, schnell oder referenzfähig.

Die vielen Optionen sind bewusst nach Arbeitsbereichen getrennt: Die Studio-Seite konzentriert sich auf Motiv und Generierung; Katalog, Stapel, Bildquellen und allgemeine Pfade haben eigene Bereiche.

### 3. Modellkatalog und Hardware-Erkennung

Der integrierte Katalog zeigt pro Modell unter anderem Zweck/Tag, geschätzte Downloadgröße, hinterlegten RAM-Richtwert, Lizenzhinweis, Geschwindigkeit und Referenzbild-Unterstützung. Er bietet Such- und Filtermöglichkeiten für schnelle Modelle, referenzfähige Modelle und bereits installierte Modelle.

Die aktuelle Katalogdefinition enthält unter anderem:

- FLUX.2 Klein 4B und 9B
- FLUX.3 Image Klein und Klein Base
- FLUX.3.1 Image Klein (ungestillte Variante ohne Inhaltsblockade, auch für NSFW-Motive)
- Z-Image Base, Z-Image-Turbo und eine Vektor/SVG-Variante
- Qwen-Image 2.1 (Turbo, Basis/GGUF und BF16-Workstationvariante)
- Qwen-Image-Edit-2511
- ERNIE-Image-Turbo und ERNIE-Image BF16
- Ideogram 4.0
- Ideogram 4.6 Dev (Q4_K_M) und 4.6 Dev Light (Q4_K_S, ab 8 GB VRAM): Precise-Edit-/Multi-Step-Editing, native 4K bis 2048×2048, verbesserte Typografie, Referenzbilder & Bildvorlagen
- MiniMax-H3-Image
- MOSS-Image Base und SFT

Die Modellgewichte werden nicht mitgeliefert. Sie werden bei ausdrücklicher Auswahl aus den jeweiligen Hersteller- bzw. Modell-Repositories geladen. Für jedes Modell gelten eigene Lizenz- und Nutzungsbedingungen; diese sind vor dem Download zu prüfen.

Unter Windows ermittelt die Anwendung den Arbeitsspeicher und den Grafikadapter über DXGI. Die automatische Backend-Empfehlung lautet derzeit:

- NVIDIA: CUDA 12
- AMD und Intel: Vulkan
- kein unterstützter dedizierter Grafikadapter: CPU-Fallback

Der Modellkatalog verwendet die in den Modelldefinitionen hinterlegten Mindest-RAM-Richtwerte (je nach Modell 8, 16, 24 oder 48 GB) und berücksichtigt einen kleinen Erkennungsspielraum. Das ist eine Vorauswahlhilfe, kein Leistungsversprechen: tatsächlicher Speicherbedarf und Geschwindigkeit hängen von Modell, Quantisierung, Auflösung, Backend, Treiber und gleichzeitig laufenden Programmen ab.

### 4. RAM- und Speicherplatz-Bewusstsein

KI-Bildstudio Lokal versucht, den Verwaltungs-Overhead bewusst klein zu halten:

- Die Benutzeroberfläche ist nativ mit Rust und Slint umgesetzt und benötigt keine Python-Umgebung oder separate Browseroberfläche.
- Die lokale Text-/Metadatensuche benötigt kein zusätzliches CLIP-, OCR- oder Bildbeschreibungsmodell.
- Beim Indexieren wird jeweils eine Bilddatei begrenzt dekodiert; Vorschaubilder werden verkleinert und als kleine Cache-Dateien abgelegt.
- SQLite speichert Pfad, Zeitstempel, Dateigröße, Textmetadaten und einen kompakten dHash-Wert – nicht die komplette Originalbilddatei.
- Gemeinsame Gewichtsdateien zwischen Modellen werden, wenn möglich, per NTFS-Hardlink geteilt. Das kann doppelten Speicherplatz auf demselben NTFS-Laufwerk vermeiden.

**Realistische Grenze:** Die Bildgenerierung selbst benötigt weiterhin den Speicher des gewählten KI-Modells. Ein großes Modell, hohe Auflösung oder mehrere Varianten können viel RAM und VRAM beanspruchen. „RAM-sparsam“ bezieht sich auf Programmoberfläche, Indexierung und Modellverwaltung – nicht darauf, dass große KI-Modelle ohne ausreichenden Arbeitsspeicher laufen.

### 5. Web-Bildersuche und Referenzen

Die Suche ist auf die Vorbereitung von Bildprompts und Referenzeingaben ausgerichtet. Verfügbare Quellen und Einstellungen:

- Wikimedia Commons und Openverse
- allgemeine Web-Bildsuche über DuckDuckGo als zusätzliche Quelle/Rückfall
- optional Pexels und Brave über eigene API-Schlüssel
- eigene Webseiten/URLs
- lokales Bildarchiv
- 8, 12 oder 20 Treffer
- Bildtypen: Foto/Real, Illustration/Kunst, Logo/Clipart, freigestellte/transparente Bilder und historisch/Schwarz-Weiß
- Seitenverhältnis: alle, Querformat, Hochformat oder Quadrat
- optionaler Filter für kommerziell nutzbare und bearbeitbare Bilder

Treffer werden nach Motiv, Titel, Tags, Kategorien und weiteren Metadaten bewertet. Die Galerie zeigt Miniaturen; ein Klick öffnet die Großansicht. Die Originaldatei wird bei Bedarf separat nachgeladen. Eine Referenz wird nur angeboten, wenn das gewählte Modell laut Katalog Referenzbilder unterstützt.

**Automatische Qualitätsprüfung der Treffer:** Vorschaubilder, die nicht erreichbar sind, werden automatisch aus der Galerie entfernt — angezeigt werden nur klickbare Treffer. Reichen die verfügbaren Treffer für die gewählte Anzahl nicht aus, startet die Suche bis zu zwei Nachschub-Runden mit weiterem Suchversatz (Wikimedia-Offset bzw. Openverse-Seite) und hängt neue Treffer ohne Duplikate an die Galerie an.

Öffentliche Bildanbieter können Rate-Limits, zeitweilige Ausfälle, tote Bildlinks oder unvollständige Metadaten liefern. Ein Suchtreffer ist deshalb nicht automatisch ein rechtlich oder technisch verwendbares Bild. Lizenzangaben müssen vor Weiterverwendung geprüft werden.

### 6. Lokaler Bilderkatalog und Ähnlichkeitssuche

Ein auswählbarer Bilderordner wird einschließlich Unterordnern indexiert. Die Textsuche wertet – soweit vorhanden – aus:

- Dateinamen und Namen der Unterordner
- EXIF-/TIFF-, IPTC-IIM-, XMP- und PNG-Textfelder
- gleichnamige Sidecar-Dateien wie TXT, MD, JSON, XMP und NFO

Der Index wird mit SQLite verwaltet. Unveränderte Dateien können anhand Dateigröße und Zeitstempeln übersprungen werden. Bei unvollständigen oder gesperrten Verzeichnissen werden vorhandene Einträge nicht vorschnell gelöscht.

Zusätzlich gibt es einen getrennten visuellen Ähnlichkeitsvergleich über dHash. Er vergleicht kompakte Bildmuster eines Referenzbildes mit dem lokalen Katalog.

**Wichtig:** Die Textsuche ist keine semantische Objekterkennung. Ein Bild ohne aussagekräftigen Dateinamen und ohne passende Textmetadaten kann nicht allein aufgrund seines sichtbaren Motivs gefunden werden. dHash findet ähnliche Bildmuster, versteht aber keine Objektbedeutung.

### 7. Stapelverarbeitung bis 50 Bilder

Der Bildstapel ist für wiederholbare lokale Bearbeitungsaufgaben gedacht:

- bis zu 50 Eingabebilder pro Stapel
- mehrere Dateien auswählen oder per Drag-and-drop hinzufügen
- ein gemeinsamer Prompt für alle Bilder oder ein eigener Prompt pro Bild
- gemeinsamer Negativ-Prompt
- Modellauswahl und Zielformat
- Schritte und CFG-Skala
- maximale Referenzpixelgröße von 512 bis 2048
- fertige Ergebnisse optional überspringen
- Fortschritt pro Datei und Abbruch des laufenden Stapels

Die Bilder werden nacheinander an das lokale Modell übergeben. So wird nicht versucht, 50 Originale gleichzeitig als KI-Eingabe im Speicher zu halten. Die benötigte Rechenzeit hängt von Modell, Eingabegröße und Hardware ab.

### 8. Ausgabe, Verlauf und Dateiformate

- Speicherung generierter Ergebnisse im frei wählbaren Ausgabeordner.
- JPG-Export aus dem Studio.
- SVG-Vektorisierung über `vtracer` für Motive, bei denen ein Vektor-Ergebnis sinnvoll ist.
- Bildverlauf mit Wiederherstellung wichtiger Erzeugungsparameter.
- Ausgabe- und Modellordner können in den Einstellungen geöffnet und geändert werden.

## Wo liegt der Unterschied zu anderen Bild-KI-Anwendungen?

Viele Einzelmerkmale gibt es auch in anderen Projekten: AUTOMATIC1111 bietet beispielsweise umfangreiche Einstellmöglichkeiten und Batch-Verarbeitung; Stability Matrix verwaltet viele unterschiedliche WebUIs, Modelle und gemeinsame Modellordner; InvokeAI bietet Canvas-, Workflow- und Galerie-Funktionen. Diese Projekte sind leistungsfähig und verfolgen jeweils einen anderen Schwerpunkt.

KI-Bildstudio Lokal versucht nicht, alle diese Systeme zu ersetzen. Der besondere Ansatz ist die **Kombination** aus einer nativen Windows-Oberfläche, einem hardwarebewussten Einzel-App-Modellkatalog, der integrierten Web-Referenzsuche, einem lokalen Metadaten-/dHash-Bildkatalog und einer direkt damit verbundenen Stapelverarbeitung. Der Anwender muss für diesen Kernablauf nicht zwischen einer Bildersuche, einem lokalen Archiv, einer Modellverwaltung und einer separaten WebUI wechseln.

Die Abgrenzung bezieht sich auf den Produktfokus und die Zusammenstellung der Funktionen – nicht auf die Behauptung, dass kein anderes Programm einzelne dieser Funktionen ebenfalls besitzt.

Weiterführende Projekte zum Vergleich:

- [AUTOMATIC1111 Stable Diffusion WebUI](https://github.com/AUTOMATIC1111/stable-diffusion-webui) – umfangreiche browserbasierte Oberfläche mit vielen Parametern, Erweiterungen und Batch-Verarbeitung.
- [Stability Matrix](https://github.com/LykosAI/StabilityMatrix) – Paketmanager und Inference-Oberfläche für viele unterschiedliche Bild-KI-Frontends und gemeinsame Modellressourcen.
- [InvokeAI](https://github.com/invoke-ai/InvokeAI) – lokal gehostete WebUI mit Unified Canvas, Workflows/Nodes und Galerie.
- [Rust Image Studio](https://github.com/hid276/rust-image-studio) – natives Rust-Bildstudio mit mehreren Bildmodi, Referenzen, Galerie und Job-Queue.
- [PixelCrush](https://github.com/torocruzand/PixelCrush) – leichtgewichtige Rust-/Slint-Anwendung mit lokalem Batch-Workflow, aber Schwerpunkt Bildkompression und Formatkonvertierung.

## Systemanforderungen

- Windows 10 oder Windows 11, 64 Bit
- Für den vorkompilierten Installer: keine Rust-Installation notwendig
- Für den Quellcode-Build: Rust stable mit MSVC-Ziel und Visual C++ Build Tools
- Für Bildgenerierung: ausreichend RAM/VRAM für das gewählte Modell und ein passendes GPU-Backend; CPU-Fallback ist verfügbar, aber meist deutlich langsamer
- Internet für den erstmaligen Modell-Download, optionale Web-Bildersuche und optionale CUDA-Engine-Installation
- Bei integrierten Grafikeinheiten unter Vulkan kann bei sehr langen GPU-Berechnungen der Windows-Treiber-Timeout (Fehler 0x119, VIDEO_SCHEDULER_INTERNAL_ERROR) auslösen; Abhilfe ist ein erhöhter `TdrDelay` in der Windows-Registry (siehe Hilfe in der Anwendung, Kapitel Hardware)

## Installation für Anwender

Nach erfolgreichem GitHub-Release stehen die Pakete direkt bereit: **[Setup-Installer herunterladen](https://github.com/BytebeatFlux/KI-Bildstudio-Lokal/releases/latest/download/KI-Bildstudio-Lokal-Setup-0.9.0-x64.exe)** · **[Portable ZIP herunterladen](https://github.com/BytebeatFlux/KI-Bildstudio-Lokal/releases/latest/download/KI-Bildstudio-Lokal-Portable-0.9.0-x64.zip)** · [SHA-256](https://github.com/BytebeatFlux/KI-Bildstudio-Lokal/releases/latest/download/SHA256SUMS.txt). Die [Release-Übersicht](https://github.com/BytebeatFlux/KI-Bildstudio-Lokal/releases) enthält ältere Versionen.

1. **Setup-Installer:** `KI-Bildstudio-Lokal-Setup-<Version>-x64.exe`
2. **Portable ZIP:** `KI-Bildstudio-Lokal-Portable-<Version>-x64.zip` (entpacken und `START-PORTABLE.cmd` ausführen; Runtime und Engines sind enthalten).

Der Setup-Installer enthält das Programm, die Microsoft-Visual-C++-Laufzeit sowie die stable-diffusion.cpp-Engines für Vulkan und CPU. Für die portable ZIP sind dieselben Komponenten enthalten. Modellgewichte werden wegen ihrer Größe und unterschiedlichen Lizenzen nicht mitgeliefert; sie werden nach der Installation gezielt im Programm ausgewählt und heruntergeladen. Die optionale CUDA-Engine kann ebenfalls im Programm nachinstalliert werden.

**Hinweis zu Windows SmartScreen:** Für dieses Paket ist derzeit kein kostenpflichtiges Code-Signing-Zertifikat und keine digitale Herausgebersignatur konfiguriert. Windows kann beim ersten Start deshalb eine Sicherheitswarnung anzeigen. Prüfe Downloads und SHA-256-Prüfsummen ausschließlich über das offizielle Repository bzw. den dazugehörigen Release.

## Aus dem Quellcode starten

PowerShell öffnen und wie in den Projektanleitungen bei `C:\` beginnen:

```powershell
cd\
Set-ExecutionPolicy -Scope Process Bypass -Force
Set-Location 'C:\KI\KI-Bildstudio-Lokal'
```

Danach ausführen:

```powershell
.\PRUEFE-VORAUSSETZUNGEN.ps1
.\PRUEFE-QUELLCODE.ps1
cargo run --locked
```

Das Prüfskript erzeugt beim ersten Lauf eine `Cargo.lock`, wenn noch keine vorhanden ist, und führt `cargo check --locked` sowie `cargo test --locked` aus. Für diese erste Abhängigkeitsauflösung ist eine Verbindung zu crates.io notwendig.

## Installer selbst bauen

Voraussetzungen für den Quellcode-/Installer-Build: Rust stable/MSVC, Visual C++ Build Tools und Inno Setup 6. Der Build lädt die gepinnten CPU-/Vulkan-Enginepakete und das offizielle Microsoft-VC++-Redistributable herunter; Engine-Archive werden per SHA-256, das Microsoft-Paket per Authenticode geprüft.

```powershell
cd\
Set-Location '<Projektordner>'
.\Build-Release.cmd
```

Das Skript löst bei fehlender oder zur Projektversion unpassender `Cargo.lock` die Abhängigkeiten über den verfügbaren crates.io-Index auf. Danach führt es Compiler- und Regressionstests aus, erstellt den Release-Build, baut den Inno-Setup-Installer, erzeugt zusätzlich eine portable ZIP und schreibt SHA-256-Prüfsummen nach `dist\SHA256SUMS.txt`. Eine erfolgreich getestete `Cargo.lock` sollte beim Repository-Update mit eingecheckt werden, damit Folge-Builds dieselben Abhängigkeiten verwenden.

## GitHub Release erstellen

Der Workflow [`.github/workflows/release-windows.yml`](.github/workflows/release-windows.yml) prüft Pull Requests gegen `main` mit einem vollständigen Windows-x64-Build einschließlich Tests und Installer. Bei einem passenden `v*`-Tag veröffentlicht er Installer, portable ZIP und Prüfsummen als GitHub Release.

Für Version 0.9.0 wird zuerst der bereits vorbereitete Branch `release/v0.9.0-native-rust-slint` ausgecheckt. Die drei Screenshots sind bereits in `docs/screenshots/` enthalten; das Prüfskript kontrolliert nur Signaturen und SHA-256-Werte.

```powershell
cd\
Set-ExecutionPolicy -Scope Process Bypass -Force
$Repo = 'C:\KI\KI-Bildstudio-Lokal'
Set-Location $Repo
git fetch origin
$Branch = 'release/v0.9.0-native-rust-slint'
if (git branch --list $Branch) {
    git switch $Branch
} else {
    git switch --track -c $Branch "origin/$Branch"
}

.\scripts\migrate-existing-repo.ps1
.\scripts\add-github-screenshots.ps1
.\PRUEFE-VORAUSSETZUNGEN.ps1
.\PRUEFE-QUELLCODE.ps1

git status
git diff --check
git add -A
git commit -m "Update KI-Bildstudio Lokal to native Rust/Slint 0.9.0"
git push -u origin release/v0.9.0-native-rust-slint
```

Danach auf GitHub einen Pull Request des Branches gegen `main` öffnen. Erst nach erfolgreicher Windows-CI und Merge des Pull Requests wird der Tag `v0.9.0` auf `main` gesetzt und gepusht. Der Release-Workflow erstellt keine Release-Dateien, wenn Compilerprüfung, Tests, Release-Build oder Inno-Setup-Build fehlschlagen.

## Datenschutz und Lizenz

Die Bildgenerierung läuft über die lokale Engine. Die optionale Websuche übermittelt Suchbegriffe an die jeweils aktivierten externen Suchdienste. Der lokale Bildkatalog bleibt auf dem Rechner. API-Schlüssel für optionale Anbieter werden in den lokalen Anwendungseinstellungen verwaltet und sollten nicht in Screenshots oder öffentlichen Logs offengelegt werden.

Der Anwendungscode steht unter **Apache License 2.0** (siehe [`LICENSE`](LICENSE)). Engine, Modellgewichte, LoRAs und ergänzende Dateien können abweichenden Lizenzen und Nutzungsbedingungen unterliegen. Maßgeblich sind die jeweiligen Originalquellen; siehe auch [`NOTICE`](NOTICE).

---

**Bytebeat Flux Software** · KI-Bildstudio Lokal · Native Windows-Anwendung in Rust und Slint.
