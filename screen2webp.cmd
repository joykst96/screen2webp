@echo off
rem Double-click launcher: no console window, so the console is not recorded. Arguments pass through.
rem Needs the Rust build first: cargo build --release
if not exist "%~dp0target\release\screen2webp.exe" goto missing
start "" "%~dp0target\release\screen2webp.exe" %*
goto :eof
:missing
echo target\release\screen2webp.exe not found. Build it first: cargo build --release
pause
