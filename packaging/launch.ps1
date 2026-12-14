# Starts the game with the program in this folder.
# ShadeX Series X PC — salida = el monitor (auto), DLSS scale, 30 base.
# Source of truth for flags: ShadeX\tools\shadex-series-x.env (repo).

# -Exe: the program to start (shadex.exe by default; a kept build such as
# shadex.before-records8.exe for a measurement). -Sesion: names this run's
# logs (logs\play-<Sesion>.log and logs\hitch-<Sesion>.log) so two measured
# sessions never overwrite each other; empty keeps the usual logs\play.log.
param([switch]$Intro, [switch]$SeriesS, [switch]$SeriesX, [switch]$Medir, [switch]$Comprobar, [string]$Exe = 'shadex.exe', [string]$Sesion = '')

$ErrorActionPreference = 'Stop'
$bin = $PSScriptRoot
$here = Split-Path -Parent $bin

# Game directory
$gameFile = Join-Path $here 'game-dir.txt'

if (-not (Test-Path $gameFile)) {
    throw 'no game-dir.txt: run configure.cmd first'
}

$gameDir = (Get-Content $gameFile -TotalCount 1).Trim()
$title = Join-Path $gameDir 'game_scarlett_master.exe'

if (-not (Test-Path $title)) {
    throw "no game at ${title}: run configure.cmd again"
}

# Read options.ini
$ini = Join-Path $here 'options.ini'

$opt = @{
    frame_rate = '30'
    stream_budget = 'default'
    # default = toda la VRAM. 8192 solo para prueba 8 GB (series-x-8gb-test.cmd).
    card_budget = 'default'
    # free = los hilos del título corren en todos los procesadores (Windows
    # los reparte); fast = atados a los mejores núcleos; title = máscaras de
    # la consola traducidas. free por defecto: atado, el mundo gastaba los 16
    # procesadores atados y dejaba otros 16 vacíos.
    cores = 'free'
    # auto = el tamano del monitor, detectado al arrancar (recomendado).
    # Un tamano del motor (3840x2160, 3440x1440, 2560x1440, 1920x1080, ...)
    # lo fija a mano.
    monitor = 'auto'
    # auto = la escala que da un render de clase 1440p sin pasarse (recomendado).
    # O bien native, ultra quality, quality, balanced, performance,
    # ultra performance.
    upscaler_mode = 'auto'
    # Que reescala: auto, off, dlss, fsr, dittosr.
    upscaler = 'auto'
    # Fotogramas generados entre los del titulo: auto, off, 2x ... 6x.
    frame_generation = 'auto'
    # Quien los genera: auto, dlss, fsr, mvfg, ditto.
    frame_generator = 'auto'
    # NVIDIA Reflex: auto, off, on, boost.
    reflex = 'auto'
    # Nitidez del reescalado: auto, off, 0.1 ... 1.
    sharpening = 'auto'
    # Salida HDR10: auto, off, on.
    hdr = 'auto'
    # Detalle de texturas: auto, full, 1 level down, 2 levels down.
    texture_detail = 'auto'
    # Consola emulada: series-x o series-s.
    console = 'series-x'
}

if (Test-Path $ini) {
    foreach ($line in Get-Content $ini) {
        $t = ($line -replace '[;#].*$', '').Trim()

        if (-not $t) {
            continue
        }

        $k, $v = $t -split '=', 2 | ForEach-Object {
            $_.Trim().ToLowerInvariant()
        }

        if ($null -eq $v -or -not $opt.ContainsKey($k)) {
            Write-Warning "${ini}: skipped, not an option of this version: $line"
            continue
        }

        $opt[$k] = $v
    }
}

# Validate options
if ($opt['frame_rate'] -notin '30', '40', '60') {
    throw "${ini}: frame_rate is 30, 40 or 60, not $($opt['frame_rate'])"
}

if ($opt['stream_budget'] -notmatch '^(default|[1-9][0-9]{0,6})$') {
    throw "${ini}: stream_budget is default or a number of MB, not $($opt['stream_budget'])"
}

