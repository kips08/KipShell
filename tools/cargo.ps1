# Runs cargo inside c-rust/ even from a shell opened before rustup was installed.
# Usage: tools/cargo.ps1 test   |   tools/cargo.ps1 build --release
$env:Path = [Environment]::GetEnvironmentVariable('Path', 'User') + ';' + $env:Path
Push-Location (Join-Path $PSScriptRoot '..\c-rust')
# SQLite: Windows' own winsqlite3.dll (the GNU toolchain has no C compiler for rusqlite's bundled
# build). ld links a DLL directly; the name it looks for is sqlite3, and the exe ends up importing
# winsqlite3.dll by its export name, so the copy is only a link input, never shipped.
$link = Join-Path $PSScriptRoot '..\c-rust\target\sqlite-link'
if (-not (Test-Path "$link\sqlite3.dll")) {
  New-Item -ItemType Directory -Force $link | Out-Null
  Copy-Item "$env:WINDIR\System32\winsqlite3.dll" "$link\sqlite3.dll"
}
$env:SQLITE3_LIB_DIR = (Resolve-Path $link).Path
try { cargo @args; exit $LASTEXITCODE } finally { Pop-Location }
