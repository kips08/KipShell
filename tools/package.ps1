# Builds a KipShell release into dist\:
#   KipShell-Setup-<version>.exe   (Inno Setup 6/7 installer; skipped with a warning if ISCC is missing)
#   KipShell-<version>-portable.zip
#   SHA256SUMS.txt
#   tools/package.ps1 -Version 0.1.0 [-SkipBuild]
param(
    [Parameter(Mandatory)][string]$Version,
    [switch]$SkipBuild
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$dist = Join-Path $root 'dist'
$stage = Join-Path $dist 'stage'

$cargoVersion = (Select-String -Path (Join-Path $root 'c-rust\Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
if ($Version -ne $cargoVersion) { throw "Version $Version does not match c-rust/Cargo.toml ($cargoVersion)." }

if (-not $SkipBuild) {
    & (Join-Path $PSScriptRoot 'cargo.ps1') build --release
    if ($LASTEXITCODE) { throw "cargo build failed ($LASTEXITCODE)" }
}

if (Test-Path $dist) { Remove-Item $dist -Recurse -Force }
New-Item -ItemType Directory -Force (Join-Path $stage 'tools') | Out-Null
$release = Join-Path $root 'c-rust\target\release'
Copy-Item (Join-Path $release 'kipshell.exe'), (Join-Path $release 'kipshell-watchdog.exe') $stage
Copy-Item (Join-Path $root 'LICENSE') (Join-Path $stage 'LICENSE.txt')
Copy-Item (Join-Path $root 'tools\install-autostart.ps1'), (Join-Path $root 'tools\restore-taskbar.ps1'), (Join-Path $root 'installer\stop-kipshell.ps1') (Join-Path $stage 'tools')
& (Join-Path $PSScriptRoot 'third-party-notices.ps1') -Out (Join-Path $stage 'THIRD_PARTY_NOTICES.txt')

$zip = Join-Path $dist "KipShell-$Version-portable.zip"
# ZipFile, not Compress-Archive: Windows PowerShell 5.1's writes backslashes into entry names.
Add-Type -AssemblyName System.IO.Compression.FileSystem
[IO.Compression.ZipFile]::CreateFromDirectory($stage, $zip, [IO.Compression.CompressionLevel]::Optimal, $false)

# Inno Setup 6 or 7, newest first.
$iscc = @(
    (Get-Command iscc -ErrorAction SilentlyContinue).Source
    foreach ($base in $env:ProgramFiles, ${env:ProgramFiles(x86)}, "$env:LOCALAPPDATA\Programs") {
        if ($base) { Get-ChildItem (Join-Path $base 'Inno Setup *\ISCC.exe') -ErrorAction SilentlyContinue | Sort-Object FullName -Descending | ForEach-Object FullName }
    }
) | Where-Object { $_ } | Select-Object -First 1
if ($iscc) {
    & $iscc /Q "/DAppVersion=$Version" "/DStage=$stage" "/DOutDir=$dist" (Join-Path $root 'installer\kipshell.iss')
    if ($LASTEXITCODE) { throw "ISCC failed ($LASTEXITCODE)" }
} else {
    Write-Warning 'Inno Setup (ISCC.exe) not found: installer skipped, only the portable zip was made.'
}

Remove-Item $stage -Recurse -Force
Get-ChildItem $dist -File | Where-Object Name -ne 'SHA256SUMS.txt' | ForEach-Object {
    "$((Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower())  $($_.Name)"
} | Set-Content (Join-Path $dist 'SHA256SUMS.txt') -Encoding ascii
Get-ChildItem $dist | ForEach-Object { "{0,10:N0}  {1}" -f $_.Length, $_.Name }