if ($opt['cores'] -notin 'fast', 'free', 'title') {
    throw "${ini}: cores is fast, free or title, not $($opt['cores'])"
}

if ($opt['card_budget'] -notmatch '^(default|[1-9][0-9]{0,6})$') {
    throw "${ini}: card_budget is default or a number of MB, not $($opt['card_budget'])"
}

# Las de imagen: si no son "auto", tienen que ser un valor que el motor conozca.
$imageKeys = @{
    upscaler         = @('auto', 'off', 'dlss', 'fsr', 'dittosr')
    frame_generation = @('auto', 'off', '2x', '3x', '4x', '5x', '6x')
    frame_generator  = @('auto', 'dlss', 'fsr', 'mvfg', 'ditto')
    reflex           = @('auto', 'off', 'on', 'boost')
    sharpening       = @('auto', 'off', '0.1', '0.2', '0.3', '0.4', '0.5', '0.6', '0.7', '0.8', '0.9', '1')
    hdr              = @('auto', 'off', 'on')
    texture_detail   = @('auto', 'full', '1 level down', '2 levels down')
    console          = @('series-x', 'series-s')
}
foreach ($k in $imageKeys.Keys) {
    if ($opt[$k] -notin $imageKeys[$k]) {
        throw "${ini}: $k is one of $($imageKeys[$k] -join ', '), not $($opt[$k])"
    }
}
# El generador de fotogramas necesita un reescalado que lo alimente.
if ($opt['frame_generation'] -ne 'auto' -and $opt['frame_generation'] -ne 'off' -and $opt['upscaler'] -eq 'off') {
    throw "${ini}: frame_generation = $($opt['frame_generation']) needs upscaler = dlss, fsr or dittosr"
}

# Clear previous SHADEX environment variables
Get-ChildItem env:SHADEX_* | ForEach-Object {
    Remove-Item "env:$($_.Name)"
}

# Main configuration
$env:SHADEX_CACHE_DIR = Join-Path $here 'cache'
$env:SHADEX_DATA_DIR = Join-Path $here 'data'
$env:SHADEX_FRAME_RATE = $opt['frame_rate']
$env:SHADEX_DLSS_PATH = Join-Path $bin 'dlss'
$env:SHADEX_FSR_PATH = Join-Path $bin 'fsr'
$env:SHADEX_DS_TRIGGERS = '1'
# PC teclado+raton
$env:SHADEX_CONTROLS = 'mnk'
# keys = teclas en botones; stick izq. con left_stick_drag = icono de raton
$env:SHADEX_PROMPTS = 'keys'
$env:SHADEX_TRAINER = '0'
$env:SHADEX_EXPERIMENTAL_VIRTUAL_HUD = '0'
$env:SHADEX_VEHICLE_AUTO_CENTER = '0'
$env:SHADEX_MOUSE_CAMERA = 'direct'

