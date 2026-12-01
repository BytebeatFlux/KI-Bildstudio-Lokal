@echo off
setlocal
cd /d "%~dp0"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0PRUEFE-VORAUSSETZUNGEN.ps1"
pause
