# M6/v2.6.0 baseline. Same positional parameters as Import.ps1.
param(
    [string]$Mode = 'Verify',
    [string]$Id = '',
    [int]$Start = 1,
    [string]$Side = 'patch'
)
$ErrorActionPreference = 'Stop'
& "$PSScriptRoot\Import.ps1" @PSBoundParameters -Route Upgrade