# --- Series X PC: 30 FPS estables en 8–12 GB (Vodka/Larp: share+pack+FG room+residency).
# Cap = options.ini (default 30). Look: GI Ray Traced en high — VRAM se corta en heaps, no en look.
#
# Salida = EL MONITOR, detectado al arrancar (nada fijo aqui). El motor solo
# acepta siete tamanos, asi que se elige el del panel cuando esta en la lista
# y, si no, el mayor que quepa sin escalar hacia arriba de mas.
#
# Por que importa (medido en una hora de partida): con salida 4K sobre un panel
# 3440x1440 el juego reescalaba a 8,3 MP y Windows lo volvia a bajar a 5 MP:
# 12,0 MP de trabajo por cuadro y 42,3 ms de mediana (23,6 fps), con la GPU sin
# descansar ni 2 ms. A 3440x1440 son 7,9 MP (-34%) y los pixeles llegan 1:1 a la
# pantalla, sin el doble escalado.
#
# monitor = auto (defecto: lo detecta) | un tamano del motor (ej. 3840x2160)
#           elige a mano; "auto" es lo recomendado.
function Get-MonitorMode {
    # Tamano nativo del monitor principal por la via de Windows (sin C# ni
    # dependencias): SystemInformation no esta, asi que se pregunta al driver.
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class ShadexDisplay {
    [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
    public struct DISPLAY_DEVICE {
        public int cb;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst=32)] public string DeviceName;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst=128)] public string DeviceString;
        public int StateFlags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst=128)] public string DeviceID;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst=128)] public string DeviceKey;
    }
    [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
    public struct DEVMODE {
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst=32)] public string dmDeviceName;
        public short dmSpecVersion, dmDriverVersion, dmSize, dmDriverExtra;
        public int dmFields, dmPositionX, dmPositionY, dmDisplayOrientation, dmDisplayFixedOutput;
        public short dmColor, dmDuplex, dmYResolution, dmTTOption, dmCollate;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst=32)] public string dmFormName;
        public short dmLogPixels;
        public int dmBitsPerPel, dmPelsWidth, dmPelsHeight, dmDisplayFlags, dmDisplayFrequency;
        public int dmICMMethod, dmICMIntent, dmMediaType, dmDitherType, dmReserved1, dmReserved2, dmPanningWidth, dmPanningHeight;
    }
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    public static extern bool EnumDisplayDevices(string device, uint n, ref DISPLAY_DEVICE dd, uint flags);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    public static extern bool EnumDisplaySettings(string device, int mode, ref DEVMODE dm);
    // El tamano con el que el escritorio esta ahora: lo que el panel muestra
    // y a lo que el juego va a presentar.
    public static int[] DesktopSize() {
        var dd = new DISPLAY_DEVICE(); dd.cb = Marshal.SizeOf(dd);
        for (uint i = 0; EnumDisplayDevices(null, i, ref dd, 1); i++) {
            if ((dd.StateFlags & 0x1) != 0) {        // DISPLAY_DEVICE_ATTACHED_TO_DESKTOP
                var dm = new DEVMODE(); dm.dmSize = (short)Marshal.SizeOf(dm);
                if (EnumDisplaySettings(dd.DeviceName, -1, ref dm)) {   // ENUM_CURRENT_SETTINGS
                    return new int[] { dm.dmPelsWidth, dm.dmPelsHeight, dm.dmDisplayFrequency };
                }
            }
            dd.cb = Marshal.SizeOf(dd);
        }
        return new int[0];
    }
}
'@ -ErrorAction SilentlyContinue
    if (-not ('ShadexDisplay' -as [type])) { return $null }
    $m = [ShadexDisplay]::DesktopSize()
    if (-not $m -or $m.Length -lt 2) { return $null }
    return [pscustomobject]@{ Width = $m[0]; Height = $m[1]; Hz = $(if ($m.Length -ge 3) { $m[2] } else { 0 }) }
}

# Tamanos que el motor acepta (shadex-game settings: la lista del titulo).
$engineSizes = @(
    @{ W = 3840; H = 2160; Text = '3840x2160' },
    @{ W = 5120; H = 1440; Text = '5120x1440' },
    @{ W = 3440; H = 1440; Text = '3440x1440' },
    @{ W = 3840; H = 1200; Text = '3840x1200' },
    @{ W = 2560; H = 1440; Text = '2560x1440' },
    @{ W = 1920; H = 1080; Text = '1920x1080' },
    @{ W = 1664; H = 936;  Text = '1664x936'  },
    @{ W = 1280; H = 720;  Text = '1280x720'  }
)

$monitor = Get-MonitorMode
$askedRes = if ($opt.ContainsKey('monitor')) { $opt['monitor'] } else { 'auto' }

