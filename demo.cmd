@echo off
cd /d "%~dp0"
if not exist target\release\voice-link.exe call npm run build
call npm run demo -- --open
pause
