# Run from the host repository root. No network, branch switch, commit or reset.
param(
    [ValidateSet('Verify','Scan','Apply','Draft','Accept','Slice')]
    [string]$Mode = 'Verify',
    [string]$Id = '',
    [int]$Start = 1,
    [ValidateSet('patch','draft','host','incoming','base')]
    [string]$Side = 'patch',
    [ValidateSet('Full','Upgrade')][string]$Route = 'Full'
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$utf8 = New-Object System.Text.UTF8Encoding $false, $true
[Console]::OutputEncoding = $utf8
function Invoke-Git {
    $result = & git @args
    if ($LASTEXITCODE) { throw "git $($args -join ' ') failed ($LASTEXITCODE)" }
    $result
}
function Get-Digest($path) { (Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash }
function Read-Text($path) { [IO.File]::ReadAllText($path,$utf8).Replace("`r`n","`n") }

$prefix = if ($Route -eq 'Upgrade') { 'upgrade/' } else { '' }
$kit = if ($prefix) { "$PSScriptRoot\upgrade" } else { $PSScriptRoot }
$seen = @{}
foreach ($line in (Get-Content -Encoding UTF8 -LiteralPath "$PSScriptRoot\SHA256SUMS.txt")) {
    if ($line -cnotmatch '^([a-f0-9]{64})  ([A-Za-z0-9_./-]+)$') { throw "Bad checksum record: $line" }
    $hash,$name = $Matches[1],$Matches[2]
    if ($name.Contains('..') -or $name.StartsWith('/') -or $seen.ContainsKey($name)) { throw "Invalid path: $name" }
    if ((Get-Digest "$PSScriptRoot\$name") -ne $hash) { throw "Checksum mismatch: $name" }
    $seen[$name] = $true
}
if (!$seen[$prefix+'manifest.json'] -or !$seen['Import.ps1'] -or !$seen['Upgrade.ps1']) { throw 'Incomplete checksum list.' }
$m = Get-Content -Raw -Encoding UTF8 -LiteralPath "$kit\manifest.json" | ConvertFrom-Json
$count = if ($Route -eq 'Upgrade') { 16 } else { 36 }
if ($m.route -ne $Route -or $m.files.Count -ne $count -or $m.end -cnotmatch '^[0-9a-f]{40}$') { throw 'Wrong route or manifest.' }
$ids = @{}
$paths = @{}
foreach ($f in $m.files) {
    if ($f.path -cnotmatch '^src/[a-z0-9_]+\.rs$' -or $f.id -cnotmatch '^\d{2}$') { throw 'Bad path or ID.' }
    $stem = [IO.Path]::GetFileNameWithoutExtension($f.path)
    if ($ids[$f.id] -or $paths[$f.path] -or !$seen["files/$($f.id).md"] -or
        $f.patch -cne "patches/$($f.id)-$stem.patch" -or !$seen[$prefix+$f.patch]) { throw 'Invalid manifest.' }
    $ids[$f.id] = $true
    $paths[$f.path] = $true
    if ($f.status -eq 'A') {
        if (!$seen[$prefix+"modules/$($f.path)"]) { throw 'Missing module.' }
    } elseif ($f.status -ne 'M' -or !$seen[$prefix+"base/$($f.path)"] -or !$seen[$prefix+"incoming/$($f.path)"]) { throw 'Missing merge inputs.' }
}
if ($Mode -eq 'Verify') { "OK $Route $($seen.Count) checksums, $($m.files.Count) files, source $($m.end)"; return }

$root = (Get-Location).Path
if ($root -ne (Get-Item -LiteralPath (Invoke-Git rev-parse --show-toplevel)).FullName) { throw 'Run at repository root.' }
if (!(Test-Path -LiteralPath "$root\Cargo.toml") -or !(Test-Path -LiteralPath "$root\src\main.rs")) { throw 'Unexpected host layout.' }
function Get-State($f) {
    if (!(Test-Path -LiteralPath $f.path)) {
        if ($f.status -eq 'A') { return 'ADD' }
        return 'MISSING'
    }
    $blob = Invoke-Git hash-object -- $f.path
    if ($blob -eq $f.end_blob) { return 'SAME' }
    if ($blob -eq $f.base_blob) { return 'BASE' }
    if ($f.status -eq 'A') { return 'COLLISION' }
    'FORK'
}
if ($Mode -eq 'Scan') {
    foreach ($f in $m.files) { "$($f.id) $(Get-State $f) $($f.path)" }
    return
}
$one = @($m.files | Where-Object { $_.id -ceq $Id })
if ($one.Count -ne 1) { throw 'Choose one two-digit ID from Scan.' }
$f = $one[0]
$file = Join-Path $root $f.path
$patch = Join-Path $kit $f.patch
$source = if ($f.status -eq 'A') { 'modules' } else { 'incoming' }
$incoming = "$kit\$source\$($f.path)"
$base = "$kit\base\$($f.path)"
$work = "$root\target\catalog-port\$($m.end)\$Route\$Id"
$draft = "$work\merge.rs"
if ($Mode -eq 'Slice') {
    if ($Start -lt 1) { throw 'Start at line 1 or higher.' }
    $path = switch ($Side) { patch {$patch} draft {$draft} incoming {$incoming} base {$base} host {$file} }
    $i = $Start
    $remaining = 1800
    $lines = @(Get-Content -Encoding UTF8 -LiteralPath $path | Select-Object -Skip ($Start-1) -First 40)
    foreach ($line in $lines) {
        if ($line.Length -gt 1800) { "Review long line $i locally."; return }
        if ($line.Length -gt $remaining) { break }
        "$i $line"
        $remaining -= $line.Length
        $i++
    }
    if ($i -eq $Start) { 'EOF' } else { "Next: -Start $i" }
    return
}
$branch = Invoke-Git branch --show-current
if ($branch -notlike "catalog-port-m9-$Route*") { throw "Use a dedicated catalog-port-m9-$Route branch." }
if (Invoke-Git diff --cached --name-only) { throw 'Review and commit staged files first.' }
if (Invoke-Git status --porcelain -- $f.path) { throw "Uncommitted target: $($f.path)" }
if (Invoke-Git ls-files -u) { throw 'Resolve existing Git conflicts first.' }
$state = Get-State $f
if ($state -eq 'SAME') { "$Id SAME"; return }
if ($Mode -eq 'Apply') {
    if ($state -notin 'ADD','BASE') { throw "$Id $state - not auto-applicable." }
    Invoke-Git apply --check --index --whitespace=error -- $patch
    Invoke-Git apply --index --whitespace=error -- $patch
    if ((Get-State $f) -ne 'SAME') { throw 'Unexpected result. Inspect staged diff.' }
    "$Id staged $($f.path)"
    return
}
if ($state -ne 'FORK') { throw "Draft/Accept need FORK, got $state." }
if ($Mode -eq 'Draft') {
    if (Test-Path -LiteralPath $work) { throw "Existing draft - inspect $work" }
    New-Item -ItemType Directory -Path $work -Force | Out-Null
    [IO.File]::WriteAllText($draft,(Read-Text $file),$utf8)
    [IO.File]::WriteAllText("$work\base.rs",(Read-Text $base),$utf8)
    [IO.File]::WriteAllText("$work\incoming.rs",(Read-Text $incoming),$utf8)
    & git merge-file --diff3 -L HOST -L BASE -L INCOMING -- $draft "$work\base.rs" "$work\incoming.rs"
    $n = $LASTEXITCODE
    if ($n -lt 0 -or $n -gt 127) { throw "merge-file failed: $n" }
    [IO.File]::WriteAllText("$work\branch.txt",$branch,$utf8)
    [IO.File]::WriteAllText("$work\original.sha256",(Get-Digest $file),$utf8)
    "$Id draft only, $n conflicts. Review $draft"
    return
}
if ([IO.File]::ReadAllText("$work\branch.txt") -cne $branch) { throw 'Draft belongs to another branch.' }
if ((Get-Digest $file) -ne [IO.File]::ReadAllText("$work\original.sha256")) { throw 'Host changed after Draft.' }
$merged = Read-Text $draft
if (!$merged.Trim() -or $merged -match '(?m)^(<<<<<<<|\|{7}|=======|>>>>>>>)') { throw 'Empty draft or unresolved conflict.' }
if ([IO.File]::ReadAllText($file,$utf8).Contains("`r`n")) { $merged = $merged.Replace("`n","`r`n") }
[IO.File]::WriteAllText($file,$merged,$utf8)
Invoke-Git add -- $f.path
Invoke-Git diff --cached --check -- $f.path
"$Id staged merged $($f.path). Review and commit separately."
