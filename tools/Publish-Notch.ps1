param([switch]$Publish)
$ErrorActionPreference = 'Stop'
function Invoke-Checked($program) {
    & $program @args
    if ($LASTEXITCODE -ne 0) { throw "$program $args failed ($LASTEXITCODE)" }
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
if ($entry.id -ne 'motion-notch' -or $tag -ne 'v0.1.5' -or $dl.url -cne "https://github.com/$repo/releases/download/$tag/$name" -or $dl.sha256 -ne '0530df5812d8bd0e79d89c071673ed6b70eb53271011916c8bd47a4937707f7c') { throw 'Unexpected release metadata' }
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
if ($data.schema -ne 1 -or $data.apps.id -contains $entry.id) {throw 'Check schema or existing MotionNotch listing'}
$dl | Add-Member signature "$($dl.url).minisig"
$data.apps += $entry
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
Invoke-Checked git -C $source push $remote HEAD:refs/heads/main
$tags = Invoke-Checked gh release list -R $repo --json tagName --jq '.[].tagName'
if ($tags -notcontains $tag) {
    Invoke-Checked $sign release $zip --url $dl.url
    Invoke-Checked $sign verify $zip
    Invoke-Checked gh release create $tag $zip "$zip.minisig" -R $repo --target $commit --draft --title "MotionNotch $tag" --notes 'Windows x64 preview with clock island, calendar, media controls and adaptive widgets.'
}
Invoke-Checked gh release download $tag -R $repo -D $work -p $name -p "$name.minisig"
Test-Package "$work/$name"
Invoke-Checked $sign verify "$work/$name"
Invoke-Checked $sign catalogue $json
Invoke-Checked $sign verify $json
Invoke-Checked git -C $cat add catalogue.json catalogue.json.minisig icons/motion-notch.png
Invoke-Checked git -C $cat commit -m "List MotionNotch $tag for Windows"
if ((Invoke-Checked gh release view $tag -R $repo --json isDraft --jq .isDraft) -eq 'true') {
    Invoke-Checked gh release edit $tag -R $repo --draft=false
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
