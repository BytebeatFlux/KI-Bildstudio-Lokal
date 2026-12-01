@echo off
setlocal
cd /d "%~dp0"
echo.
echo KI BILDSTUDIO LOKAL - DEBUG START
echo Projekt: %CD%
echo.
if not exist "Cargo.toml" (
  echo [FEHLER] Cargo.toml fehlt im Projektordner. Bitte Projekt-ZIP direkt hier entpacken.
  pause
  exit /b 1
)
where cargo >nul 2>nul
if errorlevel 1 (
  echo [FEHLER] Cargo wurde nicht gefunden. Bitte Rust mit rustup installieren und PowerShell neu oeffnen.
  pause
  exit /b 1
)
if not exist "Cargo.lock" (
  echo Cargo-Abhaengigkeiten werden erstmals aufgeloest...
  cargo generate-lockfile
  if errorlevel 1 (
    echo [FEHLER] Cargo.lock konnte nicht erstellt werden. Internetverbindung und crates.io-Zugriff pruefen.
    pause
    exit /b 1
  )
)
cargo run --locked
set "RC=%ERRORLEVEL%"
if not "%RC%"=="0" (
  echo.
  echo [FEHLER] Start oder Kompilierung fehlgeschlagen. Bitte die erste Cargo-Fehlermeldung sichern.
  pause
)
exit /b %RC%
