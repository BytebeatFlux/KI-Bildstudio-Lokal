@echo off
setlocal
cd /d "%~dp0"
if errorlevel 1 (
  echo [FEHLER] Projektordner nicht gefunden.
  pause
  exit /b 1
)
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\build-release.ps1"
if errorlevel 1 (
  echo.
  echo [FEHLER] Release-Build oder Installer-Erstellung fehlgeschlagen.
  pause
  exit /b 1
)
echo.
echo FERTIG! Installer und portable ZIP befinden sich im Ordner dist.
explorer "%~dp0dist"
pause