$outSize = $null
if ($askedRes -and $askedRes -ne 'auto') {
    $outSize = $engineSizes | Where-Object { $_.Text -eq $askedRes } | Select-Object -First 1
    if (-not $outSize) {
        throw "options.ini: monitor is auto or one of $($engineSizes.Text -join ', '), not $askedRes"
    }
} elseif ($monitor) {
    # El del panel si el motor lo tiene; si no, el mayor que no pase del panel
    # ni quede muy por debajo (evita reescalar hacia arriba y difuminar).
    $exact = $engineSizes | Where-Object { $_.W -eq $monitor.Width -and $_.H -eq $monitor.Height } | Select-Object -First 1
    if ($exact) {
        $outSize = $exact
    } else {
        $panelPixels = $monitor.Width * $monitor.Height
        $outSize = $engineSizes |
            Where-Object { ($_.W * $_.H) -le $panelPixels } |
            Sort-Object { $_.W * $_.H } -Descending |
            Select-Object -First 1
        if (-not $outSize) { $outSize = $engineSizes | Where-Object { $_.Text -eq '1280x720' } | Select-Object -First 1 }
    }
} else {
    # Sin monitor legible: 1080p, el tamano mas seguro despues de 720p.
    $outSize = $engineSizes | Where-Object { $_.Text -eq '1920x1080' } | Select-Object -First 1
}

# La escala del upscaler, por los pixels que el panel muestra de verdad: se
# busca un render interno de clase 1440p (>= 2,2 MP) y, si el panel es 4K,
# el que deja ~3,7 MP. Se elige de la lista del motor, no a mano.
$panelPixels = if ($monitor) { $monitor.Width * $monitor.Height } else { $outSize.W * $outSize.H }
# Escalas de la busqueda automatica (sin "native": ese es una eleccion a mano,
# porque renderizar a tamano completo no es "buscar un render de clase 1440p").
$scaleChoices = @(
    @{ Text = 'ultra quality'; Value = 0.77 },
    @{ Text = 'quality';       Value = 2.0 / 3.0 },
    @{ Text = 'balanced';      Value = 0.58 },
    @{ Text = 'performance';   Value = 0.5 },
    @{ Text = 'ultra performance'; Value = 1.0 / 3.0 }
)
# Todo lo que se puede pedir a mano: lo de arriba mas native (1:1, solo
# antialiasing por el upscaler).
$allScales = @(@{ Text = 'native'; Value = 1.0 }) + $scaleChoices
$askedScale = if ($opt.ContainsKey('upscaler_mode')) { $opt['upscaler_mode'] } else { 'auto' }
$outScale = $null
if ($askedScale -and $askedScale -ne 'auto') {
    $outScale = $allScales | Where-Object { $_.Text -eq $askedScale } | Select-Object -First 1
    if (-not $outScale) {
        throw "options.ini: upscaler_mode is auto or one of $($allScales.Text -join ', '), not $askedScale"
    }
} else {
    # La regla que pidio el usuario: en un panel de clase 1440p se renderiza a
    # la escala mas alta que sostiene los 30 fps (medido en este equipo:
    # native 1:1 bajaba a 17-20 fps con la GPU al 100%, ultra quality los
    # sostiene); en un panel 4K se renderiza 1440p de verdad (2560x1440) y el
    # upscaler lo lleva al 4K. "native" queda como eleccion a mano.
    $targetLow  = 2.2e6
    $renderPixels = { param($s) ($outSize.W * $s) * ($outSize.H * $s) }
    if ($panelPixels -le 5.6e6) {
        # 1440p o menos: la escala mas alta por debajo de 1:1.
        $outScale = $scaleChoices | Select-Object -First 1
    } else {
        # 4K o mas: la escala cuyo render queda mas cerca de 2560x1440, nunca
        # por debajo de 2,2 MP (que es lo que ya se veia blando).
        $want = 2560.0 / $outSize.W
        $outScale = $scaleChoices |
            Sort-Object { [math]::Abs($_.Value - $want) } |
            Select-Object -First 1
        if ((& $renderPixels $outScale.Value) -lt $targetLow) {
            $outScale = $scaleChoices | Where-Object { (& $renderPixels $_.Value) -ge $targetLow } | Select-Object -First 1
        }
    }
    if (-not $outScale) { $outScale = $scaleChoices[-1] }
}

