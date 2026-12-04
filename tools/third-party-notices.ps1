# Writes THIRD_PARTY_NOTICES.txt: every crate KipShell's Windows build depends on, its licence, and
# the licence texts the crate ships (their MIT/BSD terms require the notice with the binaries).
#   tools/third-party-notices.ps1 -Out dist\stage\THIRD_PARTY_NOTICES.txt
param([Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'
$env:Path = [Environment]::GetEnvironmentVariable('Path', 'User') + ';' + $env:Path

Push-Location (Join-Path $PSScriptRoot '..\c-rust')
try {
    $json = cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-gnu
    if ($LASTEXITCODE) { throw "cargo metadata failed ($LASTEXITCODE)" }
} finally { Pop-Location }
$meta = $json | ConvertFrom-Json
$used = @{}
foreach ($n in $meta.resolve.nodes) { $used[$n.id] = $true }
$crates = $meta.packages | Where-Object { $_.source -and $used[$_.id] } | Sort-Object name, version

$sb = [Text.StringBuilder]::new()
[void]$sb.AppendLine('KipShell includes the following third-party software, each under its own licence.')
[void]$sb.AppendLine('These licences cover only that software, not KipShell itself (see LICENSE.txt).')
[void]$sb.AppendLine()
foreach ($c in $crates) { [void]$sb.AppendLine("  $($c.name) $($c.version): $($c.license)") }
foreach ($c in $crates) {
    $dir = Split-Path $c.manifest_path
    $files = Get-ChildItem $dir -File | Where-Object { $_.Name -match '^(LICEN[CS]E|COPYING|NOTICE)' } | Sort-Object Name
    [void]$sb.AppendLine()
    [void]$sb.AppendLine(('=' * 78))
    [void]$sb.AppendLine("$($c.name) $($c.version) ($($c.license))")
    if ($c.repository) { [void]$sb.AppendLine($c.repository) }
    [void]$sb.AppendLine(('=' * 78))
    if (-not $files) { [void]$sb.AppendLine('(No licence file shipped with the crate; licence: ' + $c.license + ')') }
    foreach ($f in $files) {
        [void]$sb.AppendLine()
        [void]$sb.AppendLine("--- $($f.Name) ---")
        [void]$sb.AppendLine((Get-Content $f.FullName -Raw -Encoding UTF8).TrimEnd())
    }
}
New-Item -ItemType Directory -Force (Split-Path $Out) | Out-Null
[IO.File]::WriteAllText($Out, $sb.ToString(), [Text.UTF8Encoding]::new($false))
"$($crates.Count) crates -> $Out"
