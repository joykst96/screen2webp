@echo off
rem Double-click launcher: no console window, so the console is not recorded. Arguments pass through.
rem Runs the Rust build if it exists (cargo build --release), otherwise the Python version.
if not exist "%~dp0target\release\screen2webp.exe" goto py
start "" "%~dp0target\release\screen2webp.exe" %*
goto :eof
:py
start "" uvw run --gui-script "%~dp0screen2webp.py" %*
