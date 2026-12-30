@echo off
cd /d "%TEMP%"
"%~dp0utility-widgets.exe" --remove
if errorlevel 1 (echo It did not work. Please send a picture of this window.) else del "%~dp0utility-widgets.exe"
pause
