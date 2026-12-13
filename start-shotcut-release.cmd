@echo off
setlocal EnableExtensions DisableDelayedExpansion
set "_SHOTCUT_PUSHED="
pushd "%~dp0"
if errorlevel 1 goto root_failed
set "_SHOTCUT_PUSHED=1"
if not exist "target\release\shotcut.exe" goto exe_failed
if exist "target\release\shotcut.exe\" goto exe_failed
set "_SHOTCUT_WINGET_BIN=%LOCALAPPDATA%\Microsoft\WinGet\Packages\Gyan.FFmpeg_Microsoft.Winget.Source_8wekyb3d8bbwe\ffmpeg-9.0.1-full_build\bin"
rem Explicit overrides never fall back. Discovery changes only this process.
if defined FFMPEG_PATH goto validate_ffmpeg
if exist "tools\ffmpeg\bin\ffmpeg.exe" if not exist "tools\ffmpeg\bin\ffmpeg.exe\" set "FFMPEG_PATH=%CD%\tools\ffmpeg\bin\ffmpeg.exe"
if defined FFMPEG_PATH goto validate_ffmpeg
for %%I in (ffmpeg.exe) do set "FFMPEG_PATH=%%~$PATH:I"
if defined FFMPEG_PATH goto validate_ffmpeg
if defined LOCALAPPDATA if exist "%_SHOTCUT_WINGET_BIN%\ffmpeg.exe" set "FFMPEG_PATH=%_SHOTCUT_WINGET_BIN%\ffmpeg.exe"
:validate_ffmpeg
if not defined FFMPEG_PATH goto ffmpeg_missing
if not exist "%FFMPEG_PATH%" goto ffmpeg_invalid
if exist "%FFMPEG_PATH%\" goto ffmpeg_invalid
if defined FFPROBE_PATH goto validate_ffprobe
if exist "tools\ffmpeg\bin\ffprobe.exe" if not exist "tools\ffmpeg\bin\ffprobe.exe\" set "FFPROBE_PATH=%CD%\tools\ffmpeg\bin\ffprobe.exe"
if defined FFPROBE_PATH goto validate_ffprobe
for %%I in (ffprobe.exe) do set "FFPROBE_PATH=%%~$PATH:I"
if defined FFPROBE_PATH goto validate_ffprobe
if defined LOCALAPPDATA if exist "%_SHOTCUT_WINGET_BIN%\ffprobe.exe" set "FFPROBE_PATH=%_SHOTCUT_WINGET_BIN%\ffprobe.exe"
:validate_ffprobe
if not defined FFPROBE_PATH goto ffprobe_missing
if not exist "%FFPROBE_PATH%" goto ffprobe_invalid
if exist "%FFPROBE_PATH%\" goto ffprobe_invalid
rem Direct invocation is synchronous in a batch file. Do not use START.
"target\release\shotcut.exe"
set "_SHOTCUT_EXIT=%errorlevel%"
if not "%_SHOTCUT_EXIT%"=="0" >&2 echo ERROR: Shotcut exited with code %_SHOTCUT_EXIT%.
popd
endlocal & exit /b %_SHOTCUT_EXIT%
:root_failed
>&2 echo ERROR: Cannot enter the checkout folder containing this launcher.
goto failed
:exe_failed
>&2 echo ERROR: Missing local release build: "%CD%\target\release\shotcut.exe"
>&2 echo This launcher does not build or download anything. Supply a validated local build first.
goto failed
:ffmpeg_missing
>&2 echo ERROR: ffmpeg.exe not found. Use tools\ffmpeg\bin, PATH, or FFMPEG_PATH.
goto failed
:ffmpeg_invalid
>&2 echo ERROR: FFMPEG_PATH must name an existing executable file, not a folder. No fallback used.
>&2 set FFMPEG_PATH
goto failed
:ffprobe_missing
>&2 echo ERROR: ffprobe.exe not found. Use tools\ffmpeg\bin, PATH, or FFPROBE_PATH.
goto failed
:ffprobe_invalid
>&2 echo ERROR: FFPROBE_PATH must name an existing executable file, not a folder. No fallback used.
>&2 set FFPROBE_PATH
goto failed
:failed
>&2 echo Run start-shotcut-release.cmd from an open terminal to keep this error visible. No pause is used.
if defined _SHOTCUT_PUSHED popd
endlocal & exit /b 1
