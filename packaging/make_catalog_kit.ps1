<#
Builds the source porting kit of the project and folder view revamp:
target\kit\ohmemojang_catalog_revamp_kit.zip (docs/catalog-revamp/kit/README_IMPORT.md).

  powershell -ExecutionPolicy Bypass -File packaging\make_catalog_kit.ps1 [-Base bba05ca] [-Screenshots <folder>]

Refuses to run with uncommitted changes, checks that the patches applied on
the base give the end commit's tree, and refuses a benchmark summary that
names a user folder. Nothing in it comes from the user's data folder.
#>
param(
    [string]$Base = 'bba05ca6f38d1986401cedc4de0f785b1476fd04',
    [string]$Screenshots = '',
    [string]$Out = 'target\kit'
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
# git writes UTF-8 (commit subjects are partly Korean).
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false

# Runs git and returns what it printed on stdout. Only the exit code decides:
# Windows PowerShell 5.1 turns a native program's stderr into error records,
# and under 'Stop' a progress line such as "Preparing worktree ..." would end
# the script. Stderr is kept out of the output so it never reads as data.
function Invoke-Git {
    $previous = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $all = & git @args 2>&1
    } finally {
        $ErrorActionPreference = $previous
    }
    if ($LASTEXITCODE -ne 0) {
        $said = ($all | Where-Object { $_ -is [System.Management.Automation.ErrorRecord] } |
            ForEach-Object { "$_" }) -join ' '
        throw "git $($args -join ' ') failed (exit $LASTEXITCODE): $said"
    }
    $all | Where-Object { $_ -isnot [System.Management.Automation.ErrorRecord] }
}

$root = (Invoke-Git rev-parse --show-toplevel).Trim()
Set-Location $root
if ((Invoke-Git status --porcelain) -ne $null) {
    throw 'Commit or stash every change first: the kit is made from commits only.'
}
$baseSha = (Invoke-Git rev-parse $Base).Trim()
$endSha = (Invoke-Git rev-parse HEAD).Trim()
$branch = (Invoke-Git rev-parse --abbrev-ref HEAD).Trim()

$outDir = Join-Path $root $Out
$stage = Join-Path $outDir 'stage'
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage | Out-Null

# Patches, one per commit (merges left out), in order.
$patchDir = Join-Path $stage 'patches'
Invoke-Git format-patch --quiet -o $patchDir "$baseSha..$endSha" | Out-Null

# The patches must rebuild the end commit's tree on the base.
$check = Join-Path $outDir 'apply-check'
if (Test-Path $check) { Invoke-Git worktree remove --force $check | Out-Null }
Invoke-Git worktree add --detach $check $baseSha | Out-Null
try {
    Push-Location $check
    $patches = Get-ChildItem $patchDir -Filter *.patch | Sort-Object Name
    try {
        Invoke-Git -c user.name=kit -c user.email=kit@localhost am --quiet --3way @($patches.FullName) | Out-Null
    } catch {
        throw "The patches do not apply on the base: $_"
    }
    $tree = (Invoke-Git rev-parse 'HEAD^{tree}').Trim()
    Pop-Location
} finally {
    if ((Get-Location).Path -eq $check) { Pop-Location }
    Invoke-Git worktree remove --force $check | Out-Null
}
$endTree = (Invoke-Git rev-parse "$endSha^{tree}").Trim()
if ($tree -ne $endTree) { throw "Patched tree $tree differs from the end tree $endTree." }

# Changed files: new or modified, with their hash at the end commit.
$conflictProne = @('Cargo.toml', 'src/main.rs', 'src/storage.rs', 'src/desktop.rs', 'src/studio.rs',
    'src/catalog.rs', 'src/catalog_batch.rs', 'src/catalog_projects.rs', 'src/extras.rs',
    'src/icons.rs', 'src/model.rs', 'src/prefs.rs', 'src/ui.rs', 'src/perf_bench.rs')
