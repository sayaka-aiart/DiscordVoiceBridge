@echo off
cd /d "%~dp0"
if not exist .env (
  copy .env.example .env >nul
  start /wait "" notepad.exe .env
)
if not exist target\release\voice-link.exe call npm run build
call npm start -- --open
pause
