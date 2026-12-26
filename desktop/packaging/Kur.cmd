@echo off
setlocal DisableDelayedExpansion
set "PS=%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe"
set "OPT="
set "NOWAIT="
set "CLI=1"
set "GUI=1"
:args
if "%~1"=="" goto run
if /I "%~1"=="-NoWait" (set "NOWAIT=1"& shift& goto args)
if /I "%~1"=="-CliOnly" (set "GUI="& set "OPT=%OPT% -CliOnly"& shift& goto args)
if /I "%~1"=="-DesktopOnly" (set "CLI="& set "OPT=%OPT% -DesktopOnly"& shift& goto args)
set "RC=2"
echo Gecersiz secenek. -NoWait -CliOnly -DesktopOnly
goto result
:run
if not defined CLI if not defined GUI goto conflict
if not exist "%PS%" goto missing
if not exist "%~dp0install-windows.ps1" goto missing
"%PS%" -NoLogo -NoProfile -NonInteractive -File "%~dp0install-windows.ps1" -NoWait %OPT%
set "RC=%ERRORLEVEL%"
if not "%RC%"=="0" goto result
if defined CLI if not exist "%LOCALAPPDATA%\Programs\Huddlemux CLI\bin\huddlemux.exe" goto incomplete
if defined GUI if not exist "%LOCALAPPDATA%\Programs\Huddlemux Desktop\huddlemux-desktop.exe" goto incomplete
if not exist "%SystemRoot%\System32\fc.exe" goto incomplete
if defined CLI (
 "%SystemRoot%\System32\fc.exe" "%~dp0huddlemux.exe" "%LOCALAPPDATA%\Programs\Huddlemux CLI\bin\huddlemux.exe" >nul
 if errorlevel 1 goto incomplete
)
if defined GUI (
 "%SystemRoot%\System32\fc.exe" "%~dp0huddlemux-desktop.exe" "%LOCALAPPDATA%\Programs\Huddlemux Desktop\huddlemux-desktop.exe" >nul
 if errorlevel 1 goto incomplete
)
goto result
:conflict
echo -CliOnly ve -DesktopOnly birlikte kullanilamaz.
set "RC=2"
goto result
:incomplete
echo Kurulu dosyalar paketle dogrulanamadi. Tumunu ayikla veya normal kurucuyu kullan.
set "RC=4"
goto result
:missing
echo Sistem PowerShell veya install-windows.ps1 bulunamadi. Once Tumunu ayikla.
set "RC=3"
:result
if not "%RC%"=="0" (
 echo Kurulum durdu. Kod %RC%. Eksik pakette Tumunu ayikla.
 echo Ilke engeli varsa Huddlemux-Setup-0.22.0-x64.exe kullan veya huddlemux-desktop.exe ac.
 echo Tani.cmd ile salt okunur denetim yapabilirsin.
) else (
 echo Kurulum tamamlandi.
 if defined CLI echo Yeni terminalde huddlemux --version calistir.
)
if not "%RC%"=="0" call :failure
if not "%RC%"=="0" if not defined NOWAIT if not defined CI pause
exit /b %RC%
:failure
set "LOGDIR=%LOCALAPPDATA%\Huddlemux\Logs"
if not defined LOCALAPPDATA goto fallback
if not exist "%LOGDIR%\" mkdir "%LOGDIR%" 2>nul
(echo stage=launcher result=%RC%) 2>nul >"%LOGDIR%\launcher.log" && goto logged
:fallback
if not defined TEMP exit /b
set "LOGDIR=%TEMP%\Huddlemux-Logs"
if not exist "%LOGDIR%\" mkdir "%LOGDIR%" 2>nul
(echo stage=launcher result=%RC%) 2>nul >"%LOGDIR%\launcher.log" || exit /b
:logged
echo Tani kaydi: "%LOGDIR%\launcher.log"
exit /b %RC%