$files = @()
foreach ($line in (Invoke-Git diff --name-status "$baseSha" "$endSha")) {
    $status, $path = $line -split "`t", 2
    $full = Join-Path $root $path
    $hash = if (Test-Path $full) { (Get-FileHash -Algorithm SHA256 $full).Hash.ToLower() } else { $null }
    $files += [ordered]@{
        path = $path
        status = $(switch ($status) { 'A' { 'new' } 'M' { 'modified' } 'D' { 'deleted' } default { $status } })
        sha256 = $hash
        conflict_prone = ($status -eq 'M') -and ($conflictProne -contains $path)
    }
}

# New sources, whole (apply them or the patches, not both).
$modules = Join-Path $stage 'modules'
foreach ($f in $files | Where-Object { $_.status -eq 'new' -and $_.path -like 'src/*' }) {
    $target = Join-Path $modules $f.path
    New-Item -ItemType Directory -Force (Split-Path $target) | Out-Null
    Copy-Item (Join-Path $root $f.path) $target
}

# Documents, adapters and the checklist.
Copy-Item -Recurse (Join-Path $root 'docs\catalog-revamp') (Join-Path $stage 'docs')
Copy-Item (Join-Path $root 'docs\catalog-revamp\kit\README_IMPORT.md') (Join-Path $stage 'README_IMPORT.md')
Copy-Item -Recurse (Join-Path $root 'docs\catalog-revamp\kit\adapters') (Join-Path $stage 'adapters')
Copy-Item -Recurse (Join-Path $root 'docs\catalog-revamp\kit\tests') (Join-Path $stage 'tests')

# Benchmark summaries (synthetic data), refused if they name a user folder.
$baseline = Join-Path $stage 'baseline'
New-Item -ItemType Directory -Force $baseline | Out-Null
$summaries = Get-ChildItem (Join-Path $root 'target\catalog-revamp-m6') -Filter *.json -ErrorAction SilentlyContinue
foreach ($s in @($summaries)) {
    if ($null -eq $s) { continue }
    $text = Get-Content -Raw -Encoding UTF8 $s.FullName
    if ($text -match '(?i)[a-z]:(\\\\?|/)users(\\\\?|/)') { throw "$($s.Name) names a user folder." }
    Copy-Item $s.FullName $baseline
}

# Screenshots of the synthetic workspace, when given.
if ($Screenshots -ne '') {
    $qa = Join-Path $stage 'qa'
    New-Item -ItemType Directory -Force $qa | Out-Null
    Get-ChildItem $Screenshots -Filter *.png | Copy-Item -Destination $qa
}

$patchList = Get-ChildItem $patchDir -Filter *.patch | Sort-Object Name | ForEach-Object {
    [ordered]@{ file = "patches/$($_.Name)"; sha256 = (Get-FileHash -Algorithm SHA256 $_.FullName).Hash.ToLower() }
}
$commits = Invoke-Git log --reverse --format='%h %s' "$baseSha..$endSha"
$manifest = [ordered]@{
    kit = 'ohmemojang_catalog_revamp_kit'
    base = $baseSha
    end = $endSha
    branch = $branch
    made = (Get-Date).ToString('yyyy-MM-ddTHH:mm:ssK')
    feature = 'catalog-revamp'
    commits = @($commits)
    patches = @($patchList)
    files = @($files)
    conflict_prone = @($files | Where-Object { $_.conflict_prone } | ForEach-Object { $_.path })
}
# UTF-8 without a byte order mark, which some JSON readers refuse.
[System.IO.File]::WriteAllText((Join-Path $stage 'manifest.json'),
    ($manifest | ConvertTo-Json -Depth 6), (New-Object System.Text.UTF8Encoding $false))

$zip = Join-Path $outDir 'ohmemojang_catalog_revamp_kit.zip'
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip
$size = [math]::Round((Get-Item $zip).Length / 1KB)
# ASCII only: the calling console may not read UTF-8.
"kit: $zip ($size KiB), base $($baseSha.Substring(0, 7)), end $($endSha.Substring(0, 7)), patches $(@($patchList).Count), files $(@($files).Count), patched tree matches the end"
