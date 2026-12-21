# Print only this step, a single file card if needed, and a short handoff.
# Example: & C:\port\kit\Prompt.ps1 05 19
param(
    [ValidatePattern('^(0[0-9]|1[0-4]|10[a-c]|11[a-f])$')][string]$Step,
    [ValidatePattern('^(0[1-9]|[12][0-9]|3[0-6])$')][string]$Id,
    [string]$State = (Join-Path (Split-Path $PSScriptRoot) 'STATE.md')
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
$handoff = Get-Content -Raw -Encoding UTF8 -LiteralPath $State
if ($handoff.Length -gt 750) { throw 'Shorten STATE.md to 750 characters.' }
$head = $handoff -split '\r?\n'
if ($head.Count -lt 2 -or $head[0] -cnotmatch '^Route (Full|Upgrade)$') { throw 'Set Route Full or Route Upgrade on line 1 of STATE.md.' }
$route = $Matches[1]
if ($head[1] -ceq 'Step DONE ID -') { 'DONE. No further changes.'; return }
if ($head[1] -cnotmatch '^Step (0[0-9]|1[0-4]|10[a-c]|11[a-f]) ID ([0-9]{2}|-)$') { throw 'Check the Step line in STATE.md.' }
$nextStep,$nextId = $Matches[1],$Matches[2]
if (!$Step -and !$Id) {
    $Step = $nextStep
    if ($nextId -ne '-') { $Id = $nextId }
}
if ($Step -in '04','05' -and !$Id) { throw 'Provide one file ID, e.g. 05 19.' }
if ($Step -notin '04','05' -and $Id) { throw 'File IDs are only for steps 04 and 05.' }
$script = if ($route -eq 'Full') { 'Import.ps1' } else { 'Upgrade.ps1' }
$prefix = if ($route -eq 'Full') { '' } else { 'upgrade/' }
$manifest = Get-Content -Raw -Encoding UTF8 -LiteralPath "$PSScriptRoot\$($prefix)manifest.json" | ConvertFrom-Json
if ($Id -and $Id -notin $manifest.files.id) { throw "ID $Id is outside $route." }
if ($Step -cne $nextStep) { throw 'Check the Step line in STATE.md.' }
if (($Id -and $nextId -ne $Id) -or (!$Id -and $nextId -ne '-')) { throw 'Check the ID in STATE.md.' }
"Route $route | base $($manifest.base.Substring(0,7)) | end $($manifest.end.Substring(0,7))"
"`$k = '$PSScriptRoot\$script'"
Get-Content -Raw -Encoding UTF8 -LiteralPath "$PSScriptRoot\RULES.md"
$handoff
Get-Content -Raw -Encoding UTF8 -LiteralPath "$PSScriptRoot\steps\$Step.md"
if ($Id) {
    Get-Content -Raw -Encoding UTF8 -LiteralPath "$PSScriptRoot\files\$Id.md"
    $pos = [Array]::IndexOf([string[]]$manifest.files.id, $Id)
    if ($pos -lt 0) { throw 'Missing ID.' }
    if ($pos + 1 -lt $manifest.files.Count) { "After commit or SAME: Step 04 ID $($manifest.files[$pos + 1].id)" }
    else { 'After commit or SAME: Step 06 ID -' }
}
