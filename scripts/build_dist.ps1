$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $repoRoot
try {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        $defaultCargoBin = if ($env:CARGO_HOME) {
            Join-Path $env:CARGO_HOME "bin"
        } else {
            Join-Path $HOME ".cargo\bin"
        }
        if (Test-Path $defaultCargoBin) {
            $env:PATH = "$defaultCargoBin;$env:PATH"
        }
    }

    $targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $repoRoot "target" }
    $releaseDir = Join-Path $targetDir "release"

    Write-Host "[Zero] Step 1/2: Building ZeroThumb.dll (Windows Shell IThumbnailProvider)..."
    cargo build --release -p zero-thumb
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release -p zero-thumb failed ($LASTEXITCODE)" }

    $thumbDll = Join-Path $releaseDir "ZeroThumb.dll"
    if (-not (Test-Path $thumbDll)) { throw "ZeroThumb.dll not found at $thumbDll" }

    Write-Host "[Zero] Step 2/2: Building Zero.exe with embedded ZeroThumb.dll..."
    $env:ZERO_EMBED_THUMB_DLL = $thumbDll
    try {
        cargo build --release -p zero-viewer
        if ($LASTEXITCODE -ne 0) { throw "cargo build --release -p zero-viewer failed ($LASTEXITCODE)" }
    } finally {
        Remove-Item Env:ZERO_EMBED_THUMB_DLL -ErrorAction SilentlyContinue
    }

    $distDir = Join-Path $repoRoot "dist"
    New-Item -ItemType Directory -Force -Path $distDir | Out-Null

    Copy-Item -Force (Join-Path $releaseDir "Zero.exe") (Join-Path $distDir "Zero.exe")
    Copy-Item -Force (Join-Path $repoRoot "zero.example.toml") (Join-Path $distDir "zero.example.toml")
    Get-ChildItem -LiteralPath $distDir -Filter "*.dll" -ErrorAction SilentlyContinue | Remove-Item -Force

    $srcFonts = Join-Path $repoRoot "assets\fonts"
    $distFonts = Join-Path $distDir "fonts"
    if (Test-Path $srcFonts) {
        New-Item -ItemType Directory -Force -Path $distFonts | Out-Null
        foreach ($fn in @("HarmonyOS_Sans_SC_Regular.ttf", "HarmonyOS_Sans_SC_Bold.ttf", "LICENSE-HarmonyOS-Sans.txt")) {
            $fp = Join-Path $srcFonts $fn
            if (Test-Path $fp) {
                Copy-Item -Force $fp (Join-Path $distFonts $fn)
            }
        }
    }

    Get-Item (Join-Path $distDir "Zero.exe") |
        Select-Object Name, @{N="SizeMB";E={[math]::Round($_.Length/1MB, 2)}}, LastWriteTime |
        Format-Table -AutoSize
} finally {
    Pop-Location
}