$env:SHADEX_RESOLUTION = $outSize.Text
# GI Ray Traced se queda en high: el motivo de bajar fue el ultimo nivel, que
# hacia triangulos azules en los coches (lo corta settings.rs).
$env:SHADEX_UPSCALER_SCALE = $outScale.Text

# Imagen: lo que el lanzador deja elegir y el motor lee por entorno. "auto"
# no escribe nada: queda el comportamiento por defecto del motor.
function Set-FromIni([string]$key, [string]$envName, [string[]]$allowed) {
    if (-not $opt.ContainsKey($key)) { return }
    $v = ([string]$opt[$key]).Trim()
    if (-not $v -or $v -eq 'auto') { return }
    $hit = $allowed | Where-Object { $_ -eq $v } | Select-Object -First 1
    if (-not $hit) {
        throw "${ini}: $key is auto or one of $($allowed -join ', '), not $v"
    }
    Set-Item -Path "env:$envName" -Value $hit
}

Set-FromIni 'upscaler' 'SHADEX_UPSCALER' @('off', 'dlss', 'fsr', 'dittosr')
Set-FromIni 'frame_generation' 'SHADEX_FRAME_GENERATION' @('off', '2x', '3x', '4x', '5x', '6x')
Set-FromIni 'frame_generator' 'SHADEX_FRAME_GENERATOR' @('dlss', 'fsr', 'mvfg', 'ditto')
Set-FromIni 'reflex' 'SHADEX_REFLEX' @('off', 'on', 'boost')
Set-FromIni 'sharpening' 'SHADEX_SHARPENING' @('off', '0.1', '0.2', '0.3', '0.4', '0.5', '0.6', '0.7', '0.8', '0.9', '1')
Set-FromIni 'hdr' 'SHADEX_HDR' @('off', 'on')
Set-FromIni 'texture_detail' 'SHADEX_TEXTURE_DETAIL' @('full', '1 level down', '2 levels down')
# Hilos: free = todos los procesadores para los hilos del título (defecto);
# fast = atados a los mejores núcleos; title = máscaras de la consola.
# Se cambia con "cores = ..." en options.ini.
if ($opt.ContainsKey('cores') -and $opt['cores']) { $env:SHADEX_CORES = $opt['cores'] }
$env:SHADEX_HOST_FLOAT = '1'
$env:SHADEX_RT_FAST_TRACE = '1'
$env:SHADEX_ALIAS_SHARE = '1'
$env:SHADEX_PACK_COPIES = '1'
$env:SHADEX_RESIDENCY_PRIORITY = '1'
$env:SHADEX_RESIDENCY_ALIAS_POOL = '1'
# NO SHADEX_F16_NATIVE=1 (rompe hash de shader cache)
$env:SHADEX_FG_MIDFRAME = '1'
$env:SHADEX_PIPELINE_WAIT_MS = '24'
# 0: los pipelines gráficos se sueltan en cuanto queda su blob en disco, y el
# primer draw de cada uno lo rehace en milisegundos. Con 1 se quedaban TODOS
# residentes: una sesión hizo 87.132 de 89.033 y el proceso pasó de 7 a 13,5 GB
# privados (11,7 GB según el propio módulo) más ~1,1 GB de VRAM del driver
# ("on the card in no pool" subió 1144 MB justo después). Para los pocos miles
# que una partida dibuja, es memoria tirada.
$env:SHADEX_KEEP_GRAPHICS_PIPELINES = '0'
$env:SHADEX_KEEP_WORLD_LOAD = '1'
$env:SHADEX_PIPELINE_HOLD_PRIORITY = 'below'
# Deja núcleos al hilo que presenta durante el precacheo: 24 workers en 24
# núcleos físicos dejaban al título con la cola del SMT y tirones de 0.5-1.5 s.
$env:SHADEX_PRELOAD_THREADS = '16'
# Y con el título cargando mundo (un frame de más de 250 ms en vuelo) cada
# worker aparta su pipeline hasta 200 ms si nadie lo espera: el tirón de carga
# bajó de 1398 a 1109 ms y de 21 a 9 núcleos ocupados por el precacheo.
$env:SHADEX_PIPELINE_LOAD_GATE = '200'
# 256: en 12 GB evita thrash de mips (96 forzaba recortes/reloads → caídas de FPS).
$env:SHADEX_KEPT_MIPS_MB = '256'
$env:SHADEX_WAIT_SPIN_US = '50'
$env:SHADEX_DSTORAGE_STAGING_MB = '32'
# 20 ms: un bloque del título que se reescribe justo después de protegerlo
# descansa abierto ese tiempo, así que sus escrituras no cuestan una excepción
# cada una (era el firma del tirón: 515.171 fallos en un cuadro de 736 ms).
$env:SHADEX_GUARD_HOT = '20'
# Solo la línea del reloj de la tarjeta, sin marcas por pase: mide si el cuadro
# lo para la GPU o la CPU sin cambiar el cuadro que se mide.
$env:SHADEX_CARD_CLOCK = '1'

