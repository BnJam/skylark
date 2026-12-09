[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$Installer,
    [Parameter(Mandatory = $true)]
    [string]$Binary
)

$ErrorActionPreference = "Stop"
$Installer = (Resolve-Path -LiteralPath $Installer).Path
$Binary = (Resolve-Path -LiteralPath $Binary).Path
$root = Join-Path ([System.IO.Path]::GetTempPath()) ("skylark-installer-test-" + [guid]::NewGuid().ToString("N"))
$staging = Join-Path $root "skylark-stage"
$archiveName = "skylark-test-x86_64-pc-windows-msvc.zip"
$archive = Join-Path $root $archiveName
$checksums = Join-Path $root "SHA256SUMS"
$installDir = Join-Path $root "install"

try {
    New-Item -ItemType Directory -Path $staging -Force | Out-Null
    Copy-Item -LiteralPath $Binary -Destination (Join-Path $staging "skylark.exe")
    Compress-Archive -Path (Join-Path $staging "*") -DestinationPath $archive -Force
    $hash = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash
    "$hash  $archiveName" | Set-Content -LiteralPath $checksums -Encoding ascii

    & $Installer -Archive $archive -InstallDir $installDir -NoPathUpdate
    & $Installer -Archive $archive -InstallDir $installDir -NoPathUpdate
    $installed = Join-Path $installDir "skylark.exe"
    if (-not (Test-Path -LiteralPath $installed)) {
        throw "Installer did not create $installed."
    }
    & $installed --version | Out-Null
    if ($LASTEXITCODE -ne 0) {
        throw "Installed Skylark failed to start."
    }

    $originalUserPath = [Environment]::GetEnvironmentVariable("Path", "User")
    $pathInstallDir = Join-Path $root "path-install"
    try {
        & $Installer -Archive $archive -InstallDir $pathInstallDir
        $updatedUserPath = [Environment]::GetEnvironmentVariable("Path", "User")
        if (-not (($updatedUserPath -split ";") | Where-Object { $_.TrimEnd("\") -ieq ((Resolve-Path $pathInstallDir).Path).TrimEnd("\") })) {
            throw "Installer did not add the install directory to the user PATH."
        }
    } finally {
        [Environment]::SetEnvironmentVariable("Path", $originalUserPath, "User")
    }

    (("0" * 64) + "  $archiveName") | Set-Content -LiteralPath $checksums -Encoding ascii
    $checksumFailed = $false
    try {
        & $Installer -Archive $archive -InstallDir (Join-Path $root "bad-install") -NoPathUpdate
    } catch {
        $checksumFailed = $true
    }
    if (-not $checksumFailed) {
        throw "Installer accepted an invalid checksum."
    }

    Write-Host "Windows installer smoke tests passed."
} finally {
    if (Test-Path -LiteralPath $root) {
        Remove-Item -LiteralPath $root -Recurse -Force
    }
}
