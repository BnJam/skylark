[CmdletBinding()]
param(
    [string]$Version,
    [string]$InstallDir,
    [string]$Archive,
    [switch]$NoPathUpdate
)

$ErrorActionPreference = "Stop"

$Repository = "BnJam/skylark"
$Target = "x86_64-pc-windows-msvc"

if ([string]::IsNullOrWhiteSpace($InstallDir)) {
    $InstallDir = Join-Path $env:LOCALAPPDATA "Programs\Skylark"
}

if (-not [string]::IsNullOrWhiteSpace($Archive) -and -not [string]::IsNullOrWhiteSpace($Version)) {
    throw "-Archive and -Version cannot be used together."
}

function Get-ChecksumLine {
    param(
        [string]$ChecksumPath,
        [string]$ArchiveName
    )

    $line = Get-Content -LiteralPath $ChecksumPath |
        Where-Object { $_ -match [regex]::Escape($ArchiveName) } |
        Select-Object -First 1
    if ([string]::IsNullOrWhiteSpace($line)) {
        throw "No checksum found for $ArchiveName in $ChecksumPath."
    }
    return ($line -split "\s+")[0].ToUpperInvariant()
}

$tempRoot = $null

try {
    $tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("skylark-install-" + [guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Path $tempRoot -Force | Out-Null

    if ([string]::IsNullOrWhiteSpace($Archive)) {
        $releaseUri = if ([string]::IsNullOrWhiteSpace($Version)) {
            "https://api.github.com/repos/$Repository/releases/latest"
        } else {
            $tag = if ($Version.StartsWith("v")) { $Version } else { "v$Version" }
            "https://api.github.com/repos/$Repository/releases/tags/$tag"
        }
        $release = Invoke-RestMethod -Uri $releaseUri -UseBasicParsing
        $releaseVersion = ([string]$release.tag_name).TrimStart("v")
        $archiveName = "skylark-$releaseVersion-$Target.zip"
        $archiveAsset = @($release.assets | Where-Object { $_.name -eq $archiveName }) | Select-Object -First 1
        $checksumAsset = @($release.assets | Where-Object { $_.name -eq "SHA256SUMS" }) | Select-Object -First 1
        if ($null -eq $archiveAsset -or $null -eq $checksumAsset) {
            throw "Release $($release.tag_name) does not contain the Windows archive and SHA256SUMS."
        }

        $archivePath = Join-Path $tempRoot $archiveName
        $checksumPath = Join-Path $tempRoot "SHA256SUMS"
        Invoke-WebRequest -Uri $archiveAsset.browser_download_url -OutFile $archivePath -UseBasicParsing
        Invoke-WebRequest -Uri $checksumAsset.browser_download_url -OutFile $checksumPath -UseBasicParsing
    } else {
        $archivePath = (Resolve-Path -LiteralPath $Archive).Path
        $archiveName = Split-Path -Leaf $archivePath
        $checksumPath = Join-Path (Split-Path -Parent $archivePath) "SHA256SUMS"
    }

    if (-not (Test-Path -LiteralPath $checksumPath)) {
        throw "SHA256SUMS was not found next to the archive."
    }

    $expectedHash = Get-ChecksumLine -ChecksumPath $checksumPath -ArchiveName $archiveName
    $actualHash = (Get-FileHash -LiteralPath $archivePath -Algorithm SHA256).Hash.ToUpperInvariant()
    if ($expectedHash -ne $actualHash) {
        throw "Checksum verification failed for $archiveName."
    }

    $extractRoot = Join-Path $tempRoot "extracted"
    Expand-Archive -LiteralPath $archivePath -DestinationPath $extractRoot -Force
    $binary = Get-ChildItem -LiteralPath $extractRoot -Filter "skylark.exe" -File -Recurse | Select-Object -First 1
    if ($null -eq $binary) {
        throw "The archive does not contain skylark.exe."
    }

    New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
    $InstallDir = (Resolve-Path -LiteralPath $InstallDir).Path
    Copy-Item -LiteralPath $binary.FullName -Destination (Join-Path $InstallDir "skylark.exe") -Force

    if (-not $NoPathUpdate) {
        $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
        $pathEntries = if ([string]::IsNullOrWhiteSpace($userPath)) { @() } else { $userPath -split ";" }
        $alreadyPresent = $pathEntries | Where-Object { $_.TrimEnd("\") -ieq $InstallDir.TrimEnd("\") }
        if ($null -eq $alreadyPresent) {
            $newUserPath = if ([string]::IsNullOrWhiteSpace($userPath)) { $InstallDir } else { "$userPath;$InstallDir" }
            [Environment]::SetEnvironmentVariable("Path", $newUserPath, "User")
        }
        $env:Path = "$InstallDir;$env:Path"
    }

    Write-Host "Skylark installed to $InstallDir\skylark.exe"
    if ($NoPathUpdate) {
        Write-Host "Add $InstallDir to PATH to invoke Skylark as: skylark"
    } else {
        Write-Host "User PATH updated. Open a new terminal before invoking skylark."
    }
} finally {
    if ($null -ne $tempRoot -and (Test-Path -LiteralPath $tempRoot)) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force
    }
}
