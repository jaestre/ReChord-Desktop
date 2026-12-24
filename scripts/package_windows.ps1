<#
.SYNOPSIS
  Packages ReChord PC for Windows as a Portable ZIP and (if Inno Setup is installed)
  a Windows Setup installer, automatically fetching the latest FFmpeg, FFprobe,
  yt-dlp, and Deno JS runtime into `bin\`.
.EXAMPLE
  .\scripts\package_windows.ps1 -Tag v1.18
#>
param(
    [string]$Tag = "v1.18",
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
Set-Location $RepoRoot

if (-not $SkipBuild) {
    Write-Host "[1/4] Building ReChord PC (--release)..."
    cargo build --release
}

$exePath = Join-Path $RepoRoot "target\release\rechord.exe"
if (-not (Test-Path $exePath)) {
    throw "Release binary not found at $exePath. Run without -SkipBuild first."
}

$distDir = Join-Path $RepoRoot "dist"
$toolsDir = Join-Path $distDir "bin"
$dlDir = Join-Path $distDir "_dl"
New-Item -ItemType Directory -Force -Path $toolsDir, $dlDir | Out-Null

Write-Host "[2/4] Downloading latest FFmpeg (GPL), FFprobe, yt-dlp, and Deno..."
$ffmpegZip = Join-Path $dlDir "ffmpeg.zip"
Invoke-WebRequest -Uri "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip" -OutFile $ffmpegZip
$ffmpegOut = Join-Path $dlDir "ffmpeg_extract"
if (Test-Path $ffmpegOut) { Remove-Item $ffmpegOut -Recurse -Force }
Expand-Archive -Path $ffmpegZip -DestinationPath $ffmpegOut -Force
$ffmpegBin = Get-ChildItem -Path $ffmpegOut -Recurse -Filter "ffmpeg.exe" | Select-Object -First 1
$ffprobeBin = Get-ChildItem -Path $ffmpegOut -Recurse -Filter "ffprobe.exe" | Select-Object -First 1
$ffmpegLic = Get-ChildItem -Path $ffmpegOut -Recurse -Filter "LICENSE.txt" | Select-Object -First 1
Copy-Item $ffmpegBin.FullName (Join-Path $toolsDir "ffmpeg.exe") -Force
Copy-Item $ffprobeBin.FullName (Join-Path $toolsDir "ffprobe.exe") -Force
if ($ffmpegLic) { Copy-Item $ffmpegLic.FullName (Join-Path $toolsDir "FFMPEG-LICENSE.txt") -Force }

Invoke-WebRequest -Uri "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe" -OutFile (Join-Path $toolsDir "yt-dlp.exe")

$denoZip = Join-Path $dlDir "deno.zip"
Invoke-WebRequest -Uri "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip" -OutFile $denoZip
Expand-Archive -Path $denoZip -DestinationPath $toolsDir -Force

Write-Host "[3/4] Creating Portable ZIP..."
$portStage = Join-Path $distDir "ReChord-PC-$Tag-Windows-Portable"
if (Test-Path $portStage) { Remove-Item $portStage -Recurse -Force }
New-Item -ItemType Directory -Force -Path (Join-Path $portStage "bin") | Out-Null
Copy-Item $exePath (Join-Path $portStage "rechord.exe") -Force
Copy-Item (Join-Path $RepoRoot "LICENSE") (Join-Path $portStage "LICENSE") -Force
Copy-Item (Join-Path $RepoRoot "macos\portable.txt") (Join-Path $portStage "portable.txt") -Force
Copy-Item (Join-Path $toolsDir "*") (Join-Path $portStage "bin") -Force

$portableZip = Join-Path $distDir "ReChord-PC-$Tag-Windows-Portable.zip"
if (Test-Path $portableZip) { Remove-Item $portableZip -Force }
Compress-Archive -Path $portStage -DestinationPath $portableZip -CompressionLevel Optimal
Write-Host "  -> $portableZip"

Write-Host "[4/4] Building Inno Setup Installer (if ISCC.exe is installed)..."
$instStage = Join-Path $distDir "installer_stage"
if (Test-Path $instStage) { Remove-Item $instStage -Recurse -Force }
New-Item -ItemType Directory -Force -Path (Join-Path $instStage "bin") | Out-Null
Copy-Item $exePath (Join-Path $instStage "rechord.exe") -Force
Copy-Item (Join-Path $RepoRoot "LICENSE") (Join-Path $instStage "LICENSE") -Force
Copy-Item (Join-Path $toolsDir "*") (Join-Path $instStage "bin") -Force

$iscc = Get-Command iscc.exe -ErrorAction SilentlyContinue
if (-not $iscc -and (Test-Path "C:\Program Files (x86)\Inno Setup 6\ISCC.exe")) {
    $iscc = Get-Item "C:\Program Files (x86)\Inno Setup 6\ISCC.exe"
}
if ($iscc) {
    $cleanVer = ($Tag -replace '^v', '') -replace '-.*$', ''
    if ($cleanVer -notmatch '^\d+\.\d+\.\d+') { $cleanVer = "1.18.0" }
    & $iscc.FullName "/DMyAppVersion=$cleanVer" "/DMyAppTag=$Tag" "/DStageDir=$instStage" "/DOutDir=$distDir" (Join-Path $RepoRoot "installer\ReChord.iss")
    Write-Host "  -> $distDir\ReChord-PC-$Tag-Windows-Setup.exe"
} else {
    Write-Warning "Inno Setup 6 (ISCC.exe) not found — skipped Setup.exe (Portable ZIP is ready)."
}