$env:SHADEX_D3D12_DRED = '0'

if ($Medir) {
    $env:SHADEX_CARD_TIMES = '1'
    $env:SHADEX_CPU_SAMPLE = '1'
}

$logs = Join-Path $here 'logs'

New-Item -ItemType Directory -Force `
    $env:SHADEX_CACHE_DIR, `
    $env:SHADEX_DATA_DIR, `
    $logs | Out-Null

$log = Join-Path $logs 'play.log'
$logErr = "$log.err"

if ($Sesion) {
    $tag = ($Sesion -replace '[^A-Za-z0-9._-]', '-')
    $log = Join-Path $logs "play-$tag.log"
    $logErr = "$log.err"
    # The hitch lines of this run, in a file of their own (the program reads
    # this variable: `shadex_gpu::hitch`).
    $env:SHADEX_HITCH_LOG = Join-Path $logs "hitch-$tag.log"
    # Never overwrite an earlier session of the same name: it is kept beside
    # the new one with the time it was written.
    foreach ($f in @($log, $logErr, $env:SHADEX_HITCH_LOG)) {
        if (Test-Path -LiteralPath $f) {
            Move-Item -LiteralPath $f -Destination ("$f.prev-" + (Get-Date -Format 'yyyyMMdd_HHmmss')) -Force
        }
    }
}

# The program to start, which must be here.
$program = Join-Path $bin $Exe

if (-not (Test-Path -LiteralPath $program)) {
    throw "no ${Exe} in ${bin}: the kept builds are shadex.before-records8.exe and shadex.before-tablas-grandes.exe"
}

$sha = (Get-FileHash -LiteralPath $program -Algorithm SHA256).Hash.ToLowerInvariant()
Write-Host ("exe: {0} ({1} bytes, SHA-256 {2}){3}" -f $Exe, (Get-Item -LiteralPath $program).Length, $sha,
    $(if ($Sesion) { ", session $Sesion" } else { '' }))

Set-Location $here

$args_ = @('run', "`"$title`"", '--execute')

if ($SeriesS -and $SeriesX) {
    throw "-SeriesX and -SeriesS are both set. One launcher, one console."
}
# Passed on the command line so it wins over menu_style.ini. Without either
# switch the program keeps its old rule: the menu, and Series X if the menu
# never chose.
if ($SeriesS) {
    $args_ += @('--console', 'series-s')
} elseif ($SeriesX) {
    $args_ += @('--console', 'series-x')
}

if ($opt['stream_budget'] -ne 'default') {
    $args_ += @('--stream-budget', $opt['stream_budget'])
}

if ($opt['card_budget'] -ne 'default') {
    $args_ += @('--card-budget', $opt['card_budget'])
}

$args_ += '--'

if (-not $Intro) {
    $args_ += '-skipToIIS'
}

