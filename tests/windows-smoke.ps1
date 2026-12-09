[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$Binary,
    [Parameter(Mandatory = $true)]
    [string]$Repository
)

$ErrorActionPreference = "Stop"
$Binary = (Resolve-Path -LiteralPath $Binary).Path
Set-Location -LiteralPath $Repository

function Invoke-Skylark {
    param([string[]]$Arguments)

    $lines = @(& $Binary @Arguments)
    if ($LASTEXITCODE -ne 0) {
        throw "skylark $($Arguments -join ' ') failed with exit code $LASTEXITCODE."
    }
    return @($lines | Where-Object { -not [string]::IsNullOrWhiteSpace($_) } | ForEach-Object { $_ | ConvertFrom-Json })
}

function Assert-RecordType {
    param(
        [object[]]$Records,
        [string]$Type
    )

    if (-not ($Records | Where-Object { $_.type -eq $Type })) {
        throw "Expected a $Type record."
    }
}

$search = Invoke-Skylark -Arguments @("search", "README", "--limit", "1")
Assert-RecordType $search "meta"

$history = Invoke-Skylark -Arguments @("history", "--limit", "1")
Assert-RecordType $history "meta"

$readme = (Resolve-Path -LiteralPath "README.md").Path
$show = Invoke-Skylark -Arguments @("show", ($readme + ":1-3"))
Assert-RecordType $show "show.file"

$gitPath = (Get-Command git).Source
$rgPath = (Get-Command rg).Source
$env:SKYLARK_GIT = $gitPath
$env:SKYLARK_RG = $rgPath
$doctor = Invoke-Skylark -Arguments @("doctor")
Assert-RecordType $doctor "doctor.summary"

Write-Host "Windows CLI smoke tests passed."
