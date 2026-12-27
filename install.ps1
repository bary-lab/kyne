# Kyne one-command verified installer for Windows (x86_64)
# Usage:
#   irm https://raw.githubusercontent.com/bary-lab/kyne/main/install.ps1 | iex
#   & ([scriptblock]::Create((irm https://raw.githubusercontent.com/bary-lab/kyne/main/install.ps1))) -Lite
#   .\install.ps1 -Version v4.4.0 -InstallDir "$env:USERPROFILE\.local\bin"

param(
    [switch]$Lite,
    [string]$Version = $env:KYNE_VERSION,
    [string]$InstallDir = $(if ($env:KYNE_INSTALL_DIR) { $env:KYNE_INSTALL_DIR } else { Join-Path $env:USERPROFILE ".local\bin" })
)

$ErrorActionPreference = "Stop"
$Repo = "bary-lab/kyne"
$Variant = if ($Lite) { "kyne-lite" } else { "kyne" }
$Target = "windows-x86_64"

if ([Environment]::Is64BitOperatingSystem -eq $false) {
    throw "Unsupported Windows architecture: 64-bit x86_64 Windows is required."
}

if (-not $Version) {
    $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers @{ "User-Agent" = "kyne-installer" }
    $Version = $release.tag_name
    if (-not $Version) {
        throw "Failed to resolve latest release tag from GitHub."
    }
}

$Archive = "$Variant-$Version-$Target.zip"
$BaseUrl = "https://github.com/$Repo/releases/download/$Version"
$TmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("kyne-install-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $TmpDir | Out-Null

try {
    Write-Host "Installing $Variant $Version ($Target)..."
    $ArchivePath = Join-Path $TmpDir $Archive
    $SumsPath = Join-Path $TmpDir "SHA256SUMS.txt"

    Invoke-WebRequest -Uri "$BaseUrl/$Archive" -OutFile $ArchivePath -UseBasicParsing
    Invoke-WebRequest -Uri "$BaseUrl/SHA256SUMS.txt" -OutFile $SumsPath -UseBasicParsing

    $Expected = $null
    foreach ($line in Get-Content $SumsPath) {
        $parts = ($line.Trim() -split '\s+')
        if ($parts.Length -ge 2) {
            $fname = $parts[1].TrimStart('*')
            if ($fname -eq $Archive) {
                $Expected = $parts[0].ToLowerInvariant()
                break
            }
        }
    }
    if (-not $Expected) {
        throw "Checksum entry for $Archive not found in SHA256SUMS.txt."
    }

    $Actual = (Get-FileHash -Path $ArchivePath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($Actual -ne $Expected) {
        throw "SHA-256 mismatch for $Archive (expected $Expected, actual $Actual)."
    }
    Write-Host "SHA-256 verified: $Actual"

    $ExtractDir = Join-Path $TmpDir "extracted"
    Expand-Archive -Path $ArchivePath -DestinationPath $ExtractDir -Force

    $BinSrc = Join-Path $ExtractDir "$Variant-$Version-$Target\$Variant.exe"
    if (-not (Test-Path $BinSrc)) {
        throw "Extracted binary not found at $BinSrc."
    }

    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    $BinDst = Join-Path $InstallDir "$Variant.exe"
    Copy-Item -Path $BinSrc -Destination $BinDst -Force

    Write-Host "Installed to $BinDst"
    & $BinDst --version

    $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if (-not ($userPath -split ';' | Where-Object { $_ -eq $InstallDir })) {
        Write-Host ""
        Write-Host "Note: add $InstallDir to your PATH:"
        Write-Host "  [Environment]::SetEnvironmentVariable('Path', `$env:Path + ';$InstallDir', 'User')"
    }
} finally {
    if (Test-Path $TmpDir) {
        Remove-Item -Recurse -Force $TmpDir
    }
}
