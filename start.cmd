@echo off
cd /d "%~dp0"
if not exist .env (
  copy .env.example .env >nul
  start /wait "" notepad.exe .env
)
call npm run build || exit /b 1
call npm start -- --open
pause
