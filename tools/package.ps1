# Builds a MotionPlay release into dist\ (same shape as the other Motion apps):
#   MotionPlay.exe, README.txt, THIRD-PARTY-NOTICES.txt,
#   MotionPlay-v<version>-windows-x64.zip, SHA256SUMS.txt,
#   motion-play.png (catalogue icon) and catalogue-entry.json
#   (ready to paste into the Motion catalogue; size and SHA-256 filled in).
# The version comes from the workspace Cargo.toml. Run from anywhere:
#   .\tools\package.ps1
# Quit MotionPlay first if it's running from dist\ (the exe is replaced).

$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$dist = Join-Path (Get-Location) 'dist'
$zipName = "MotionPlay-v$version-windows-x64.zip"
Write-Host "Packaging MotionPlay $version"

$running = Get-Process MotionPlay -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$dist\*" }
if ($running) { throw "MotionPlay is running from dist\. Quit it from the tray first." }
New-Item -ItemType Directory -Force $dist | Out-Null

# cargo prints progress on stderr: don't let PowerShell treat that as an error.
$ErrorActionPreference = 'Continue'
cargo test --release 2>&1 | ForEach-Object { "$_" } | Where-Object { $_ -match 'test result|error' }
if ($LASTEXITCODE -ne 0) { throw "Tests failed: nothing was packaged." }
cargo build --release 2>&1 | ForEach-Object { "$_" } | Where-Object { $_ -match '^error|Finished' }
if ($LASTEXITCODE -ne 0) { throw "Build failed." }
cargo run --release -q -p motion-play --example icon_png -- (Join-Path $dist 'motion-play.png') 2>&1 | Out-Null
$ErrorActionPreference = 'Stop'

$older = Get-ChildItem $dist -Filter 'MotionPlay-v*-windows-x64.zip' | Where-Object { $_.Name -ne $zipName }
if ($older) {
    New-Item -ItemType Directory -Force (Join-Path $dist 'previous') | Out-Null
    $older | Move-Item -Destination (Join-Path $dist 'previous') -Force
}

$files = @('MotionPlay.exe')
foreach ($f in $files) { Copy-Item (Join-Path target\release $f) $dist -Force }
$utf8 = New-Object System.Text.UTF8Encoding $false
[IO.File]::WriteAllText((Join-Path $dist 'README.txt'), ([IO.File]::ReadAllText((Resolve-Path tools\release-readme.txt), $utf8)).Replace('{VERSION}', $version), $utf8)

# Third-party notices: every crate compiled into MotionPlay.exe (normal
# dependencies, Windows x64), with its declared licence. Our own crates are left out.
$meta = cargo metadata --format-version 1 --filter-platform x86_64-pc-windows-msvc 2>$null | Out-String | ConvertFrom-Json
$packages = @{}; foreach ($p in $meta.packages) { $packages[$p.id] = $p }
$nodes = @{}; foreach ($n in $meta.resolve.nodes) { $nodes[$n.id] = $n }
$seen = @{}; $queue = New-Object System.Collections.Queue
$queue.Enqueue(($meta.packages | Where-Object { $_.name -eq 'motion-play' }).id)
while ($queue.Count -gt 0) {
    $id = $queue.Dequeue()
    if ($seen.ContainsKey($id)) { continue }
    $seen[$id] = $true
    foreach ($d in $nodes[$id].deps) {
        if ($d.dep_kinds | Where-Object { $null -eq $_.kind }) { $queue.Enqueue($d.pkg) }
    }
}
$lines = @("MotionPlay $version - third-party software", '',
    'MotionPlay.exe includes the following open-source Rust crates (and SQLite, built into rusqlite).',
    'Each is used under the licence shown (as declared by the crate).',
    'Full licence texts: https://crates.io/crates/<name> or each crate''s repository.', '')
$crates = $seen.Keys | ForEach-Object { $packages[$_] } | Where-Object { $_.source } | Sort-Object name, version
foreach ($c in $crates) {
    $lines += "$($c.name) $($c.version)"
    $lines += "    Licence: $(if ($c.license) { $c.license } else { 'see repository' })"
    if ($c.repository) { $lines += "    $($c.repository)" }
}
[IO.File]::WriteAllLines((Join-Path $dist 'THIRD-PARTY-NOTICES.txt'), $lines, $utf8)

$zip = Join-Path $dist $zipName
if (Test-Path $zip) { Remove-Item $zip }
$inZip = ($files + @('README.txt', 'THIRD-PARTY-NOTICES.txt')) | ForEach-Object { Join-Path $dist $_ }
Compress-Archive -Path $inZip -DestinationPath $zip

$sums = foreach ($f in @($zipName) + $files) { "$((Get-FileHash (Join-Path $dist $f) -Algorithm SHA256).Hash)  $f" }
[IO.File]::WriteAllLines((Join-Path $dist 'SHA256SUMS.txt'), $sums, $utf8)

# The catalogue entry, with this build's size and hash.
$zipInfo = Get-Item $zip
$sha = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
$today = Get-Date -Format 'yyyy-MM-dd'
$entry = [IO.File]::ReadAllText((Resolve-Path tools\catalogue-entry.template.json), $utf8)
$entry = $entry.Replace('{VERSION}', $version).Replace('{DATE}', $today).Replace('{SIZE}', "$($zipInfo.Length)").Replace('{SHA256}', $sha)
[IO.File]::WriteAllText((Join-Path $dist 'catalogue-entry.json'), $entry, $utf8)

Write-Host ""
Write-Host "Done: $dist"
Get-ChildItem $dist -File | Format-Table Name, Length -AutoSize
Write-Host "To publish: create the Motion-Play GitHub repo, tag v$version, create the GitHub release and upload the zip"
Write-Host "(and the other files), sign it for MotionHub (motion-sign release ...), copy motion-play.png to the"
Write-Host "catalogue's icons\, and paste catalogue-entry.json into catalogue.json's apps list."
