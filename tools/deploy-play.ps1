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

# The compiled replacements themselves (`target\shader-replace`). The HLSL
# sources are not copied in: the folder is read as replacements and a `.hlsl`
# is not one (it is refused by name, and a package's 100 of them put 100
# warnings on every start). They live in `shaders\replace` in the repo.
$builtReplace = Join-Path $repo 'target\shader-replace'
$dstReplace = Join-Path $bin 'shader-replace'
if (Test-Path -LiteralPath $builtReplace) {
    New-Item -ItemType Directory -Force -Path $dstReplace | Out-Null
    Get-ChildItem -LiteralPath $builtReplace -File -Filter '*.dxil' |
        ForEach-Object { Copy-Item $_.FullName (Join-Path $dstReplace $_.Name) -Force }
    foreach ($side in @('*.views', '*.interface')) {
        Get-ChildItem -LiteralPath $builtReplace -File -Filter $side |
            ForEach-Object { Copy-Item $_.FullName (Join-Path $dstReplace $_.Name) -Force }
    }
    foreach ($sub in @('heap-2097152', 'nvidia-od', 'rt-counts')) {
        $from = Join-Path $builtReplace $sub
        if (Test-Path -LiteralPath $from) {
            $to = Join-Path $dstReplace $sub
            New-Item -ItemType Directory -Force -Path $to | Out-Null
            Get-ChildItem -LiteralPath $from -File -Filter '*.dxil' |
                ForEach-Object { Copy-Item $_.FullName (Join-Path $to $_.Name) -Force }
            Get-ChildItem -LiteralPath $from -File -Filter '*.views' -ErrorAction SilentlyContinue |
                ForEach-Object { Copy-Item $_.FullName (Join-Path $to $_.Name) -Force }
            $deep = Join-Path $from 'heap-2097152'
            if (Test-Path -LiteralPath $deep) {
                $toDeep = Join-Path $to 'heap-2097152'
                New-Item -ItemType Directory -Force -Path $toDeep | Out-Null
                Get-ChildItem -LiteralPath $deep -File -Filter '*.dxil' |
                    ForEach-Object { Copy-Item $_.FullName (Join-Path $toDeep $_.Name) -Force }
            }
        }
    }
}
# A package carried a copy of the sources before: take them out, so the folder
# holds only what the engine reads. Matched by extension in the loop, never
# with -Include: `-Include` beside -LiteralPath keeps no filter and deletes
# every file of the folder (it did, once, and the title then ran its ray
# tracing with no replacement at all: cars burned white).
Get-ChildItem -LiteralPath $dstReplace -Recurse -File -ErrorAction SilentlyContinue |
    Where-Object { $_.Extension -in @('.hlsl', '.hlsli') } |
    Remove-Item -Force -ErrorAction SilentlyContinue
$kept = @(Get-ChildItem -LiteralPath $dstReplace -Recurse -File -ErrorAction SilentlyContinue)
if (-not ($kept | Where-Object { $_.Extension -eq '.dxil' })) {
    throw "deploy: $dstReplace has no .dxil after the copy; the title would run without its ray tracing replacements"
}

$buildTxt = Join-Path $PlayRoot 'BUILD.txt'
@(
    'ShadeX v1.0.32 - Windows NVIDIA'
    'Official builds: https://github.com/cristoferarango/ShadeX'
    'Play with series-x-pc.cmd. Saves stay in data\.'
    'Profile: 4K (3840x2160) + DLSS Quality scale, frame_rate 30, FG 2x (~60).'
) | Set-Content -LiteralPath $buildTxt -Encoding UTF8

Get-Item (Join-Path $bin 'shadex.exe') | Select-Object FullName, Length, LastWriteTime
Write-Host "deployed to $bin"
