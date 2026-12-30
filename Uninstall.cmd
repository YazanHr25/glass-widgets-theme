@echo off
set "S=%~dp0files\uninstall.ps1"
if not exist "%S%" set "S=%~dp0uninstall.ps1"
cd /d "%TEMP%"
powershell -NoProfile -ExecutionPolicy Bypass -File "%S%"
pause
