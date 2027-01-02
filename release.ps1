<#
.SYNOPSIS
    Automates Pumpkin Launcher release builds: bumps version in Cargo.toml & tauri.conf.json,
    builds frontend & release binary (--features custom-protocol), creates portable .zip,
    and prints SHA-256 checksums ready to paste into the Pumpkin Web /admin panel.

.EXAMPLE
    .\release.ps1 -Version 0.3.0
    .\release.ps1 -Version 0.3.0 -SkipTests
#>
param(
    [Parameter(Mandatory = $true)]
    [ValidatePattern('^\d+\.\d+\.\d+$')]
    [string]$Version,

    [switch]$SkipTests
)

$ErrorActionPreference = "Stop"

$LauncherRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
$CargoToml    = Join-Path $LauncherRoot "src-tauri\Cargo.toml"
$TauriConf    = Join-Path $LauncherRoot "src-tauri\tauri.conf.json"
$ReleaseExe   = Join-Path $LauncherRoot "src-tauri\target\release\pumpkincraft-tauri.exe"
$PortableDir  = Join-Path $LauncherRoot "portable\PumpkinLauncher"
$PortableExe  = Join-Path $PortableDir "PLauncher.exe"
$LegacyExe    = Join-Path $PortableDir "PumpkinLauncher.exe"
$ZipLatest    = Join-Path $LauncherRoot "portable\PLauncher-Portable.zip"
$ZipVersioned = Join-Path $LauncherRoot "portable\PLauncher-Portable-v$Version.zip"
$ChecksumFile = Join-Path $LauncherRoot "portable\release-v$Version-checksums.txt"

# Ensure Cargo & MinGW GCC toolchain are on PATH
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:LOCALAPPDATA\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.MSVCRT_Microsoft.Winget.Source_8wekyb3d8bbwe\mingw64\bin;$env:PATH"

Write-Host "`n=== [1/6] Updating version to v$Version ===" -ForegroundColor Cyan

$utf8NoBom = New-Object System.Text.UTF8Encoding($false)

# Update Cargo.toml [package] version (first match only, UTF-8 without BOM)
$cargoText = [System.IO.File]::ReadAllText($CargoToml)
$cargoUpdated = [regex]::Replace($cargoText, '(?m)^version\s*=\s*"[^"]+"', "version = `"$Version`"", 1)
[System.IO.File]::WriteAllText($CargoToml, $cargoUpdated, $utf8NoBom)

# Update tauri.conf.json version (UTF-8 without BOM — serde_json rejects BOM)
$tauriText = [System.IO.File]::ReadAllText($TauriConf)
$tauriUpdated = [regex]::Replace($tauriText, '"version"\s*:\s*"[^"]+"', "`"version`": `"$Version`"", 1)
[System.IO.File]::WriteAllText($TauriConf, $tauriUpdated, $utf8NoBom)

Write-Host "Updated Cargo.toml & tauri.conf.json -> $Version" -ForegroundColor Green

Write-Host "`n=== [2/6] Building Frontend (tsc && vite build) ===" -ForegroundColor Cyan
npm.cmd run build --prefix $LauncherRoot
if ($LASTEXITCODE -ne 0) { throw "Frontend build failed." }

if (-not $SkipTests) {
    Write-Host "`n=== [3/6] Running Rust Unit Tests ===" -ForegroundColor Cyan
    cargo test --manifest-path $CargoToml
    if ($LASTEXITCODE -ne 0) { throw "cargo test failed." }
} else {
    Write-Host "`n=== [3/6] Skipping Rust Unit Tests (-SkipTests) ===" -ForegroundColor Yellow
}

Write-Host "`n=== [4/6] Stopping running Pumpkin Launcher instances ===" -ForegroundColor Cyan
Get-Process -Name "PLauncher","PumpkinLauncher","pumpkincraft-tauri" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue

Write-Host "`n=== [5/6] Building Tauri Release Binary (--features custom-protocol) ===" -ForegroundColor Cyan
cargo build --release --manifest-path $CargoToml --features custom-protocol
if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed." }

Write-Host "`n=== [6/6] Packaging Clean Portable Zip & Computing SHA-256 ===" -ForegroundColor Cyan
Get-Process -Name "PLauncher","PumpkinLauncher","pumpkincraft-tauri" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 600
New-Item -ItemType Directory -Force -Path $PortableDir | Out-Null
Copy-Item -Force $ReleaseExe $PortableExe
# Remove legacy PumpkinLauncher.exe and duplicate raw Cargo .exe so only portable/PumpkinLauncher/PLauncher.exe exists
Remove-Item -Force $LegacyExe -ErrorAction SilentlyContinue
Remove-Item -Force $ReleaseExe -ErrorAction SilentlyContinue

$bundleFiles = @($PortableExe)
foreach ($companion in @("WebView2Loader.dll", "README-PORTABLE.txt")) {
    $p = Join-Path $PortableDir $companion
    if (Test-Path $p) { $bundleFiles += $p }
}

if (Test-Path $ZipLatest)    { Remove-Item -Force $ZipLatest }
if (Test-Path $ZipVersioned) { Remove-Item -Force $ZipVersioned }

Compress-Archive -Path $bundleFiles -DestinationPath $ZipVersioned -Force
Copy-Item -Force $ZipVersioned $ZipLatest

$zipHash = (Get-FileHash -Path $ZipVersioned -Algorithm SHA256).Hash.ToLower()
$exeHash = (Get-FileHash -Path $PortableExe -Algorithm SHA256).Hash.ToLower()
$zipMB   = [math]::Round((Get-Item $ZipVersioned).Length / 1MB, 2)
$exeMB   = [math]::Round((Get-Item $PortableExe).Length / 1MB, 2)

$summary = @"
Pumpkin Launcher v$Version Release Artifacts
Generated: $(Get-Date -Format "yyyy-MM-dd HH:mm:ss")

[1] Portable ZIP (Disarankan untuk upload ke GitHub Releases / R2)
    File   : $ZipVersioned ($zipMB MB)
    SHA-256: $zipHash

[2] Standalone EXE (Alternatif direct .exe)
    File   : $PortableExe ($exeMB MB)
    SHA-256: $exeHash

Langkah publish di Admin Web (/admin -> Launcher Updates & Patch Notes):
1. Upload file ZIP (atau EXE) di atas ke GitHub Releases / R2 / Web Hosting.
2. Di /admin isi:
   - Versi Terbaru      : $Version
   - Link Download      : <Direct URL ke file yang di-upload>
   - SHA-256 Checksum   : <Paste SHA-256 file yang sesuai di atas>
3. Klik 'Simpan Pengaturan' dan buat Patch Note v$Version.
"@

[System.IO.File]::WriteAllText($ChecksumFile, $summary, $utf8NoBom)
Write-Host "`n$summary" -ForegroundColor Green
Write-Host "Checksum saved to: $ChecksumFile" -ForegroundColor DarkGray