$buildFile = Join-Path $here 'BUILD.txt'

if (Test-Path -LiteralPath $buildFile) {
    Write-Host (
        (Get-Content -LiteralPath $buildFile -TotalCount 1) +
        ' - github.com/cristoferarango/ShadeX'
    )
} else {
    Write-Host 'ShadeX v1.0.1 - github.com/cristoferarango/ShadeX'
}

if ($SeriesS) {
    $consoleSay = "Xbox Series S, from -SeriesS (overrides menu_style.ini)"
} elseif ($SeriesX) {
    $consoleSay = "Xbox Series X, from -SeriesX (overrides menu_style.ini)"
} else {
    $consoleSay = "the menu in menu_style.ini, or Xbox Series X if that file never chose"
}
Write-Host "console: $consoleSay"
Write-Host "exe: $Exe"
Write-Host "sha256: $sha"
Write-Host "game: $title"
$fgSay = if ($opt['frame_generation'] -eq 'auto') { 'auto' } else { $opt['frame_generation'] }
Write-Host "look high (GI Ray Traced), cap=$($opt['frame_rate']) + FG $fgSay (generador $($opt['frame_generator']))"
if ($monitor) {
    Write-Host "monitor: $($monitor.Width)x$($monitor.Height) at $($monitor.Hz) Hz"
} else {
    Write-Host "monitor: not readable, falling back to $($outSize.Text)"
}
$renderW = [int]($outSize.W * $outScale.Value) - ([int]($outSize.W * $outScale.Value) % 16)
$renderH = [int]($outSize.H * $outScale.Value) - ([int]($outSize.H * $outScale.Value) % 16)
Write-Host (
    "output: $($outSize.Text) ({0:N1} MP), render {1}x{2} ({3:N1} MP), {4}" -f
    ($outSize.W * $outSize.H / 1e6), $renderW, $renderH,
    ($renderW * $renderH / 1e6), $outScale.Text
)
if ($opt['card_budget'] -ne 'default') {
    Write-Host "VRAM TEST: --card-budget $($opt['card_budget']) MB (solo $($opt['card_budget']) MiB como si fuera 8 GB)"
} else {
    Write-Host "VRAM: presupuesto completo de la GPU"
}
Write-Host "options.ini: $($opt['frame_rate']) fps, stream=$($opt['stream_budget']), card=$($opt['card_budget']), monitor=$($opt['monitor']), scale=$($opt['upscaler_mode'])"
Write-Host "log: $log"

$heap = 0
try {
    $nv = & $program nv-profile 2>&1 | Out-String
    if ($nv -match 'shader heap (\d+) MiB') { $heap = [int]$matches[1] }
} catch {
    $heap = 0
}

