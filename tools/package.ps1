# Builds a MotionNotch release into dist\ (same shape as the other Motion apps):
#   MotionNotch-v<version>-windows-x64.zip   the app, manifest, icon, README, notices
#   MotionNotch.exe, motion-app.json, motion-notch.png, README.txt, THIRD-PARTY-NOTICES.txt,
#   SHA256SUMS.txt, and catalogue-entry.json (from motion-app.json, with the zip's size
#   and SHA-256, ready for the Motion catalogue).
# The version comes from Cargo.toml (motion-app.json must match: the tests check it).
#   .\tools\package.ps1
# Nothing is uploaded or published: that's a separate, manual step.

$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$dist = Join-Path (Get-Location) 'dist'
# Not target\release: your own MotionNotch usually runs from there, so its .exe is locked.
$build = Join-Path (Get-Location) 'target\package'
$zipName = "MotionNotch-v$version-windows-x64.zip"
Write-Host "Packaging MotionNotch $version"

$running = Get-Process MotionNotch -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$dist\*" }
if ($running) { throw "MotionNotch is running from dist\. Close it first." }
New-Item -ItemType Directory -Force $dist | Out-Null

# Keep this PC's folder names (and user name) out of the .exe.
$env:RUSTFLAGS = "--remap-path-prefix=$([Environment]::GetFolderPath('UserProfile'))=~"

# cargo prints progress on stderr: don't let PowerShell treat that as an error.
$ErrorActionPreference = 'Continue'
cargo test --locked --release --workspace --target-dir $build 2>&1 | ForEach-Object { "$_" } | Where-Object { $_ -match 'test result|^error' }
if ($LASTEXITCODE -ne 0) { throw "Tests failed: nothing was packaged." }
cargo build --locked --release --workspace --target-dir $build 2>&1 | ForEach-Object { "$_" } | Where-Object { $_ -match '^error|Finished' }
if ($LASTEXITCODE -ne 0) { throw "Build failed." }
Copy-Item motion-notch.png $dist -Force
if ($LASTEXITCODE -ne 0) { throw "Icon export failed." }
$ErrorActionPreference = 'Stop'

$older = Get-ChildItem $dist -File | Where-Object { $_.Name -like 'MotionNotch-v*-windows-x64.zip' -and $_.Name -ne $zipName }
if ($older) {
    New-Item -ItemType Directory -Force (Join-Path $dist 'previous') | Out-Null
    $older | Move-Item -Destination (Join-Path $dist 'previous') -Force
}

$utf8 = New-Object System.Text.UTF8Encoding $false
Copy-Item (Join-Path $build 'release/MotionNotch.exe'), motion-app.json $dist -Force
[IO.File]::WriteAllText((Join-Path $dist 'README.txt'), ([IO.File]::ReadAllText((Resolve-Path tools\release-readme.txt), $utf8)).Replace('{VERSION}', $version), $utf8)

# Third-party notices: every crate compiled into the exe (normal
# dependencies, Windows x64), with its declared licence. Our own crates and the
# shared Motion crates (no registry source) are left out.
$meta = cargo metadata --locked --format-version 1 --filter-platform x86_64-pc-windows-msvc 2>$null | Out-String | ConvertFrom-Json
if (!$meta) { throw "Cargo metadata unavailable" }
$packages = @{}; foreach ($p in $meta.packages) { $packages[$p.id] = $p }
$nodes = @{}; foreach ($n in $meta.resolve.nodes) { $nodes[$n.id] = $n }
$seen = @{}; $queue = New-Object System.Collections.Queue
foreach ($root in @('motion-notch')) { $queue.Enqueue(($meta.packages | Where-Object { $_.name -eq $root }).id) }
while ($queue.Count -gt 0) {
    $id = $queue.Dequeue()
    if ($seen.ContainsKey($id)) { continue }
    $seen[$id] = $true
    foreach ($d in $nodes[$id].deps) {
        if ($d.dep_kinds | Where-Object { $null -eq $_.kind }) { $queue.Enqueue($d.pkg) }
    }
}
$lines = @("MotionNotch $version - third-party software", '',
    'MotionNotch.exe includes the following open-source Rust crates.',
    'Each is used under the licence shown (as declared by the crate).',
    'Full licence texts: https://crates.io/crates/<name> or each crate''s repository.', '')
$crates = $seen.Keys | ForEach-Object { $packages[$_] } | Where-Object { $_.source } | Sort-Object name, version
foreach ($c in $crates) {
    $lines += "$($c.name) $($c.version)"
    $lines += "    Licence: $(if ($c.license) { $c.license } else { 'see repository' })"
    if ($c.repository) { $lines += "    $($c.repository)" }
}
[IO.File]::WriteAllLines((Join-Path $dist 'THIRD-PARTY-NOTICES.txt'), $lines, $utf8)

$files = @('MotionNotch.exe', 'motion-app.json', 'motion-notch.png', 'README.txt', 'THIRD-PARTY-NOTICES.txt')
$zip = Join-Path $dist $zipName
if (Test-Path $zip) { Remove-Item $zip }
Compress-Archive -Path ($files | ForEach-Object { Join-Path $dist $_ }) -DestinationPath $zip

$sums = foreach ($f in @($zipName, 'MotionNotch.exe')) { "$((Get-FileHash (Join-Path $dist $f) -Algorithm SHA256).Hash)  $f" }
[IO.File]::WriteAllLines((Join-Path $dist 'SHA256SUMS.txt'), $sums, $utf8)

# The catalogue entry, from the manifest, with this build's size and hash.
$m = [IO.File]::ReadAllText((Resolve-Path motion-app.json), $utf8) | ConvertFrom-Json
if ($m.version -ne $version) { throw "motion-app.json says $($m.version) but Cargo.toml says $version." }
$today = Get-Date -Format 'yyyy-MM-dd'
$repo = $m.homepage
$entry = [ordered]@{
    id              = $m.id
    name            = $m.name
    publisher       = $m.publisher
    category        = $m.category
    summary         = $m.summary
    description     = $m.description
    icon            = "icons/$($m.icon)"
    accent          = $m.accent
    homepage        = $repo
    min_hub_version = '0.1.0'
    latest          = [ordered]@{
        version   = $version
        released  = $today
        downloads = [ordered]@{
            'windows-x64' = [ordered]@{
                url        = "$repo/releases/download/v$version/$zipName"
                size       = (Get-Item $zip).Length
                sha256     = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
                executable = $m.executable
            }
        }
    }
    changelog       = @([ordered]@{ version = $version; date = $today; notes = @('Soloist-only media volume and direct MotionMusic scrubbing with position feedback, clock island and adaptive widgets.') })
    process_names   = @($m.process_names)
    settings_paths  = @($m.settings_paths)
}
[IO.File]::WriteAllText((Join-Path $dist 'catalogue-entry.json'), ($entry | ConvertTo-Json -Depth 8), $utf8)

Write-Host ""
Write-Host "Done: $dist"
Write-Host "Local unsigned preview. Catalogue URL is proposed only."
Get-ChildItem $dist -File | Format-Table Name, Length -AutoSize



