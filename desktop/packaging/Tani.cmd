@echo off
setlocal DisableDelayedExpansion
echo Salt okunur denetim. Kisisel dosya yollarini paylasmadan once gizle.
for %%F in (huddlemux.exe huddlemux-desktop.exe install-windows.ps1 Kur.cmd) do (
 if exist "%~dp0%%F" (echo OK %%F) else (echo Eksik %%F)
)
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command "$PSVersionTable.PSVersion; Get-ExecutionPolicy -List"
if exist "%~dp0huddlemux.exe" "%~dp0huddlemux.exe" doctor --json
if exist "%LOCALAPPDATA%\Huddlemux\Logs\setup.log" type "%LOCALAPPDATA%\Huddlemux\Logs\setup.log"
if exist "%LOCALAPPDATA%\Huddlemux\Logs\desktop.log" "%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command "Get-Content -Encoding UTF8 -LiteralPath (Join-Path $env:LOCALAPPDATA 'Huddlemux\Logs\desktop.log')"
if /I not "%~1"=="-NoWait" pause
