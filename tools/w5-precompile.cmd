@echo off
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0bin\precompile.ps1" %*
set "rc=%ERRORLEVEL%"
pause
exit /b %rc%
