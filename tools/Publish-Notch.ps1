param([switch]$Publish)
$ErrorActionPreference = 'Stop'
function Invoke-Checked {
    $program = $args[0]
    $arguments = $args[1..($args.Count - 1)]
    & $program @arguments
    if ($LASTEXITCODE -ne 0) { throw "$program $arguments failed ($LASTEXITCODE)" }
}
$root = Split-Path (Split-Path $PSScriptRoot)
$dist = Join-Path $root 'MotionNotch/dist'
$sign = Join-Path $root 'MotionHub/target/release/motion-sign.exe'
$repo = 'MaybeMotion/Motion-Notch'
$catalogue = 'https://github.com/MaybeMotion/Motion-Catalogue.git'
$entry = Get-Content "$dist/catalogue-entry.json" -Raw -Encoding UTF8 | ConvertFrom-Json
$dl = $entry.latest.downloads.'windows-x64'
$tag = "v$($entry.latest.version)"
$name = "MotionNotch-$tag-windows-x64.zip"
$zip = "$dist/$name"
if ($entry.id -ne 'motion-notch' -or $tag -ne 'v0.1.6' -or $dl.url -cne "https://github.com/$repo/releases/download/$tag/$name" -or $dl.sha256 -ne '77500b2e5f33455ee63f23ab4b1301a0d1f600bc0af7fa09833001c62ed18079') { throw 'Unexpected release metadata' }
function Test-Package($file) {
    if ((Get-FileHash $file).Hash -ne $dl.sha256 -or (Get-Item $file).Length -ne $dl.size) {throw 'Release checksum or size mismatch'}
}
Test-Package $zip
$work = Join-Path $root "MotionNotch/target/publish-$([guid]::NewGuid())"
New-Item -ItemType Directory -Path $work | Out-Null
$cat = Join-Path $work 'catalogue'
if ($Publish) {
    $login = Invoke-Checked gh api user --jq .login
    if ($login -ne 'MaybeMotion') {throw 'Use the MaybeMotion GitHub account'}
    Invoke-Checked git clone --depth 1 --branch main $catalogue $cat
} else {
    $cat = Join-Path $root 'MotionCatalogue'
}
Invoke-Checked $sign verify "$cat/catalogue.json"
$data = Get-Content "$cat/catalogue.json" -Raw -Encoding UTF8 | ConvertFrom-Json
if ($data.schema -ne 1) {throw 'Unsupported catalogue schema'}
$dl | Add-Member signature "$($dl.url).minisig"
$existing = @($data.apps | Where-Object { $_.id -eq $entry.id })
if ($existing.Count -gt 1) {throw 'Duplicate MotionNotch entries'}
if ($existing.Count) {
    $app = $existing[0]
    if ([version]$app.latest.version -ge [version]$entry.latest.version) {throw 'This version or newer is already listed'}
    $app.latest = $entry.latest
    $app.changelog = @($entry.changelog) + @($app.changelog)
} elseif ($Publish) {
    throw 'Expected the existing MotionNotch listing'
} else {
    $data.apps += $entry
}
$data.generated = [datetime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ')
$out = if ($Publish) {$cat} else {$work}
$json = "$out/catalogue.json"
[IO.File]::WriteAllText($json, ($data | ConvertTo-Json -Depth 60), [Text.UTF8Encoding]::new($false))
New-Item -ItemType Directory -Path "$out/icons" -Force | Out-Null
Copy-Item "$dist/motion-notch.png" "$out/icons/motion-notch.png"
Expand-Archive -LiteralPath $zip -DestinationPath "$work/check"
if ((Get-FileHash "$work/check/MotionNotch.exe").Hash -ne (Get-FileHash "$dist/MotionNotch.exe").Hash) {throw 'Executable mismatch'}
if (!$Publish) {Write-Host "Local preview only $json"; return}
$repos = Invoke-Checked gh repo list MaybeMotion --limit 1000 --json name --jq '.[].name'
if ($repos -notcontains 'Motion-Notch') {
    Invoke-Checked gh repo create $repo --public --description 'Windows desktop notch for MotionHub'
}
if ((Invoke-Checked gh repo view $repo --json visibility --jq .visibility) -ne 'PUBLIC') {throw 'Public downloads required'}
$source = Join-Path $root 'MotionNotch'
$remote = "https://github.com/$repo.git"
$commit = Invoke-Checked git -C $source rev-parse HEAD
if (Invoke-Checked git -C $source status --porcelain) { throw 'Commit or review local source changes first' }
Invoke-Checked git -C $source fetch $remote main
$headTree = Invoke-Checked git -C $source rev-parse 'HEAD^{tree}'
$remoteTree = Invoke-Checked git -C $source rev-parse 'FETCH_HEAD^{tree}'
if ($headTree -eq $remoteTree) {
    $commit = Invoke-Checked git -C $source rev-parse FETCH_HEAD
} else {
    Invoke-Checked git -C $source push $remote HEAD:refs/heads/main
}
function Find-NotchRelease {
    $items = (Invoke-Checked gh api "repos/$repo/releases?per_page=100" | Out-String) | ConvertFrom-Json
    $found = @($items | Where-Object { $_.tag_name -eq $tag -or ($_.draft -and $_.name -eq "MotionNotch $tag") })
    if ($found.Count -gt 1) {throw "Multiple releases found for $tag"}
    if ($found.Count) {return $found[0]}
}
$release = Find-NotchRelease
if (!$release) {
    if (Test-Path "$zip.minisig") {throw "Signed ZIP already exists. Check GitHub drafts before creating another release."}
    Invoke-Checked $sign release $zip --url $dl.url
    Invoke-Checked $sign verify $zip
    Invoke-Checked gh release create $tag $zip "$zip.minisig" -R $repo --target $commit --draft --title "MotionNotch $tag" --notes 'Soloist volume on first open, smoother transitions and centred song notifications.'
    $release = Find-NotchRelease
}
if (!$release -or $release.tag_name -ne $tag) {throw "Check the release tag for $tag"}
# Windows PowerShell 5.1 text-decodes native redirection. Copy the raw bytes.
function Save-NativeOutput([string]$exe, [string]$options, [string]$destination) {
    $proc = New-Object System.Diagnostics.Process
    $proc.StartInfo.FileName = (Get-Command $exe -CommandType Application | Select-Object -First 1).Source
    $proc.StartInfo.Arguments = $options
    $proc.StartInfo.UseShellExecute = $false
    $proc.StartInfo.RedirectStandardOutput = $true
    $stream = [IO.File]::Open($destination, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write)
    try {
        if (!$proc.Start()) {throw "Cannot start $exe"}
        $proc.StandardOutput.BaseStream.CopyTo($stream)
        $proc.WaitForExit()
        if ($proc.ExitCode -ne 0) {throw "Download failed for $destination ($($proc.ExitCode))"}
    } finally {
        $stream.Dispose()
        $proc.Dispose()
    }
}
foreach ($file in @($name, "$name.minisig")) {
    $asset = @($release.assets | Where-Object { $_.name -ceq $file -and $_.state -eq 'uploaded' })
    if ($asset.Count -ne 1) {throw "Cannot identify uploaded asset $file"}
    $assetId = [long]$asset[0].id
    Save-NativeOutput 'gh.exe' "api repos/$repo/releases/assets/$assetId --header Accept:application/octet-stream" "$work/$file"
    if ((Get-Item "$work/$file").Length -ne $asset[0].size) {throw "Incomplete download for $file"}
}
Test-Package "$work/$name"
Invoke-Checked $sign verify "$work/$name"
Invoke-Checked $sign catalogue $json
Invoke-Checked $sign verify $json
Invoke-Checked git -C $cat add catalogue.json catalogue.json.minisig icons/motion-notch.png
Invoke-Checked git -C $cat commit -m "List MotionNotch $tag for Windows"
if ($release.draft) {
    Invoke-Checked gh api --method PATCH "repos/$repo/releases/$($release.id)" --field draft=false --silent
}
Invoke-Checked curl.exe -fsSL --retry 3 $dl.url -o "$work/public.zip"
Invoke-Checked curl.exe -fsSL --retry 3 $dl.signature -o "$work/public.zip.minisig"
Test-Package "$work/public.zip"
Invoke-Checked $sign verify "$work/public.zip"
Invoke-Checked git -C $cat push origin HEAD:main
Invoke-Checked git clone --depth 1 --branch main $catalogue "$work/live"
Invoke-Checked $sign verify "$work/live/catalogue.json"
if ((Get-FileHash "$work/live/catalogue.json").Hash -ne (Get-FileHash $json).Hash) {throw 'Remote catalogue changed. Check main.'}
Write-Host "Published and verified MotionNotch $tag"
