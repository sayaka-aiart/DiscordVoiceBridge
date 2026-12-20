@echo off
cd /d "%~dp0"
call npm run build || exit /b 1
call npm run demo -- --open
pause
