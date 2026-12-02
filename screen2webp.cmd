@echo off
rem Double-click launcher: runs without a console window so the console is not recorded. Arguments pass through.
start "" uvw run --gui-script "%~dp0screen2webp.py" %*
