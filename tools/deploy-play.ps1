# Deploy ShadeX release build + shader-replace into the play package.
# Source of truth: this repo. Play package only receives binaries/assets.

param(
    [string]$PlayRoot = ''
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
if (-not $PlayRoot) {
    $PlayRoot = Join-Path (Split-Path -Parent $repo) 'larp-v1.3.0-rc.1-windows-FULL\Larp'
}

$exe = Join-Path $repo 'target\release\shadex.exe'
$bin = Join-Path $PlayRoot 'bin'
if (-not (Test-Path -LiteralPath $exe)) {
    throw "no release build at $exe — run _build-shadex.cmd first"
}
if (-not (Test-Path -LiteralPath $bin)) {
    throw "play package bin missing: $bin"
}

Get-Process shadex, larp -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Seconds 1

Copy-Item -LiteralPath $exe -Destination (Join-Path $bin 'shadex.exe') -Force
Copy-Item -LiteralPath $exe -Destination (Join-Path $bin 'larp.exe') -Force

# Sync HLSL sources used to rebuild replace DXIL (bin already has compiled .dxil).
$srcReplace = Join-Path $repo 'shaders\replace'
$dstReplace = Join-Path $bin 'shader-replace'
if (Test-Path -LiteralPath $srcReplace) {
    New-Item -ItemType Directory -Force -Path $dstReplace | Out-Null
    # Keep existing .dxil; copy any newer sidecar docs/HLSL for reference if present.
    Get-ChildItem -LiteralPath $srcReplace -File -Filter '*.hlsl' -ErrorAction SilentlyContinue |
        ForEach-Object { Copy-Item $_.FullName (Join-Path $dstReplace $_.Name) -Force -ErrorAction SilentlyContinue }
}

$buildTxt = Join-Path $PlayRoot 'BUILD.txt'
@(
    'ShadeX v1.0.10 - Windows NVIDIA'
    'Official builds: https://github.com/cristoferarango/ShadeX'
    'Play with series-x-pc.cmd. Saves stay in data\.'
    'Profile: 4K (3840x2160) + DLSS Quality scale, frame_rate 30, FG 2x (~60).'
) | Set-Content -LiteralPath $buildTxt -Encoding UTF8

Get-Item (Join-Path $bin 'shadex.exe') | Select-Object FullName, Length, LastWriteTime
Write-Host "deployed to $bin"
