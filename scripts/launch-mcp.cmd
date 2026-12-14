@echo off
pushd "%~dp0" || exit /b 1
start "" "%~dp0Noctave Lab.exe" --mcp %*
popd