# The clean candidate carries a stamp: SHA-256, the commit built into the
# binary, and the console this launcher is allowed to start. A mismatch
# refuses to start. shadex.exe has no stamp and is unchanged.
if ($Exe -eq 'shadex.candidato-sin-b1.exe') {
    $stampPath = "$program.stamp"
    if (-not (Test-Path -LiteralPath $stampPath)) {
        throw "no stamp beside $Exe"
    }
    $stamp = @{}
    Get-Content -LiteralPath $stampPath | ForEach-Object {
        if ($_ -match '^([^=]+)=(.*)$') { $stamp[$matches[1].Trim()] = $matches[2].Trim() }
    }
    if ($sha -ne $stamp['sha256']) {
        throw "SHA-256 of $Exe is $sha; the stamp says $($stamp['sha256'])"
    }
    $ascii = [System.Text.Encoding]::ASCII.GetString([System.IO.File]::ReadAllBytes($program))
    if (-not $ascii.Contains($stamp['commit'])) {
        throw "$Exe does not contain commit $($stamp['commit'])"
    }
    if ($stamp['absent'] -and $ascii.Contains($stamp['absent'])) {
        throw "$Exe contains excluded commit $($stamp['absent'])"
    }
    if ($SeriesS -or -not $SeriesX -or ($args_ -notcontains 'series-x')) {
        throw "$Exe starts only as Series X: -SeriesX puts --console series-x on the command line, which wins over menu_style.ini"
    }
    if ($stamp['console'] -ne 'series-x') {
        throw "stamp console is $($stamp['console']); this launcher requires series-x"
    }
    if ($heap -lt 1024) {
        throw "NVIDIA shader heap for $Exe is $heap MiB. It has to be the ShadeX profile at 2048 MiB before Series X starts this build."
    }
    Write-Host "verified: sha256 $sha"
    Write-Host "verified: commit $($stamp['commit']) (includes $($stamp['includes']); $($stamp['absent']) is not in the binary)"
    Write-Host "verified: console Xbox Series X, from --console series-x (wins over menu_style.ini)"
    Write-Host "verified: NVIDIA shader heap $heap MiB"
} elseif ($heap -gt 0 -and $heap -lt 1024) {
    Write-Warning "NVIDIA shader heap is still $heap MiB. Run 2-Fix-NVIDIA-ShaderHeap-RunAsAdmin.bat once (as Administrator), then relaunch."
} elseif ($heap -eq 0) {
    Write-Warning "$Exe is in no NVIDIA profile (the driver's 512 MiB shader heap, its default DXCache)."
}

if ($Comprobar) {
    Write-Host "comprobar: ok, the game was not started"
    exit 0
}

$p = Start-Process `
    -FilePath $program `
    -ArgumentList $args_ `
    -NoNewWindow `
    -PassThru `
    -RedirectStandardOutput $log `
    -RedirectStandardError $logErr

$null = $p.Handle

# Kernel trace of the freezes, already set up elevated. A missing task does
# not stop the game. The watcher keeps a circular buffer and writes an ETL
# two seconds after each frame of 250 ms or more.
if ($Exe -eq 'shadex.candidato-sin-b1.exe') {
    $taskOk = $false
    try {
        schtasks /Query /TN ShadeXCaptura /FO LIST 2>$null | Out-Null
        $taskOk = $LASTEXITCODE -eq 0
    } catch {
        $taskOk = $false
    }
    if ($taskOk) {
        $pedido = Join-Path $logs 'captura-pedido.txt'
        $out = Join-Path $logs 'congelamientos'
        $hitchFile = if ($env:SHADEX_HITCH_LOG) { $env:SHADEX_HITCH_LOG } else { Join-Path $logs 'hitch.log' }
        New-Item -ItemType Directory -Force -Path $out | Out-Null
        @(
            "pid=$($p.Id)",
            "hitch=$hitchFile",
            "out=$out"
        ) | Set-Content -LiteralPath $pedido -Encoding ascii
        schtasks /Run /TN ShadeXCaptura | Out-Null
        Write-Host "capture: circular kernel trace armed (dumps in logs\congelamientos)"
    } else {
        Write-Host "capture: ShadeXCaptura is not installed, so this run has no kernel trace"
    }
}

$p.WaitForExit()

if (Test-Path -LiteralPath $logErr) {
    Get-Content -LiteralPath $logErr | Add-Content -LiteralPath $log
    Remove-Item -LiteralPath $logErr -Force
}

if ($Medir) {
    $who = if ($Sesion) { $Sesion } else { ($Exe -replace '\.exe$', '') }
    Copy-Item -LiteralPath $log -Destination (Join-Path $logs ("medicion-$who-" + (Get-Date -Format 'yyyyMMdd_HHmmss') + '.log'))
    if ($env:SHADEX_HITCH_LOG -and (Test-Path -LiteralPath $env:SHADEX_HITCH_LOG)) {
        Copy-Item -LiteralPath $env:SHADEX_HITCH_LOG -Destination (Join-Path $logs ("medicion-$who-" + (Get-Date -Format 'yyyyMMdd_HHmmss') + '.hitch.log'))
    }
}

Write-Host "exit $($p.ExitCode)"

exit $p.ExitCode
