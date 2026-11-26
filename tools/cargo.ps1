# Runs cargo inside c-rust/ even from a shell opened before rustup was installed.
# Usage: tools/cargo.ps1 test   |   tools/cargo.ps1 build --release
$env:Path = [Environment]::GetEnvironmentVariable('Path', 'User') + ';' + $env:Path
Push-Location (Join-Path $PSScriptRoot '..\c-rust')
try { cargo @args; exit $LASTEXITCODE } finally { Pop-Location }
