# Print only this step, a single file card if needed, and a short handoff.
# Example: & C:\port\kit\Prompt.ps1 05 19
param(
    [Parameter(Mandatory=$true)][ValidatePattern('^(0[0-9]|1[0-4]|10[a-c]|11[a-f])$')][string]$Step,
    [ValidatePattern('^(0[1-9]|[12][0-9]|3[0-6])$')][string]$Id,
    [string]$State = (Join-Path (Split-Path $PSScriptRoot) 'STATE.md')
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
if ($Step -in '04','05' -and !$Id) { throw 'Provide one file ID, e.g. 05 33.' }
if ($Step -notin '04','05' -and $Id) { throw 'File IDs are only for steps 04 and 05.' }
$handoff = Get-Content -Raw -Encoding UTF8 -LiteralPath $State
if ($handoff.Length -gt 750) { throw 'Shorten STATE.md to 750 characters.' }
if ($handoff -cnotmatch '(?m)^Route (Full|Upgrade)\r?$') { throw 'Set Route Full or Route Upgrade in STATE.md.' }
$route = $Matches[1]
$script = if ($route -eq 'Full') { 'Import.ps1' } else { 'Upgrade.ps1' }
$prefix = if ($route -eq 'Full') { '' } else { 'upgrade/' }
$manifest = Get-Content -Raw -Encoding UTF8 -LiteralPath "$PSScriptRoot\$($prefix)manifest.json" | ConvertFrom-Json
if ($Id -and $Id -notin $manifest.files.id) { throw "ID $Id is outside $route." }
if ($handoff -cnotmatch "(?m)^Step $Step ID ([0-9]{2}|-)\r?$") { throw 'Check the Step line in STATE.md.' }
if (($Id -and $Matches[1] -ne $Id) -or (!$Id -and $Matches[1] -ne '-')) { throw 'Check the ID in STATE.md.' }
"Route $route | base $($manifest.base.Substring(0,7)) | end $($manifest.end.Substring(0,7))"
"`$k = '$PSScriptRoot\$script'"
Get-Content -Raw -Encoding UTF8 -LiteralPath "$PSScriptRoot\RULES.md"
$handoff
Get-Content -Raw -Encoding UTF8 -LiteralPath "$PSScriptRoot\steps\$Step.md"
if ($Id) { Get-Content -Raw -Encoding UTF8 -LiteralPath "$PSScriptRoot\files\$Id.md" }
