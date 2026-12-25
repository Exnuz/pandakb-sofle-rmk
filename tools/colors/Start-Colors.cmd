@echo off
setlocal
where py >nul 2>nul
if not errorlevel 1 (
    py -3 "%~dp0serve.py" %*
    exit /b
)
where python >nul 2>nul
if not errorlevel 1 (
    python "%~dp0serve.py" %*
    exit /b
)
echo Install Python 3.11 or newer from python.org, then run this launcher again.
exit /b 1
