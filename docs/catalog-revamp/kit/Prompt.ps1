# Print only this step, a single file card if needed, and a short handoff.
# Example: & C:\port\kit\Prompt.ps1 05 33
param(
    [Parameter(Mandatory=$true)][ValidatePattern('^(0[0-9]|1[0-4])$')][string]$Step,
    [ValidatePattern('^(0[1-9]|[12][0-9]|3[0-5])$')][string]$Id,
    [string]$State = (Join-Path (Split-Path $PSScriptRoot) 'STATE.md')
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
if ($Step -in '04','05' -and !$Id) { throw 'Provide one file ID, e.g. 05 33.' }
if ($Step -notin '04','05' -and $Id) { throw 'File IDs are only for steps 04 and 05.' }
$handoff = Get-Content -Raw -Encoding UTF8 -LiteralPath $State
if ($handoff.Length -gt 750) { throw 'Shorten STATE.md to 750 characters.' }
Get-Content -Raw -Encoding UTF8 -LiteralPath "$PSScriptRoot\RULES.md"
$handoff
Get-Content -Raw -Encoding UTF8 -LiteralPath "$PSScriptRoot\steps\$Step.md"
if ($Id) { Get-Content -Raw -Encoding UTF8 -LiteralPath "$PSScriptRoot\files\$Id.md" }
