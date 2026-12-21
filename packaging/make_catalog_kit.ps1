# Windows PowerShell 5.1. No external modules, network or host database.
param(
    [string]$Base = 'bba05ca6f38d1986401cedc4de0f785b1476fd04',
    [string]$End = 'v2.6.0',
    [string]$Screenshots = '',
    [string]$Out = 'target\kit'
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$utf8 = New-Object System.Text.UTF8Encoding $false
[Console]::OutputEncoding = $utf8
function Invoke-Git {
    $result = & git @args
    if ($LASTEXITCODE) { throw "git $($args -join ' ') failed ($LASTEXITCODE)" }
    $result
}
function Get-Digest($file) { (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant() }

$root = Invoke-Git rev-parse --show-toplevel
Set-Location -LiteralPath $root
if (Invoke-Git status --porcelain) { throw 'Build from a clean working tree.' }
$b = Invoke-Git rev-parse --verify "$Base^{commit}"
$e = Invoke-Git rev-parse --verify "$End^{commit}"
Invoke-Git merge-base --is-ancestor $b $e
if ($env:GIT_INDEX_FILE) { throw 'Run without GIT_INDEX_FILE.' }
$outDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)
# Never remove a previous staging directory or worktree.
$build = Join-Path $outDir ([guid]::NewGuid().ToString('N'))
$stage = Join-Path $build 'stage'
New-Item -ItemType Directory -Path "$stage\patches" -Force | Out-Null
$files = @()
$old = @()
$added = @()
foreach ($line in (Invoke-Git diff --no-renames --name-status $b $e -- src)) {
    $status, $path = $line -split "`t", 2
    if ($status -notin 'A','M' -or $path -cnotmatch '^src/[a-z0-9_]+\.rs$') { throw "Review path: $line" }
    $id = '{0:D2}' -f ($files.Count + 1)
    $patch = "patches/$id-$([IO.Path]::GetFileNameWithoutExtension($path)).patch"
    Invoke-Git diff --no-ext-diff --no-textconv --binary --full-index "--output=$stage\$patch" $b $e -- $path
    $before = $null
    if ($status -eq 'M') {
        $old += $path
        $before = Invoke-Git rev-parse "$($b):$path"
    } else { $added += $path }
    $files += [ordered]@{
        id = $id
        path = $path
        status = $status
        base_blob = $before
        end_blob = Invoke-Git rev-parse "$($e):$path"
        patch = $patch
    }
}
if (!$files.Count) { throw 'No sources.' }
# Validate the whole src tree in a private index without checking out or committing.
try {
    $env:GIT_INDEX_FILE = Join-Path $build 'index'
    Invoke-Git read-tree $b
    $patches = @($files | ForEach-Object { Join-Path $stage $_.patch })
    Invoke-Git apply --cached --whitespace=error @patches
    $tree = Invoke-Git write-tree
    $src = Invoke-Git rev-parse "$($tree):src"
    if ($src -ne (Invoke-Git rev-parse "$($e):src")) { throw 'Patched src tree mismatch.' }
} finally {
    Remove-Item Env:GIT_INDEX_FILE -ErrorAction SilentlyContinue
}

function Export-Tracked($name, $ref, $paths) {
    if (!$paths.Count) { return }
    $archive = Join-Path $build "$name.zip"
    Invoke-Git -c core.autocrlf=false archive --format=zip "--output=$archive" $ref -- @paths
    Expand-Archive -LiteralPath $archive -DestinationPath (Join-Path $stage $name)
}
Export-Tracked 'base' $b $old
Export-Tracked 'incoming' $e $old
Export-Tracked 'modules' $e $added
$docs = Join-Path $root 'docs\catalog-revamp'
# Use tracked documentation only.
$prefix = 'docs/catalog-revamp/'
foreach ($file in (Invoke-Git ls-files -- docs/catalog-revamp)) {
    $relative = $file.Substring($prefix.Length)
    $destination = if ($relative.StartsWith('kit/')) { $relative.Substring(4) } else { "docs/$relative" }
    $to = Join-Path $stage $destination
    New-Item -ItemType Directory -Force -Path (Split-Path $to) | Out-Null
    if ($relative -in 'PLAN.md','RELEASE_2.6.0.md') {
        $body = [IO.File]::ReadAllText((Join-Path $root $file), $utf8)
        [IO.File]::WriteAllText($to, $body.Replace('(kit/README_IMPORT.md)','(../README_IMPORT.md)'), $utf8)
    } else {
        Copy-Item -LiteralPath $file -Destination $to
    }
}
foreach ($item in $files) {
    $card = "$stage\files\$($item.id).md"
    if (!(Get-Content -LiteralPath $card -Encoding UTF8 -First 1).EndsWith($item.path)) {
        throw "Stale guide for $($item.path)"
    }
}
New-Item -ItemType Directory -Path "$stage\baseline" | Out-Null
Copy-Item "$docs\M6.md" "$stage\baseline"
foreach ($name in 'base','dev5-vs-base','dev5-vs-m50') {
    $summary = Join-Path $root "target\catalog-revamp-m6\$name.json"
    if (Test-Path -LiteralPath $summary) {
        $body = Get-Content -Encoding UTF8 -Raw -LiteralPath $summary
        if ($body -match '(?i)[a-z]:(\\+|/)users(\\+|/)') { throw 'Private path in benchmark.' }
        $null = $body | ConvertFrom-Json
        Copy-Item -LiteralPath $summary "$stage\baseline"
    }
}
if ($Screenshots) {
    New-Item -ItemType Directory -Path "$stage\qa" | Out-Null
    Get-ChildItem -LiteralPath $Screenshots -File -Filter *.png | Copy-Item -Destination "$stage\qa"
}
$manifest = [ordered]@{
    base = $b
    end = $e
    src_tree = $src
    guide_commit = Invoke-Git rev-parse HEAD
    feature = 'catalog-revamp'
    files = $files
}
[IO.File]::WriteAllText("$stage\manifest.json", ($manifest | ConvertTo-Json -Depth 6), $utf8)
$hashes = foreach ($file in (Get-ChildItem -LiteralPath $stage -File -Recurse | Sort-Object FullName)) {
    $relative = $file.FullName.Substring($stage.Length + 1).Replace('\','/')
    "$(Get-Digest $file.FullName)  $relative"
}
[IO.File]::WriteAllLines("$stage\SHA256SUMS.txt", [string[]]$hashes, $utf8)
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = Join-Path $outDir 'ohmemojang_catalog_revamp_kit.zip'
$temp = Join-Path $build 'verified.zip'
[IO.Compression.ZipFile]::CreateFromDirectory($stage, $temp)
$unpacked = Join-Path $build 'unpacked'
[IO.Compression.ZipFile]::ExtractToDirectory($temp, $unpacked)
& "$unpacked\Import.ps1" Verify
Copy-Item -LiteralPath $temp -Destination $zip -Force
[IO.File]::WriteAllText("$zip.sha256", "$(Get-Digest $zip)  $([IO.Path]::GetFileName($zip))", $utf8)
"$zip : $($files.Count) patches, src tree $src, $($hashes.Count) hashes, staging $build"
