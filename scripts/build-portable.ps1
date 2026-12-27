param(
    [string]$Version = "",
    [string]$OutputDir = "release-artifacts",
    [switch]$SkipInstallers
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$RepoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $RepoRoot

if ([string]::IsNullOrWhiteSpace($Version)) {
    $pkg = Get-Content (Join-Path $RepoRoot "package.json") -Raw | ConvertFrom-Json
    $Version = [string]$pkg.version
}

if ([string]::IsNullOrWhiteSpace($Version)) {
    throw "Could not determine PageVault version."
}

$ReleaseExe = Join-Path $RepoRoot "src-tauri\target\release\pagevault.exe"
$AvifencSrc = Join-Path $RepoRoot "src-tauri\binaries\avifenc-x86_64-pc-windows-msvc.exe"
$CjxlSrc = Join-Path $RepoRoot "src-tauri\binaries\cjxl-x86_64-pc-windows-msvc.exe"

foreach ($required in @($ReleaseExe, $AvifencSrc, $CjxlSrc)) {
    if (-not (Test-Path $required)) {
        throw "Required binary not found: $required"
    }
    if ((Get-Item $required).Length -le 0) {
        throw "Required binary is empty: $required"
    }
}

Write-Host "Validating sidecar encoders..."
& $AvifencSrc --version | Out-Null
if ($LASTEXITCODE -ne 0) {
    throw "avifenc smoke check failed with exit code $LASTEXITCODE"
}
& $CjxlSrc --version | Out-Null
if ($LASTEXITCODE -ne 0) {
    throw "cjxl smoke check failed with exit code $LASTEXITCODE"
}

$OutPath = Join-Path $RepoRoot $OutputDir
if (Test-Path $OutPath) {
    Remove-Item $OutPath -Recurse -Force
}
New-Item -ItemType Directory -Path $OutPath -Force | Out-Null

$PortableName = "PageVault-v$Version-windows-x64-portable"
$StagingDir = Join-Path $OutPath $PortableName
New-Item -ItemType Directory -Path $StagingDir -Force | Out-Null

Copy-Item $ReleaseExe (Join-Path $StagingDir "pagevault.exe") -Force
Copy-Item $AvifencSrc (Join-Path $StagingDir "avifenc.exe") -Force
Copy-Item $CjxlSrc (Join-Path $StagingDir "cjxl.exe") -Force
Copy-Item (Join-Path $RepoRoot "LICENSE") (Join-Path $StagingDir "LICENSE") -Force
Copy-Item (Join-Path $RepoRoot "THIRD_PARTY_LICENSES.md") (Join-Path $StagingDir "THIRD_PARTY_LICENSES.md") -Force
Copy-Item (Join-Path $RepoRoot "README.md") (Join-Path $StagingDir "README.md") -Force

$PortableNotes = @"
PageVault v$Version (Windows x64 Portable)
==========================================

How to run:
1. Extract the entire archive to a writable folder (e.g., C:\Tools\PageVault).
2. Launch pagevault.exe.
   - Keep avifenc.exe and cjxl.exe in the same folder as pagevault.exe so AVIF and JPEG XL encoding work out of the box.

Data & Logs:
- Settings & plugins: %APPDATA%\com.luans.pagevault and %APPDATA%\PageVault\plugins
- Execution logs:     %LOCALAPPDATA%\com.luans.pagevault\logs
- Default folders:    Documents\PageVault\{Inbox, Library, Optimized}

Integrity Verification:
Compare the SHA-256 hash of downloaded archives against SHA256SUMS.txt using PowerShell:
  Get-FileHash .\PageVault-v$Version-windows-x64-portable.zip -Algorithm SHA256

License: GNU GPL-3.0 (see LICENSE and THIRD_PARTY_LICENSES.md)
"@

$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllText((Join-Path $StagingDir "PORTABLE.txt"), $PortableNotes, $Utf8NoBom)

$PortableZip = Join-Path $OutPath "$PortableName.zip"
Add-Type -AssemblyName System.IO.Compression.FileSystem
[System.IO.Compression.ZipFile]::CreateFromDirectory(
    $StagingDir,
    $PortableZip,
    [System.IO.Compression.CompressionLevel]::Optimal,
    $false
)
Remove-Item $StagingDir -Recurse -Force

if (-not $SkipInstallers) {
    $NsisDir = Join-Path $RepoRoot "src-tauri\target\release\bundle\nsis"
    $MsiDir = Join-Path $RepoRoot "src-tauri\target\release\bundle\msi"
    $InstallerCount = 0

    if (Test-Path $NsisDir) {
        Get-ChildItem $NsisDir -Filter "*.exe" -File | ForEach-Object {
            Copy-Item $_.FullName (Join-Path $OutPath $_.Name) -Force
            $InstallerCount++
        }
    }
    if (Test-Path $MsiDir) {
        Get-ChildItem $MsiDir -Filter "*.msi" -File | ForEach-Object {
            Copy-Item $_.FullName (Join-Path $OutPath $_.Name) -Force
            $InstallerCount++
        }
    }

    if ($InstallerCount -eq 0) {
        throw "No NSIS (.exe) or MSI (.msi) installers were found under src-tauri\target\release\bundle."
    }
}

$ArtifactFiles = Get-ChildItem $OutPath -File | Where-Object { $_.Name -ne "SHA256SUMS.txt" } | Sort-Object Name
$SumLines = New-Object System.Collections.Generic.List[string]
foreach ($file in $ArtifactFiles) {
    $hash = (Get-FileHash $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    $SumLines.Add("$hash  $($file.Name)")
}

$SumsPath = Join-Path $OutPath "SHA256SUMS.txt"
[System.IO.File]::WriteAllLines($SumsPath, $SumLines, $Utf8NoBom)

# Verify SHA256SUMS.txt matches every artifact
$WrittenLines = Get-Content $SumsPath
foreach ($line in $WrittenLines) {
    if ($line -match '^([0-9a-f]{64})  (.+)$') {
        $expectedHash = $matches[1]
        $targetFile = Join-Path $OutPath $matches[2]
        if (-not (Test-Path $targetFile)) {
            throw "SHA256SUMS verification failed: missing file $($matches[2])"
        }
        $actualHash = (Get-FileHash $targetFile -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($actualHash -ne $expectedHash) {
            throw "SHA256SUMS mismatch for $($matches[2]): expected $expectedHash, got $actualHash"
        }
    } else {
        throw "Invalid SHA256SUMS line: $line"
    }
}

Write-Host ""
Write-Host "Release artifacts ready in ${OutPath}:"
Get-ChildItem $OutPath -File | Sort-Object Name | Format-Table Name, Length -AutoSize
