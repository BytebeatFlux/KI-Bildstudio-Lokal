# Release-Checkliste – KI-Bildstudio Lokal 0.7.8

## Vor dem Commit

- [ ] Projektdateien aus diesem Update in den bestehenden lokalen Git-Checkout übernehmen (den Ordner `.git` nicht überschreiben oder löschen).
- [ ] Prüfen, dass `docs/screenshots/SC1.png`, `SC2.png` und `SC3.png` vorhanden sind (im Updatepaket bereits enthalten).
- [ ] `scripts/migrate-existing-repo.ps1` nach Sichtung der angezeigten Altstruktur ausführen.
- [ ] `scripts/add-github-screenshots.ps1` zur PNG-Signatur- und SHA-256-Kontrolle ausführen (die drei bestätigten Screenshots sind bereits enthalten).
- [ ] `PRUEFE-VORAUSSETZUNGEN.ps1` ausführen.
- [ ] `PRUEFE-QUELLCODE.ps1` ausführen; `cargo check --locked` und `cargo test --locked` müssen erfolgreich sein.
- [ ] Die erzeugte und erfolgreich getestete `Cargo.lock` in Git aufnehmen.
- [ ] `git status` und `git diff --stat` prüfen; keine API-Schlüssel, Modellgewichte, Benutzerkonfigurationen, `target/` oder `dist/` committen.

## Installer lokal bauen (optional)

- [ ] Inno Setup 6 installieren.
- [ ] `Build-Release.cmd` starten.
- [ ] Im Ordner `dist/` müssen diese Dateien liegen:
  - `KI-Bildstudio-Lokal-Setup-0.7.8-x64.exe`
  - `KI-Bildstudio-Lokal-Portable-0.7.8-x64.zip`
  - `SHA256SUMS.txt`
- [ ] Installer auf einem Windows-x64-System ohne Rust-Entwicklungsumgebung testen.

## GitHub Release

- [ ] Den vorbereiteten Branch `release/v0.7.8-native-rust-slint` pushen und einen Pull Request gegen `main` öffnen.
- [ ] Windows-CI auf dem Pull Request erfolgreich abschließen und den PR prüfen/mergen.
- [ ] Erst nach bestandenen Tests den Tag `v0.7.8` setzen und pushen.
- [ ] Workflow `Windows Build, Tests & Installer` in GitHub Actions abwarten und Status prüfen.
- [ ] Den automatisch erstellten Release-Eintrag und beide Downloads testen.
- [ ] Beschreibung, Screenshots, Lizenzhinweise und SHA-256-Datei auf der Repository-Seite kontrollieren.

## Paketumfang und Modellgewichte

Der Installer enthält nur das Programm, Dokumentation und Lizenzinformationen. Engine und Modellgewichte werden nicht mitgeliefert; sie werden in der Anwendung bei Bedarf separat geladen. Das hält das Installationspaket klein und vermeidet, dass Gewichte mit unterschiedlichen Drittanbieter-Lizenzen pauschal weiterverteilt werden.
