@echo off
rem ShadeX Launcher - ventana visual: detecta el monitor y los juegos y arranca.
rem Sin ventana de consola: wscript abre powershell oculto (ver bin\launcher.vbs).
start "" wscript.exe "%~dp0bin\launcher.vbs"
exit /b 0
