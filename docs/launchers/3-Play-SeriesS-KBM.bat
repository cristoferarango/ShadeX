﻿@echo off
setlocal
title ShadeX - Series S (Keyboard + Mouse)
set "SHADEX_ROOT=%~dp0"
if "%SHADEX_ROOT:~-1%"=="\" set "SHADEX_ROOT=%SHADEX_ROOT:~0,-1%"

if not exist "%SHADEX_ROOT%\game-dir.txt" (
    echo ERROR: game-dir.txt not found!
    echo Please run 1-Select-Game-Folder.bat first to choose your game folder.
    pause
    exit /b 1
)

rem game-dir.txt is UTF-8 (written by 1-Select-Game-Folder.bat): read it with code page 65001, then restore.
set "SHADEX_OLD_CP="
for /f "tokens=2 delims=:." %%c in ('chcp') do set /a "SHADEX_OLD_CP=%%c"
chcp 65001 >nul
set /p "SHADEX_GAME_DIR="<"%SHADEX_ROOT%\game-dir.txt"
if defined SHADEX_OLD_CP chcp %SHADEX_OLD_CP% >nul
set "SHADEX_GAME_DIR=%SHADEX_GAME_DIR:"=%"
if "%SHADEX_GAME_DIR:~-1%"=="\" set "SHADEX_GAME_DIR=%SHADEX_GAME_DIR:~0,-1%"
set "SHADEX_GAME_EXE=%SHADEX_GAME_DIR%\game_scarlett_master.exe"

if not exist "%SHADEX_GAME_EXE%" (
    echo ERROR: game_scarlett_master.exe not found at:
    echo   %SHADEX_GAME_EXE%
    echo Please re-run 1-Select-Game-Folder.bat and pick the correct folder.
    pause
    exit /b 1
)

if not exist "%SHADEX_ROOT%\cache" mkdir "%SHADEX_ROOT%\cache"
if not exist "%SHADEX_ROOT%\data" mkdir "%SHADEX_ROOT%\data"
if not exist "%SHADEX_ROOT%\logs" mkdir "%SHADEX_ROOT%\logs"
if not exist "%SHADEX_ROOT%\mods" mkdir "%SHADEX_ROOT%\mods"

set "SHADEX_CACHE_DIR=%SHADEX_ROOT%\cache"
set "SHADEX_DATA_DIR=%SHADEX_ROOT%\data"
set "SHADEX_DLSS_PATH=%SHADEX_ROOT%\bin\dlss"
set "SHADEX_FSR_PATH=%SHADEX_ROOT%\bin\fsr"
set "SHADEX_SHADER_REPLACE=%SHADEX_ROOT%\bin\shader-replace"
set "SHADEX_CONTROLS=mnk"
set "SHADEX_CONTROLS_INI=%SHADEX_ROOT%\controls.ini"
set "SHADEX_PROMPTS=keys"
set "SHADEX_MOUSE_CAMERA=direct"
set "SHADEX_KEYBOARD_DRIVING=1"
set "SHADEX_VEHICLE_AUTO_CENTER=0"
set "SHADEX_DISPLAY_MODE=borderless"
set "SHADEX_PRELOAD_THREADS=high"

echo Starting ShadeX (Series S, Keyboard + Mouse)...
echo Game:     %SHADEX_GAME_DIR%
echo Mode:     Keyboard + Mouse (PC key prompts, direct 1:1 mouse, keyboard driving)
echo Data:     %SHADEX_DATA_DIR%
echo Cache:    %SHADEX_CACHE_DIR%
echo In-game:  F10 = Settings, F9 = Overlay, F7 = 1st-Person, Alt+Enter = Fullscreen
echo.

pushd "%SHADEX_ROOT%"
powershell.exe -NoProfile -ExecutionPolicy Bypass -Command "$log = Join-Path (Join-Path $env:SHADEX_ROOT 'logs') ('shadex-seriess-kbm-{0:yyyyMMdd-HHmmss}.log' -f (Get-Date)); Write-Host ('Log: ' + $log); & (Join-Path $env:SHADEX_ROOT 'bin\shadex.exe') run $env:SHADEX_GAME_EXE --console series-s --execute 2>&1 | Tee-Object -LiteralPath $log; exit $LASTEXITCODE"
set "RC=%ERRORLEVEL%"
popd
if not "%RC%"=="0" (
    echo.
    echo ShadeX ended with code %RC%. Bundling the logs for a bug report:
    "%SHADEX_ROOT%\bin\shadex.exe" zip-logs
    echo Attach the zip named above to your report. Review it for personal information first.
    pause
)
exit /b %RC%