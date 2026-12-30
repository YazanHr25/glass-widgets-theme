@echo off
"%~dp0files\utility-widgets.exe" --setup light
if errorlevel 1 echo It did not work. Please send a picture of this window.
pause
