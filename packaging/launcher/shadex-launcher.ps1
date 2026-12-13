# ShadeX Launcher - ventana visual.
#
# Disposicion tomada del panel de VODKA (launcher/src: shell.css + main.ts):
#   barra lateral de 212 px con wordmark y pestanas de 42 px; lienzo con
#   cabecera de pagina; barra inferior de 72 px con el estado a la izquierda y
#   los botones a la derecha; barra de datos al pie de la pagina Play.
# Paleta azul (marco #070A0F, acento #3B82F6), radios 8/6 px. Todo el texto
# que ve el usuario va por encima de 4,5:1 de contraste sobre su fondo.
#
# Hace tres cosas:
#   - detecta el monitor y elige salida + escala (nada fijo),
#   - detecta los juegos (game_scarlett_master.exe) y deja elegirlos,
#   - escribe options.ini y game-dir.txt y arranca launch.ps1.
#
# Lo abre "ShadeX Launcher.cmd", que lo lanza con -STA (WPF lo necesita).

param([switch]$NoScan)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName PresentationFramework, PresentationCore, WindowsBase

$bin  = $PSScriptRoot
$here = Split-Path -Parent $bin
if (-not (Test-Path (Join-Path $bin 'launch.ps1'))) {
    $here = $PSScriptRoot
    $bin  = Join-Path $here 'bin'
}

$optFile   = Join-Path $here 'options.ini'
$gameFile  = Join-Path $here 'game-dir.txt'
$gamesFile = Join-Path $here 'games.json'
$logFile   = Join-Path $here 'logs\play.log'
$titleExe  = 'game_scarlett_master.exe'

# --------------------------------------------------------------- monitor ---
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
    public static string GpuName() {
        try {
            var key = Microsoft.Win32.Registry.LocalMachine.OpenSubKey(@"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0000");
            var v = key == null ? null : key.GetValue("DriverDesc") as string;
            return v ?? "";
        } catch { return ""; }
    }
    public static int[] DesktopSize() {
        var dd = new DISPLAY_DEVICE(); dd.cb = Marshal.SizeOf(dd);
        for (uint i = 0; EnumDisplayDevices(null, i, ref dd, 1); i++) {
            if ((dd.StateFlags & 0x1) != 0) {
                var dm = new DEVMODE(); dm.dmSize = (short)Marshal.SizeOf(dm);
                if (EnumDisplaySettings(dd.DeviceName, -1, ref dm))
                    return new int[] { dm.dmPelsWidth, dm.dmPelsHeight, dm.dmDisplayFrequency };
            }
            dd.cb = Marshal.SizeOf(dd);
        }
        return new int[0];
    }
}
'@ -ReferencedAssemblies 'System', 'System.Core' -ErrorAction SilentlyContinue

function Get-Monitor {
    try {
        $m = [ShadexDisplay]::DesktopSize()
        if ($m -and $m.Length -ge 2) {
            $hz = if ($m.Length -ge 3) { $m[2] } else { 0 }
            return [pscustomobject]@{ Width = $m[0]; Height = $m[1]; Hz = $hz }
        }
    } catch { }
    return $null
}

# Lo que el motor acepta: sus tamanos de salida y sus escalas de upscaler.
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
$scaleChoices = @(
    @{ Text = 'ultra quality';     Value = 0.77 },
    @{ Text = 'quality';           Value = 2.0 / 3.0 },
    @{ Text = 'balanced';          Value = 0.58 },
    @{ Text = 'performance';       Value = 0.5 },
    @{ Text = 'ultra performance'; Value = 1.0 / 3.0 }
)

function Select-OutputSize($monitor) {
    if (-not $monitor) { return $engineSizes[5] }
    foreach ($s in $engineSizes) { if ($s.W -eq $monitor.Width -and $s.H -eq $monitor.Height) { return $s } }
    $pixels = $monitor.Width * $monitor.Height
    $best = $null
    foreach ($s in $engineSizes) {
        if (($s.W * $s.H) -le $pixels) {
            if (-not $best -or ($s.W * $s.H) -gt ($best.W * $best.H)) { $best = $s }
        }
    }
    if ($best) { return $best }
    return $engineSizes[7]
}

function Select-Scale($out) {
    $low, $high = 2.2e6, 3.8e6
    $picked = $null
    foreach ($s in $scaleChoices) {
        if ((($out.W * $s.Value) * ($out.H * $s.Value)) -ge $low) { $picked = $s; break }
    }
    if (-not $picked) { $picked = $scaleChoices[-1] }
    $fits = $null
    foreach ($s in $scaleChoices) {
        if ((($out.W * $s.Value) * ($out.H * $s.Value)) -le $high) { $fits = $s; break }
    }
    if ($fits) { $picked = $fits }
    return $picked
}

function Get-RenderSize($out, $scale) {
    $w = [int]($out.W * $scale.Value)
    $h = [int]($out.H * $scale.Value)
    return @(($w - ($w % 16)), ($h - ($h % 16)))
}

# ---------------------------------------------------------------- juegos ---
function Get-GameName([string]$dir) {
    $leaf = Split-Path -Leaf $dir
    if ($leaf -match '^(_game|bin|game|runtime|content)$') {
        $dir  = Split-Path -Parent $dir
        $leaf = Split-Path -Leaf $dir
    }
    return $leaf
}

function Find-Games {
    $found = @{}
    $roots = @(
        (Join-Path $env:USERPROFILE 'Desktop'),
        (Join-Path $env:USERPROFILE 'Documents'),
        'C:\Games', 'C:\XboxGames',
        'C:\Program Files', 'C:\Program Files (x86)',
        'D:\Games', 'E:\Games', 'F:\Games', 'D:\', 'E:\'
    )
    $vdf = 'C:\Program Files (x86)\Steam\steamapps\libraryfolders.vdf'
    if (Test-Path -LiteralPath $vdf) {
        foreach ($m in Select-String -LiteralPath $vdf -Pattern '"path"\s+"([^"]+)"' -AllMatches) {
            foreach ($p in $m.Matches) { $roots += ($p.Groups[1].Value -replace '\\\\', '\') }
        }
    }
    $seenRoot = @{}
    foreach ($root in $roots) {
        if (-not $root -or -not (Test-Path -LiteralPath $root)) { continue }
        $key = (Resolve-Path -LiteralPath $root).Path.ToLowerInvariant()
        if ($seenRoot.ContainsKey($key)) { continue }
        $seenRoot[$key] = $true
        try {
            $hits = Get-ChildItem -LiteralPath $root -Filter $titleExe -File -Recurse -Depth 3 -ErrorAction SilentlyContinue
            foreach ($h in $hits) {
                $dir = $h.Directory.FullName
                $k = $dir.ToLowerInvariant()
                if ($found.ContainsKey($k)) { continue }
                $found[$k] = [pscustomobject]@{ Name = (Get-GameName $dir); Path = $dir; Exe = $h.FullName }
            }
        } catch { }
    }
    if (Test-Path -LiteralPath $gamesFile) {
        try {
            $saved = Get-Content -LiteralPath $gamesFile -Raw | ConvertFrom-Json
            foreach ($g in @($saved)) {
                if (-not $g.Path) { continue }
                if (-not (Test-Path -LiteralPath (Join-Path $g.Path $titleExe))) { continue }
                $k = $g.Path.ToLowerInvariant()
                if ($found.ContainsKey($k)) { continue }
                $found[$k] = [pscustomobject]@{ Name = $g.Name; Path = $g.Path; Exe = (Join-Path $g.Path $titleExe) }
            }
        } catch { }
    }
    $list = New-Object System.Collections.ArrayList
    foreach ($g in ($found.Values | Sort-Object Name)) { [void]$list.Add($g) }
    return $list.ToArray()
}

# -------------------------------------------------------------- opciones ---
function Read-Options {
    $o = @{
        frame_rate = '30'; stream_budget = 'default'; card_budget = 'default'
        cores = 'free'; monitor = 'auto'; upscaler_mode = 'auto'; console = 'series-x'
    }
    if (Test-Path -LiteralPath $optFile) {
        foreach ($line in Get-Content -LiteralPath $optFile) {
            $t = ($line -replace '[;#].*$', '').Trim()
            if (-not $t) { continue }
            $kv = $t -split '=', 2
            if ($kv.Count -ne 2) { continue }
            $k = $kv[0].Trim().ToLowerInvariant()
            $v = $kv[1].Trim().ToLowerInvariant()
            if ($o.ContainsKey($k)) { $o[$k] = $v }
        }
    }
    return $o
}

function Write-Options($o) {
    $console = if ($o.console -eq 'series-s') { 'Series S - 10 GB' } else { 'Series X - 12 GB' }
    $text = @"
; ShadeX $console. Cap 30.
; Escrito por el lanzador visual (tambien se puede editar a mano).

frame_rate = $($o.frame_rate)

stream_budget = $($o.stream_budget)

card_budget = $($o.card_budget)

; Hilos del titulo: free (todos los procesadores), fast (mejores nucleos), title (consola).
cores = $($o.cores)

; Salida: auto = la del monitor, detectada al arrancar. A mano: 3840x2160,
; 3440x1440, 2560x1440, 1920x1080, 1664x936, 1280x720.
monitor = $($o.monitor)

; Escala del upscaler: auto busca un render de clase 1440p sin pasarse.
; A mano: ultra quality, quality, balanced, performance, ultra performance.
upscaler_mode = $($o.upscaler_mode)

; Consola emulada: series-x (12 GB) o series-s (10 GB, menos GPU).
console = $($o.console)
"@
    Set-Content -LiteralPath $optFile -Value $text -Encoding utf8
}

function Write-Games {
    if (-not $script:games -or @($script:games).Count -eq 0) { return }
    $list = @($script:games | Select-Object Name, Path)
    Set-Content -LiteralPath $gamesFile -Value ($list | ConvertTo-Json -Depth 3) -Encoding utf8
}

$options  = Read-Options
$monitor  = Get-Monitor
$outSize  = Select-OutputSize $monitor
$outScale = Select-Scale $outSize
$render   = Get-RenderSize $outSize $outScale

$current = $null
if (Test-Path -LiteralPath $gameFile) {
    $line = (Get-Content -LiteralPath $gameFile -TotalCount 1).Trim()
    if ($line) { $current = $line }
}

$script:games  = @()
$script:chosen = $current
if (-not $NoScan) { $script:games = @(Find-Games) }

$gpuName = ''
try { $gpuName = [ShadexDisplay]::GpuName() } catch { }

function Format-Bytes($mb) {
    if ($mb -ge 1024) { return ('{0:N0} GB' -f ($mb / 1024)) }
    return ('{0:N0} MB' -f $mb)
}

# ------------------------------------------------------------------ XAML ---
[xml]$xaml = @'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        Title="SHADEX" Height="880" Width="1240"
        WindowStartupLocation="CenterScreen" WindowStyle="None" AllowsTransparency="True"
        Background="Transparent" ResizeMode="CanResizeWithGrip" MinWidth="960" MinHeight="620"
        FontFamily="Segoe UI" UseLayoutRounding="True">
  <Window.Resources>
    <SolidColorBrush x:Key="Bg" Color="#070A0F"/>
    <SolidColorBrush x:Key="Elevated" Color="#0E131B"/>
    <SolidColorBrush x:Key="Surface" Color="#161D28"/>
    <SolidColorBrush x:Key="SurfaceHover" Color="#202935"/>
    <SolidColorBrush x:Key="Border" Color="#253040"/>
    <SolidColorBrush x:Key="BorderStrong" Color="#3A4A61"/>
    <SolidColorBrush x:Key="Fg" Color="#EDF3FB"/>
    <SolidColorBrush x:Key="FgMuted" Color="#A9BBD2"/>
    <SolidColorBrush x:Key="FgSubtle" Color="#8FA3BC"/>
    <SolidColorBrush x:Key="Accent" Color="#3B82F6"/>
    <SolidColorBrush x:Key="AccentFg" Color="#04101F"/>
    <SolidColorBrush x:Key="Ok" Color="#4ADE80"/>
    <SolidColorBrush x:Key="Warn" Color="#FBBF24"/>
    <SolidColorBrush x:Key="Danger" Color="#F87171"/>

    <Style TargetType="TextBlock">
      <Setter Property="Foreground" Value="{StaticResource Fg}"/>
    </Style>
    <Style x:Key="Whisper" TargetType="TextBlock">
      <Setter Property="Foreground" Value="{StaticResource FgSubtle}"/>
      <Setter Property="FontSize" Value="11.5"/>
      <Setter Property="FontWeight" Value="SemiBold"/>
    </Style>
    <Style x:Key="Muted" TargetType="TextBlock">
      <Setter Property="Foreground" Value="{StaticResource FgMuted}"/>
      <Setter Property="FontSize" Value="13"/>
    </Style>
    <Style x:Key="SectionTitle" TargetType="TextBlock">
      <Setter Property="Foreground" Value="{StaticResource FgSubtle}"/>
      <Setter Property="FontSize" Value="12"/>
      <Setter Property="FontWeight" Value="Bold"/>
    </Style>
    <Style x:Key="Value" TargetType="TextBlock">
      <Setter Property="Foreground" Value="{StaticResource Fg}"/>
      <Setter Property="FontSize" Value="14"/>
      <Setter Property="FontWeight" Value="SemiBold"/>
    </Style>
    <Style x:Key="Fact" TargetType="TextBlock">
      <Setter Property="Foreground" Value="{StaticResource FgMuted}"/>
      <Setter Property="FontSize" Value="12.5"/>
    </Style>

    <!-- palabra de marca: italica, negra, mayusculas (como VODKA) -->
    <Style x:Key="Wordmark" TargetType="TextBlock">
      <Setter Property="FontSize" Value="30"/>
      <Setter Property="FontWeight" Value="Black"/>
      <Setter Property="FontStyle" Value="Italic"/>
      <Setter Property="Foreground" Value="{StaticResource Fg}"/>
      <Setter Property="TextOptions.TextFormattingMode" Value="Ideal"/>
    </Style>

    <!-- selector de consola (Series X / Series S): dos pastillas, la activa en azul -->
    <Style x:Key="Segment" TargetType="RadioButton">
      <Setter Property="Foreground" Value="{StaticResource FgMuted}"/>
      <Setter Property="FontSize" Value="12.5"/>
      <Setter Property="FontWeight" Value="SemiBold"/>
      <Setter Property="Padding" Value="13,5"/>
      <Setter Property="Cursor" Value="Hand"/>
      <Setter Property="Template">
        <Setter.Value>
          <ControlTemplate TargetType="RadioButton">
            <Border x:Name="sb" Background="Transparent" CornerRadius="5" Padding="{TemplateBinding Padding}">
              <ContentPresenter HorizontalAlignment="Center" VerticalAlignment="Center"
                                TextElement.Foreground="{TemplateBinding Foreground}"/>
            </Border>
            <ControlTemplate.Triggers>
              <Trigger Property="IsMouseOver" Value="True">
                <Setter TargetName="sb" Property="Background" Value="{StaticResource SurfaceHover}"/>
                <Setter Property="Foreground" Value="{StaticResource Fg}"/>
              </Trigger>
              <Trigger Property="IsChecked" Value="True">
                <Setter TargetName="sb" Property="Background" Value="{StaticResource Accent}"/>
                <Setter Property="Foreground" Value="{StaticResource AccentFg}"/>
              </Trigger>
            </ControlTemplate.Triggers>
          </ControlTemplate>
        </Setter.Value>
      </Setter>
    </Style>

    <!-- pestana de la barra lateral: 42 px, icono + texto -->
    <Style x:Key="NavToggle" TargetType="ToggleButton">
      <Setter Property="Height" Value="42"/>
      <Setter Property="Foreground" Value="{StaticResource FgMuted}"/>
      <Setter Property="FontSize" Value="14.5"/>
      <Setter Property="FontWeight" Value="SemiBold"/>
      <Setter Property="HorizontalContentAlignment" Value="Left"/>
      <Setter Property="Cursor" Value="Hand"/>
      <Setter Property="Template">
        <Setter.Value>
          <ControlTemplate TargetType="ToggleButton">
            <Border x:Name="b" Background="Transparent" CornerRadius="8" Padding="12,0">
              <ContentPresenter HorizontalAlignment="Left" VerticalAlignment="Center"/>
            </Border>
            <ControlTemplate.Triggers>
              <Trigger Property="IsMouseOver" Value="True">
                <Setter TargetName="b" Property="Background" Value="{StaticResource Surface}"/>
                <Setter Property="Foreground" Value="{StaticResource Fg}"/>
              </Trigger>
              <Trigger Property="IsChecked" Value="True">
                <Setter TargetName="b" Property="Background" Value="{StaticResource Surface}"/>
                <Setter Property="Foreground" Value="{StaticResource Fg}"/>
              </Trigger>
            </ControlTemplate.Triggers>
          </ControlTemplate>
        </Setter.Value>
      </Setter>
    </Style>

    <Style x:Key="Ghost" TargetType="Button">
      <Setter Property="Background" Value="Transparent"/>
      <Setter Property="Foreground" Value="{StaticResource FgMuted}"/>
      <Setter Property="BorderThickness" Value="0"/>
      <Setter Property="Padding" Value="12,0"/>
      <Setter Property="Height" Value="40"/>
      <Setter Property="FontSize" Value="13.5"/>
      <Setter Property="FontWeight" Value="SemiBold"/>
      <Setter Property="Cursor" Value="Hand"/>
      <Setter Property="Template">
        <Setter.Value>
          <ControlTemplate TargetType="Button">
            <Border x:Name="b" Background="{TemplateBinding Background}" CornerRadius="8" Padding="{TemplateBinding Padding}">
              <ContentPresenter HorizontalAlignment="Center" VerticalAlignment="Center"/>
            </Border>
            <ControlTemplate.Triggers>
              <Trigger Property="IsMouseOver" Value="True">
                <Setter TargetName="b" Property="Background" Value="{StaticResource Surface}"/>
                <Setter Property="Foreground" Value="{StaticResource Fg}"/>
              </Trigger>
            </ControlTemplate.Triggers>
          </ControlTemplate>
        </Setter.Value>
      </Setter>
    </Style>

    <Style x:Key="Outlined" TargetType="Button">
      <Setter Property="Background" Value="{StaticResource Surface}"/>
      <Setter Property="Foreground" Value="{StaticResource Fg}"/>
      <Setter Property="BorderThickness" Value="0"/>
      <Setter Property="Padding" Value="14,0"/>
      <Setter Property="Height" Value="34"/>
      <Setter Property="FontSize" Value="13"/>
      <Setter Property="FontWeight" Value="SemiBold"/>
      <Setter Property="Cursor" Value="Hand"/>
      <Setter Property="Template">
        <Setter.Value>
          <ControlTemplate TargetType="Button">
            <Border x:Name="b" Background="{TemplateBinding Background}" CornerRadius="6" Padding="{TemplateBinding Padding}">
              <ContentPresenter HorizontalAlignment="Center" VerticalAlignment="Center"/>
            </Border>
            <ControlTemplate.Triggers>
              <Trigger Property="IsMouseOver" Value="True">
                <Setter TargetName="b" Property="Background" Value="{StaticResource SurfaceHover}"/>
              </Trigger>
            </ControlTemplate.Triggers>
          </ControlTemplate>
        </Setter.Value>
      </Setter>
    </Style>

    <!-- Play: relleno del acento, como el boton del panel de VODKA -->
    <Style x:Key="Play" TargetType="Button">
      <Setter Property="Foreground" Value="{StaticResource AccentFg}"/>
      <Setter Property="FontSize" Value="14"/>
      <Setter Property="FontWeight" Value="Bold"/>
      <Setter Property="Cursor" Value="Hand"/>
      <Setter Property="Height" Value="44"/>
      <Setter Property="Padding" Value="26,0"/>
      <Setter Property="Template">
        <Setter.Value>
          <ControlTemplate TargetType="Button">
            <Border x:Name="b" Background="{StaticResource Accent}" CornerRadius="8" Padding="{TemplateBinding Padding}">
              <ContentPresenter HorizontalAlignment="Center" VerticalAlignment="Center"/>
            </Border>
            <ControlTemplate.Triggers>
              <Trigger Property="IsMouseOver" Value="True">
                <Setter TargetName="b" Property="Background" Value="#5B9BFF"/>
              </Trigger>
              <Trigger Property="IsPressed" Value="True">
                <Setter TargetName="b" Property="Background" Value="#3A7DEB"/>
              </Trigger>
              <Trigger Property="IsEnabled" Value="False">
                <Setter TargetName="b" Property="Opacity" Value="0.4"/>
              </Trigger>
            </ControlTemplate.Triggers>
          </ControlTemplate>
        </Setter.Value>
      </Setter>
    </Style>

    <Style x:Key="WinButton" TargetType="Button">
      <Setter Property="Background" Value="Transparent"/>
      <Setter Property="Foreground" Value="{StaticResource FgSubtle}"/>
      <Setter Property="FontSize" Value="12"/>
      <Setter Property="Width" Value="40"/>
      <Setter Property="Height" Value="32"/>
      <Setter Property="Cursor" Value="Hand"/>
      <Setter Property="Template">
        <Setter.Value>
          <ControlTemplate TargetType="Button">
            <Border x:Name="b" Background="{TemplateBinding Background}">
              <ContentPresenter HorizontalAlignment="Center" VerticalAlignment="Center"/>
            </Border>
            <ControlTemplate.Triggers>
              <Trigger Property="IsMouseOver" Value="True">
                <Setter TargetName="b" Property="Background" Value="{StaticResource Surface}"/>
                <Setter Property="Foreground" Value="{StaticResource Fg}"/>
              </Trigger>
            </ControlTemplate.Triggers>
          </ControlTemplate>
        </Setter.Value>
      </Setter>
    </Style>

    <!-- Desplegable con plantilla propia: la de WPF es clara y el texto sale
         negro sobre el fondo oscuro (no se lee). -->
    <Style x:Key="ComboArrow" TargetType="Path">
      <Setter Property="Data" Value="M 0 0 L 9 0 L 4.5 5 Z"/>
      <Setter Property="Fill" Value="{StaticResource FgMuted}"/>
      <Setter Property="HorizontalAlignment" Value="Right"/>
      <Setter Property="VerticalAlignment" Value="Center"/>
      <Setter Property="Margin" Value="0,0,11,0"/>
      <Setter Property="IsHitTestVisible" Value="False"/>
    </Style>
    <Style TargetType="ComboBox">
      <Setter Property="Background" Value="{StaticResource Surface}"/>
      <Setter Property="Foreground" Value="{StaticResource Fg}"/>
      <Setter Property="BorderBrush" Value="{StaticResource Border}"/>
      <Setter Property="FontSize" Value="13"/>
      <Setter Property="Height" Value="34"/>
      <Setter Property="SnapsToDevicePixels" Value="True"/>
      <Setter Property="Template">
        <Setter.Value>
          <ControlTemplate TargetType="ComboBox">
            <Grid>
              <ToggleButton x:Name="toggle" Focusable="False" ClickMode="Press"
                            Background="{TemplateBinding Background}"
                            IsChecked="{Binding IsDropDownOpen, Mode=TwoWay, RelativeSource={RelativeSource TemplatedParent}}">
                <ToggleButton.Template>
                  <ControlTemplate TargetType="ToggleButton">
                    <Border x:Name="tb" Background="{TemplateBinding Background}" CornerRadius="6"
                            BorderBrush="{StaticResource Border}" BorderThickness="1">
                      <Path Style="{StaticResource ComboArrow}"/>
                    </Border>
                    <ControlTemplate.Triggers>
                      <Trigger Property="IsMouseOver" Value="True">
                        <Setter TargetName="tb" Property="Background" Value="{StaticResource SurfaceHover}"/>
                        <Setter TargetName="tb" Property="BorderBrush" Value="{StaticResource BorderStrong}"/>
                      </Trigger>
                    </ControlTemplate.Triggers>
                  </ControlTemplate>
                </ToggleButton.Template>
              </ToggleButton>
              <TextBlock x:Name="chosen" Margin="12,0,30,0" VerticalAlignment="Center"
                         IsHitTestVisible="False" TextTrimming="CharacterEllipsis"
                         Foreground="{TemplateBinding Foreground}"
                         Text="{Binding SelectionBoxItem, RelativeSource={RelativeSource TemplatedParent}}"/>
              <Popup x:Name="PART_Popup" AllowsTransparency="True" Focusable="False" Placement="Bottom"
                     IsOpen="{TemplateBinding IsDropDownOpen}">
                <Border Background="{StaticResource Surface}" BorderBrush="{StaticResource BorderStrong}"
                        BorderThickness="1" CornerRadius="6" Margin="0,4,0,0" Padding="4"
                        MinWidth="{Binding ActualWidth, RelativeSource={RelativeSource TemplatedParent}}"
                        MaxHeight="280">
                  <ScrollViewer VerticalScrollBarVisibility="Auto">
                    <StackPanel IsItemsHost="True" KeyboardNavigation.DirectionalNavigation="Contained"/>
                  </ScrollViewer>
                </Border>
              </Popup>
            </Grid>
            <ControlTemplate.Triggers>
              <Trigger Property="IsEnabled" Value="False">
                <Setter Property="Opacity" Value="0.5"/>
              </Trigger>
            </ControlTemplate.Triggers>
          </ControlTemplate>
        </Setter.Value>
      </Setter>
    </Style>
    <Style TargetType="ComboBoxItem">
      <Setter Property="Foreground" Value="{StaticResource Fg}"/>
      <Setter Property="Background" Value="Transparent"/>
      <Setter Property="Padding" Value="10,7"/>
      <Setter Property="FontSize" Value="13"/>
      <Setter Property="Template">
        <Setter.Value>
          <ControlTemplate TargetType="ComboBoxItem">
            <Border x:Name="ib" Background="{TemplateBinding Background}" CornerRadius="4"
                    Padding="{TemplateBinding Padding}">
              <TextBlock Text="{Binding}" Foreground="{StaticResource Fg}" VerticalAlignment="Center"/>
            </Border>
            <ControlTemplate.Triggers>
              <Trigger Property="IsHighlighted" Value="True">
                <Setter TargetName="ib" Property="Background" Value="{StaticResource SurfaceHover}"/>
              </Trigger>
              <Trigger Property="IsSelected" Value="True">
                <Setter TargetName="ib" Property="Background" Value="{StaticResource BorderStrong}"/>
              </Trigger>
            </ControlTemplate.Triggers>
          </ControlTemplate>
        </Setter.Value>
      </Setter>
    </Style>

    <Style TargetType="ListBox">
      <Setter Property="Background" Value="Transparent"/>
      <Setter Property="BorderThickness" Value="0"/>
      <Setter Property="Foreground" Value="{StaticResource Fg}"/>
      <Setter Property="ScrollViewer.HorizontalScrollBarVisibility" Value="Disabled"/>
    </Style>
    <Style TargetType="ListBoxItem">
      <Setter Property="Padding" Value="14,12"/>
      <Setter Property="Margin" Value="0,0,0,6"/>
      <Setter Property="Background" Value="{StaticResource Elevated}"/>
      <Setter Property="Foreground" Value="{StaticResource Fg}"/>
      <Setter Property="AutomationProperties.Name" Value="{Binding Name}"/>
      <Setter Property="Template">
        <Setter.Value>
          <ControlTemplate TargetType="ListBoxItem">
            <Border x:Name="b" Background="{TemplateBinding Background}" CornerRadius="8"
                    BorderThickness="1" BorderBrush="{StaticResource Border}" Padding="{TemplateBinding Padding}">
              <ContentPresenter/>
            </Border>
            <ControlTemplate.Triggers>
              <Trigger Property="IsMouseOver" Value="True">
                <Setter TargetName="b" Property="Background" Value="{StaticResource Surface}"/>
              </Trigger>
              <Trigger Property="IsSelected" Value="True">
                <Setter TargetName="b" Property="BorderBrush" Value="{StaticResource Accent}"/>
              </Trigger>
            </ControlTemplate.Triggers>
          </ControlTemplate>
        </Setter.Value>
      </Setter>
    </Style>

    <Style x:Key="Card" TargetType="Border">
      <Setter Property="Background" Value="{StaticResource Elevated}"/>
      <Setter Property="BorderBrush" Value="{StaticResource Border}"/>
      <Setter Property="BorderThickness" Value="1"/>
      <Setter Property="CornerRadius" Value="10"/>
      <Setter Property="Padding" Value="18,16"/>
    </Style>
  </Window.Resources>

  <Border Background="{StaticResource Bg}" BorderBrush="{StaticResource Border}" BorderThickness="1" CornerRadius="10">
    <Grid>
      <Grid.RowDefinitions>
        <RowDefinition Height="34"/>
        <RowDefinition Height="*"/>
        <RowDefinition Height="72"/>
      </Grid.RowDefinitions>

      <!-- barra de titulo: solo arrastre y botones de ventana -->
      <Grid x:Name="TitleBar" Grid.Row="0" Background="Transparent">
        <TextBlock Text="SHADEX" Foreground="{StaticResource FgMuted}" FontSize="11" FontWeight="Bold"
                   VerticalAlignment="Center" Margin="16,0,0,0"/>
        <StackPanel Orientation="Horizontal" HorizontalAlignment="Right" VerticalAlignment="Top">
          <Button x:Name="MinButton" Content="&#x2013;" Style="{StaticResource WinButton}"/>
          <Button x:Name="CloseButton" Content="&#x2715;" Style="{StaticResource WinButton}"/>
        </StackPanel>
      </Grid>

      <Grid Grid.Row="1">
        <Grid.ColumnDefinitions>
          <ColumnDefinition Width="212"/>
          <ColumnDefinition Width="*"/>
        </Grid.ColumnDefinitions>

        <!-- barra lateral -->
        <Grid Grid.Column="0" Margin="12,0,12,14">
          <Grid.RowDefinitions>
            <RowDefinition Height="Auto"/>
            <RowDefinition Height="*"/>
            <RowDefinition Height="Auto"/>
          </Grid.RowDefinitions>

          <StackPanel Grid.Row="0" Margin="10,4,10,26">
            <TextBlock x:Name="Wordmark" Text="SHADEX" Style="{StaticResource Wordmark}"/>
            <TextBlock x:Name="WordmarkBy" Text="Series X | S" Foreground="{StaticResource FgMuted}"
                       FontSize="12" FontWeight="SemiBold" Margin="2,7,0,0"/>
          </StackPanel>

          <StackPanel Grid.Row="1">
            <ToggleButton x:Name="NavPlay" Style="{StaticResource NavToggle}">
              <StackPanel Orientation="Horizontal">
                <TextBlock Text="&#x25B6;" FontSize="12" Width="17" VerticalAlignment="Center"
                           Foreground="{Binding Foreground, RelativeSource={RelativeSource AncestorType=ToggleButton}}"/>
                <TextBlock Text="Jugar" Margin="12,0,0,0" VerticalAlignment="Center"
                           Foreground="{Binding Foreground, RelativeSource={RelativeSource AncestorType=ToggleButton}}"/>
              </StackPanel>
            </ToggleButton>
            <ToggleButton x:Name="NavGames" Style="{StaticResource NavToggle}" Margin="0,2,0,0">
              <StackPanel Orientation="Horizontal">
                <TextBlock Text="&#x25A6;" FontSize="12" Width="17" VerticalAlignment="Center"
                           Foreground="{Binding Foreground, RelativeSource={RelativeSource AncestorType=ToggleButton}}"/>
                <TextBlock Text="Juegos" Margin="12,0,0,0" VerticalAlignment="Center"
                           Foreground="{Binding Foreground, RelativeSource={RelativeSource AncestorType=ToggleButton}}"/>
                <Border Background="{StaticResource SurfaceHover}" CornerRadius="9" Padding="7,0" Margin="10,0,0,0"
                        VerticalAlignment="Center">
                  <TextBlock x:Name="GamesBadge" Text="0" FontSize="11" FontWeight="Bold"
                             Foreground="{StaticResource FgMuted}"/>
                </Border>
              </StackPanel>
            </ToggleButton>
            <ToggleButton x:Name="NavScreen" Style="{StaticResource NavToggle}" Margin="0,2,0,0">
              <StackPanel Orientation="Horizontal">
                <TextBlock Text="&#x25A3;" FontSize="12" Width="17" VerticalAlignment="Center"
                           Foreground="{Binding Foreground, RelativeSource={RelativeSource AncestorType=ToggleButton}}"/>
                <TextBlock Text="Pantalla" Margin="12,0,0,0" VerticalAlignment="Center"
                           Foreground="{Binding Foreground, RelativeSource={RelativeSource AncestorType=ToggleButton}}"/>
              </StackPanel>
            </ToggleButton>
            <ToggleButton x:Name="NavSettings" Style="{StaticResource NavToggle}" Margin="0,2,0,0">
              <StackPanel Orientation="Horizontal">
                <TextBlock Text="&#x2699;" FontSize="13" Width="17" VerticalAlignment="Center"
                           Foreground="{Binding Foreground, RelativeSource={RelativeSource AncestorType=ToggleButton}}"/>
                <TextBlock Text="Ajustes" Margin="12,0,0,0" VerticalAlignment="Center"
                           Foreground="{Binding Foreground, RelativeSource={RelativeSource AncestorType=ToggleButton}}"/>
              </StackPanel>
            </ToggleButton>
            <ToggleButton x:Name="NavConsole" Style="{StaticResource NavToggle}" Margin="0,2,0,0">
              <StackPanel Orientation="Horizontal">
                <TextBlock Text="&#x25A4;" FontSize="12" Width="17" VerticalAlignment="Center"
                           Foreground="{Binding Foreground, RelativeSource={RelativeSource AncestorType=ToggleButton}}"/>
                <TextBlock Text="Registro" Margin="12,0,0,0" VerticalAlignment="Center"
                           Foreground="{Binding Foreground, RelativeSource={RelativeSource AncestorType=ToggleButton}}"/>
              </StackPanel>
            </ToggleButton>
          </StackPanel>

          <StackPanel Grid.Row="2">
            <Button x:Name="FolderButton" Style="{StaticResource Ghost}" HorizontalContentAlignment="Left"
                    Content="Abrir carpeta del paquete" FontSize="12.5"/>
            <Border Background="{StaticResource Surface}" CornerRadius="6" Padding="10,8" Margin="0,6,0,0">
              <StackPanel>
                <TextBlock x:Name="VersionLabel" Text="v1.0.31" FontSize="13" FontWeight="Bold"/>
                <TextBlock x:Name="VersionSub" Text="Series X PC" Style="{StaticResource Whisper}" Margin="0,2,0,0"/>
              </StackPanel>
            </Border>
          </StackPanel>
        </Grid>

        <!-- lienzo -->
        <Border Grid.Column="1" Background="{StaticResource Elevated}" CornerRadius="10,0,0,0">
          <Grid>
            <Grid.RowDefinitions>
              <RowDefinition Height="Auto"/>
              <RowDefinition Height="*"/>
            </Grid.RowDefinitions>

            <StackPanel Grid.Row="0" Margin="28,24,28,14">
              <TextBlock x:Name="PageTitle" Text="Jugar" FontSize="30" FontWeight="ExtraBold"/>
              <TextBlock x:Name="PageMeta" Text="" Style="{StaticResource Muted}" Margin="0,4,0,0"/>
            </StackPanel>

            <Grid Grid.Row="1" Margin="28,0,28,20">

              <!-- PLAY -->
              <Grid x:Name="PanePlay">
                <Grid.RowDefinitions>
                  <RowDefinition Height="Auto"/>
                  <RowDefinition Height="*"/>
                  <RowDefinition Height="Auto"/>
                </Grid.RowDefinitions>

                <Border Grid.Row="0" Style="{StaticResource Card}" Margin="0,0,0,14">
                  <Grid>
                    <Grid.ColumnDefinitions>
                      <ColumnDefinition Width="*"/>
                      <ColumnDefinition Width="*"/>
                      <ColumnDefinition Width="*"/>
                    </Grid.ColumnDefinitions>
                    <StackPanel Grid.Column="0">
                      <TextBlock Text="FOTOGRAMAS" Style="{StaticResource SectionTitle}"/>
                      <TextBlock x:Name="StatFps" Text="&#x2014;" FontSize="34" FontWeight="ExtraBold" Margin="0,2,0,0"/>
                    </StackPanel>
                    <StackPanel Grid.Column="1">
                      <TextBlock Text="TIEMPO DE CUADRO" Style="{StaticResource SectionTitle}"/>
                      <TextBlock x:Name="StatMs" Text="&#x2014;" FontSize="34" FontWeight="ExtraBold" Margin="0,2,0,0"/>
                    </StackPanel>
                    <StackPanel Grid.Column="2">
                      <TextBlock Text="SESION" Style="{StaticResource SectionTitle}"/>
                      <TextBlock x:Name="StatSession" Text="00:00" FontSize="34" FontWeight="ExtraBold" Margin="0,2,0,0"/>
                    </StackPanel>
                  </Grid>
                </Border>

                <ScrollViewer Grid.Row="1" VerticalScrollBarVisibility="Auto">
                  <StackPanel>
                    <!-- biblioteca: tarjetas de portada, se pulsa una y se juega -->
                    <Border Style="{StaticResource Card}" Margin="0,0,0,12">
                      <StackPanel>
                        <Grid Margin="0,0,0,14">
                          <StackPanel Orientation="Horizontal" VerticalAlignment="Center">
                            <TextBlock Text="Elige el juego" FontSize="15" FontWeight="Bold"/>
                            <TextBlock x:Name="CarouselIndex" Text="" Style="{StaticResource Whisper}"
                                       VerticalAlignment="Center" Margin="10,0,0,0"/>
                          </StackPanel>
                          <Button x:Name="AllSettingsButton" Content="Todos los ajustes" Style="{StaticResource Ghost}"
                                  HorizontalAlignment="Right" Height="26" FontSize="12.5" Foreground="#7FB2FF"/>
                        </Grid>
                        <ScrollViewer HorizontalScrollBarVisibility="Auto" VerticalScrollBarVisibility="Disabled">
                          <StackPanel x:Name="GameCards" Orientation="Horizontal"/>
                        </ScrollViewer>
                      </StackPanel>
                    </Border>

                    <Border Style="{StaticResource Card}">
                      <StackPanel>
                        <Grid Margin="0,0,0,12">
                          <TextBlock Text="Ajustes rapidos" FontSize="15" FontWeight="Bold"/>
                          <TextBlock Text="Pulsa una tarjeta para cambiarla" Style="{StaticResource Whisper}"
                                     HorizontalAlignment="Right" VerticalAlignment="Center"/>
                        </Grid>
                        <ScrollViewer HorizontalScrollBarVisibility="Auto" VerticalScrollBarVisibility="Disabled">
                          <StackPanel x:Name="QuickCards" Orientation="Horizontal"/>
                        </ScrollViewer>
                      </StackPanel>
                    </Border>
                  </StackPanel>
                </ScrollViewer>

                <Border Grid.Row="2" Background="Transparent" BorderThickness="0,1,0,0"
                        BorderBrush="{StaticResource Border}" Padding="0,14,0,0" Margin="0,14,0,0">
                  <StackPanel Orientation="Horizontal">
                    <TextBlock x:Name="FactGpu" Text="GPU" Style="{StaticResource Fact}" VerticalAlignment="Center"/>
                    <TextBlock Text="   &#xB7;   " Foreground="{StaticResource FgSubtle}" VerticalAlignment="Center"/>
                    <TextBlock x:Name="FactGame" Text="Sin juego" Style="{StaticResource Fact}" VerticalAlignment="Center"/>
                    <TextBlock Text="   &#xB7;   " Foreground="{StaticResource FgSubtle}" VerticalAlignment="Center"/>
                    <TextBlock x:Name="FactScreen" Text="Pantalla" Style="{StaticResource Fact}" VerticalAlignment="Center"/>
                  </StackPanel>
                </Border>
              </Grid>

              <!-- JUEGOS -->
              <Grid x:Name="PaneGames" Visibility="Collapsed">
                <Grid.RowDefinitions>
                  <RowDefinition Height="Auto"/>
                  <RowDefinition Height="*"/>
                  <RowDefinition Height="Auto"/>
                </Grid.RowDefinitions>
                <TextBlock Grid.Row="0" Text="Se busca game_scarlett_master.exe en el Escritorio, Documentos, C:\Games, C:\XboxGames, Program Files, otras unidades y las bibliotecas de Steam."
                           Style="{StaticResource Muted}" TextWrapping="Wrap" Margin="0,0,0,14"/>
                <Grid Grid.Row="1">
                  <ListBox x:Name="GamesList">
                    <ListBox.ItemTemplate>
                      <DataTemplate>
                        <StackPanel>
                          <TextBlock Text="{Binding Name}" FontSize="15" FontWeight="Bold"
                                     Foreground="{StaticResource Fg}"/>
                          <TextBlock Text="{Binding Path}" FontSize="11.5" Foreground="{StaticResource FgMuted}"
                                     TextTrimming="CharacterEllipsis" Margin="0,3,0,0"/>
                        </StackPanel>
                      </DataTemplate>
                    </ListBox.ItemTemplate>
                  </ListBox>
                  <TextBlock x:Name="NoGames" Text="Ninguno detectado todavia. Anade la carpeta del juego."
                             TextWrapping="Wrap" Foreground="{StaticResource FgSubtle}" FontSize="13" Visibility="Collapsed"/>
                </Grid>
                <StackPanel Grid.Row="2" Orientation="Horizontal" Margin="0,14,0,0">
                  <Button x:Name="AddFolderButton" Content="Anadir carpeta" Style="{StaticResource Outlined}"/>
                  <Button x:Name="RescanButton" Content="Buscar otra vez" Style="{StaticResource Outlined}" Margin="8,0,0,0"/>
                </StackPanel>
              </Grid>

              <!-- PANTALLA -->
              <ScrollViewer x:Name="PaneScreen" Visibility="Collapsed" VerticalScrollBarVisibility="Auto">
                <StackPanel>
                  <Border Style="{StaticResource Card}" Margin="0,0,0,12">
                    <StackPanel>
                      <Grid>
                        <TextBlock Text="Monitor" FontSize="15" FontWeight="Bold"/>
                        <Border Background="#12233D" CornerRadius="4" Padding="7,2" HorizontalAlignment="Right">
                          <TextBlock Text="AUTO" Foreground="#7FB2FF" FontSize="10" FontWeight="Bold"/>
                        </Border>
                      </Grid>
                      <TextBlock x:Name="ScreenMonitor" Text="&#x2014;" FontSize="22" FontWeight="Bold" Margin="0,8,0,0"/>
                      <TextBlock Text="Se lee del monitor al abrir. La salida y la escala se calculan a partir de esto."
                                 Style="{StaticResource Muted}" TextWrapping="Wrap" Margin="0,6,0,0"/>
                    </StackPanel>
                  </Border>

                  <Border Style="{StaticResource Card}" Margin="0,0,0,12">
                    <StackPanel>
                      <TextBlock Text="Lo que se le pide al motor" FontSize="15" FontWeight="Bold"/>
                      <Grid Margin="0,12,0,0">
                        <Grid.ColumnDefinitions>
                          <ColumnDefinition Width="*"/>
                          <ColumnDefinition Width="*"/>
                          <ColumnDefinition Width="*"/>
                        </Grid.ColumnDefinitions>
                        <StackPanel Grid.Column="0">
                          <TextBlock Text="SALIDA" Style="{StaticResource SectionTitle}"/>
                          <TextBlock x:Name="ScreenOutput" Text="&#x2014;" FontSize="19" FontWeight="Bold" Margin="0,3,0,0"/>
                        </StackPanel>
                        <StackPanel Grid.Column="1">
                          <TextBlock Text="RENDER" Style="{StaticResource SectionTitle}"/>
                          <TextBlock x:Name="ScreenRender" Text="&#x2014;" FontSize="19" FontWeight="Bold" Margin="0,3,0,0"/>
                        </StackPanel>
                        <StackPanel Grid.Column="2">
                          <TextBlock Text="ESCALA" Style="{StaticResource SectionTitle}"/>
                          <TextBlock x:Name="ScreenScale" Text="&#x2014;" FontSize="19" FontWeight="Bold" Margin="0,3,0,0"/>
                        </StackPanel>
                      </Grid>
                      <TextBlock x:Name="ScreenWhy" Text="" Style="{StaticResource Muted}" TextWrapping="Wrap" Margin="0,14,0,0"/>
                    </StackPanel>
                  </Border>

                  <Border Style="{StaticResource Card}">
                    <StackPanel>
                      <TextBlock Text="A mano" FontSize="15" FontWeight="Bold"/>
                      <TextBlock Text="Auto es lo recomendado. Elige un valor solo si quieres forzarlo."
                                 Style="{StaticResource Muted}" Margin="0,4,0,12"/>
                      <Grid Margin="0,0,0,10">
                        <Grid.ColumnDefinitions>
                          <ColumnDefinition Width="170"/>
                          <ColumnDefinition Width="*"/>
                        </Grid.ColumnDefinitions>
                        <TextBlock Grid.Column="0" Text="Salida" Style="{StaticResource Value}" VerticalAlignment="Center"/>
                        <ComboBox x:Name="MonitorBox" Grid.Column="1" HorizontalAlignment="Left" MinWidth="230"/>
                      </Grid>
                      <Grid>
                        <Grid.ColumnDefinitions>
                          <ColumnDefinition Width="170"/>
                          <ColumnDefinition Width="*"/>
                        </Grid.ColumnDefinitions>
                        <TextBlock Grid.Column="0" Text="Escala del upscaler" Style="{StaticResource Value}" VerticalAlignment="Center"/>
                        <ComboBox x:Name="ScaleBox" Grid.Column="1" HorizontalAlignment="Left" MinWidth="230"/>
                      </Grid>
                    </StackPanel>
                  </Border>
                </StackPanel>
              </ScrollViewer>

              <!-- AJUSTES -->
              <ScrollViewer x:Name="PaneSettings" Visibility="Collapsed" VerticalScrollBarVisibility="Auto">
                <StackPanel>
                  <Border Style="{StaticResource Card}" Margin="0,0,0,12">
                    <StackPanel>
                      <TextBlock Text="Rendimiento" FontSize="15" FontWeight="Bold"/>
                      <Grid Margin="0,12,0,0">
                        <Grid.ColumnDefinitions>
                          <ColumnDefinition Width="170"/>
                          <ColumnDefinition Width="*"/>
                        </Grid.ColumnDefinitions>
                        <TextBlock Grid.Column="0" Text="Limite de FPS" Style="{StaticResource Value}" VerticalAlignment="Center"/>
                        <ComboBox x:Name="FpsBox" Grid.Column="1" HorizontalAlignment="Left" MinWidth="200"/>
                      </Grid>
                      <Grid Margin="0,12,0,0">
                        <Grid.ColumnDefinitions>
                          <ColumnDefinition Width="170"/>
                          <ColumnDefinition Width="*"/>
                        </Grid.ColumnDefinitions>
                        <TextBlock Grid.Column="0" Text="Procesadores" Style="{StaticResource Value}" VerticalAlignment="Center"/>
                        <ComboBox x:Name="CoresBox" Grid.Column="1" HorizontalAlignment="Left" MinWidth="200"/>
                      </Grid>
                      <TextBlock Text="Marca cuantos fotogramas por segundo como maximo. Auto deja que el juego decida."
                                 Style="{StaticResource Whisper}" TextWrapping="Wrap" Margin="0,10,0,0"/>
                    </StackPanel>
                  </Border>

                  <Border Style="{StaticResource Card}" Margin="0,0,0,12">
                    <StackPanel>
                      <TextBlock Text="Arranque" FontSize="15" FontWeight="Bold"/>
                      <CheckBox x:Name="IntroBox" Content="Mostrar los videos de intro" Foreground="{StaticResource Fg}"
                                FontSize="13" Margin="0,12,0,0"/>
                    </StackPanel>
                  </Border>

                  <Border Style="{StaticResource Card}">
                    <StackPanel>
                      <TextBlock Text="Archivos" FontSize="15" FontWeight="Bold"/>
                      <TextBlock x:Name="OptionsPath" Text="" Style="{StaticResource Whisper}" TextWrapping="Wrap" Margin="0,6,0,0"/>
                      <Button x:Name="OpenOptionsButton" Content="Abrir options.ini" Style="{StaticResource Outlined}"
                              HorizontalAlignment="Left" Margin="0,12,0,0"/>
                    </StackPanel>
                  </Border>
                </StackPanel>
              </ScrollViewer>

              <!-- REGISTRO -->
              <Grid x:Name="PaneConsole" Visibility="Collapsed">
                <Grid.RowDefinitions>
                  <RowDefinition Height="Auto"/>
                  <RowDefinition Height="*"/>
                </Grid.RowDefinitions>
                <Grid Grid.Row="0" Margin="0,0,0,10">
                  <TextBlock Text="Lo que va escribiendo el juego mientras corre" Style="{StaticResource Muted}" VerticalAlignment="Center"/>
                  <Button x:Name="RefreshLogButton" Content="Actualizar" Style="{StaticResource Outlined}"
                          HorizontalAlignment="Right"/>
                </Grid>
                <Border Grid.Row="1" Background="#070A0F" CornerRadius="8" BorderBrush="{StaticResource Border}"
                        BorderThickness="1" Padding="4">
                  <TextBox x:Name="LogBox" IsReadOnly="True" Background="Transparent" BorderThickness="0"
                           Foreground="{StaticResource FgMuted}" FontFamily="Consolas" FontSize="11.5"
                           VerticalScrollBarVisibility="Auto" HorizontalScrollBarVisibility="Auto"
                           TextWrapping="NoWrap" AcceptsReturn="True"/>
                </Border>
              </Grid>
            </Grid>
          </Grid>
        </Border>
      </Grid>

      <!-- barra inferior: estado a la izquierda, botones a la derecha -->
      <Border Grid.Row="2" BorderThickness="0,1,0,0" BorderBrush="{StaticResource Border}">
        <Grid Margin="24,0,18,0">
          <StackPanel Orientation="Horizontal" VerticalAlignment="Center">
            <Ellipse x:Name="StatusDot" Width="8" Height="8" Fill="{StaticResource Ok}" VerticalAlignment="Center"/>
            <TextBlock x:Name="StatusText" Text="Iniciando..." Style="{StaticResource Muted}" Margin="10,0,0,0"
                       VerticalAlignment="Center" TextTrimming="CharacterEllipsis"/>
          </StackPanel>
          <StackPanel Orientation="Horizontal" HorizontalAlignment="Right" VerticalAlignment="Center">
            <Border Background="{StaticResource Surface}" CornerRadius="8" BorderBrush="{StaticResource Border}"
                    BorderThickness="1" Padding="3" VerticalAlignment="Center" Margin="0,0,12,0">
              <StackPanel Orientation="Horizontal">
                <RadioButton x:Name="SeriesXBox" Content="Series X" Style="{StaticResource Segment}"
                             GroupName="Consola"/>
                <RadioButton x:Name="SeriesSBox" Content="Series S" Style="{StaticResource Segment}"
                             GroupName="Consola" Margin="3,0,0,0"/>
              </StackPanel>
            </Border>
            <Button x:Name="ConsoleButton" Content="Ver registro" Style="{StaticResource Ghost}"/>
            <Button x:Name="PlayButton" Content="Jugar" Style="{StaticResource Play}" Margin="8,0,0,0"/>
          </StackPanel>
        </Grid>
      </Border>
    </Grid>
  </Border>
</Window>
'@

$reader = New-Object System.Xml.XmlNodeReader $xaml
$win = [Windows.Markup.XamlReader]::Load($reader)

# Si el area util del monitor es corta, la ventana se encoge: nunca debe
# quedarse contenido por debajo del borde (los desplegables quedaban fuera).
try {
    $area = [System.Windows.SystemParameters]::WorkArea
    if ($area.Height -gt 0) {
        $win.MaxHeight = [math]::Max(620, $area.Height - 24)
        $win.MaxWidth  = [math]::Max(960, $area.Width - 24)
        if ($win.Height -gt $win.MaxHeight) { $win.Height = $win.MaxHeight }
        if ($win.Width  -gt $win.MaxWidth)  { $win.Width  = $win.MaxWidth }
    }
} catch { }

$el = { param($n) $win.FindName($n) }

$navPlay     = & $el 'NavPlay'
$navGames    = & $el 'NavGames'
$navScreen   = & $el 'NavScreen'
$navSettings = & $el 'NavSettings'
$navConsole  = & $el 'NavConsole'
$panePlay    = & $el 'PanePlay'
$paneGames   = & $el 'PaneGames'
$paneScreen  = & $el 'PaneScreen'
$paneSetting = & $el 'PaneSettings'
$paneConsole = & $el 'PaneConsole'
$pageTitle   = & $el 'PageTitle'
$pageMeta    = & $el 'PageMeta'
$statusText  = & $el 'StatusText'
$statusDot   = & $el 'StatusDot'
$playButton  = & $el 'PlayButton'
$seriesXBox  = & $el 'SeriesXBox'
$seriesSBox  = & $el 'SeriesSBox'
$gamesList   = & $el 'GamesList'
$noGames     = & $el 'NoGames'
$gamesBadge  = & $el 'GamesBadge'
$fpsBox      = & $el 'FpsBox'
$coresBox    = & $el 'CoresBox'
$introBox    = & $el 'IntroBox'
$monitorBox  = & $el 'MonitorBox'
$scaleBox    = & $el 'ScaleBox'
$logBox      = & $el 'LogBox'
$titleBar    = & $el 'TitleBar'
$wordmark    = & $el 'Wordmark'
$wordmarkBy  = & $el 'WordmarkBy'
$versionLbl  = & $el 'VersionLabel'
$versionSub  = & $el 'VersionSub'
$carIndex    = & $el 'CarouselIndex'
$gameCards   = & $el 'GameCards'
$quickCards  = & $el 'QuickCards'

$buildTxt = Join-Path $here 'BUILD.txt'
if (Test-Path -LiteralPath $buildTxt) {
    $v = (Get-Content -LiteralPath $buildTxt -TotalCount 1).Trim()
    $versionLbl.Text = ($v -split '\s+-\s+')[0]
}
$script:seriesS = ($options.console -eq 'series-s')
$seriesSBox.IsChecked = $script:seriesS
$seriesXBox.IsChecked = -not $script:seriesS

function Update-Console {
    $name = if ($script:seriesS) { 'Series S' } else { 'Series X' }
    $versionSub.Text = if ($monitor) { "$name - $($monitor.Width)x$($monitor.Height)" } else { "$name PC" }
    (& $el 'FactScreen').Text = if ($monitor) { "$($monitor.Width)x$($monitor.Height) - $name" } else { $name }
}

$seriesXBox.Add_Checked({
    $script:seriesS = $false
    Update-Console
})
$seriesSBox.Add_Checked({
    $script:seriesS = $true
    Update-Console
})
Update-Console

# ------------------------------------------------- iconos de las tarjetas ---
# Trazos simples sobre una rejilla de 24x24. Se dibujan, no son fuentes:
# asi no hay riesgo de que un glifo salga como un cuadro en otro Windows.
$script:cardIcons = @{
    monitor = 'M3,5 H21 V16 H3 Z M9,20 H15 M12,16 V20'
    output  = 'M3,5 H11 V19 H3 Z M14,12 H21 M18,9 L21,12 L18,15'
    render  = 'M7,7 H17 V17 H7 Z M10,4 V7 M14,4 V7 M10,17 V20 M14,17 V20 M4,10 H7 M4,14 H7 M17,10 H20 M17,14 H20'
    light   = 'M12,9 A3,3 0 1 0 12,15 A3,3 0 1 0 12,9 M12,3 V5 M12,19 V21 M3,12 H5 M19,12 H21 M5.5,5.5 L7,7 M17,17 L18.5,18.5 M18.5,5.5 L17,7 M7,17 L5.5,18.5'
    gauge   = 'M4,18 A8,8 0 0 1 20,18 M12,18 L16.5,10.5 M12,18 A1,1 0 1 0 12.01,18'
    limit   = 'M7,11 H17 V20 H7 Z M9.5,11 V8.5 A2.5,2.5 0 0 1 14.5,8.5 V11'
    cores   = 'M5,5 H19 V19 H5 Z M5,9.6 H19 M5,14.3 H19 M9.6,5 V19 M14.3,5 V19'
}

$script:cardValue = @{}

function New-CardIcon([string]$kind) {
    $canvas = New-Object System.Windows.Controls.Canvas
    $canvas.Width = 24
    $canvas.Height = 24
    $path = New-Object System.Windows.Shapes.Path
    $path.Data = [System.Windows.Media.Geometry]::Parse($script:cardIcons[$kind])
    $path.Stroke = [Windows.Media.Brushes]::White
    $path.Fill = [Windows.Media.Brushes]::Transparent
    $path.StrokeThickness = 1.7
    $path.StrokeLineJoin = [System.Windows.Media.PenLineJoin]::Round
    $path.StrokeStartLineCap = [System.Windows.Media.PenLineCap]::Round
    $path.StrokeEndLineCap = [System.Windows.Media.PenLineCap]::Round
    [void]$canvas.Children.Add($path)
    return $canvas
}

# Tarjeta de ajuste: icono a la izquierda, titulo y valor a la derecha.
# onClick distinto de nulo la vuelve pulsable (se recorre con cada pulsacion).
function New-QuickCard([string]$key, [string]$icon, [string]$title, [string]$hint, $onClick) {
    $card = New-Object System.Windows.Controls.Border
    $card.Width = 152
    $card.Height = 74
    $card.Margin = New-Object System.Windows.Thickness(0, 0, 8, 0)
    $card.CornerRadius = New-Object System.Windows.CornerRadius(9)
    $card.Background = $win.FindResource('Surface')
    $card.BorderThickness = New-Object System.Windows.Thickness(1)
    $card.BorderBrush = if ($onClick) { $win.FindResource('Accent') } else { $win.FindResource('Border') }
    $card.Padding = New-Object System.Windows.Thickness(9, 9, 9, 9)
    $card.ClipToBounds = $true

    $grid = New-Object System.Windows.Controls.Grid
    $grid.ColumnDefinitions.Add((New-Object System.Windows.Controls.ColumnDefinition -Property @{ Width = [System.Windows.GridLength]::new(30) }))
    $grid.ColumnDefinitions.Add((New-Object System.Windows.Controls.ColumnDefinition -Property @{ Width = [System.Windows.GridLength]::new(1, [System.Windows.GridUnitType]::Star) }))

    $chip = New-Object System.Windows.Controls.Border
    $chip.Width = 30
    $chip.Height = 30
    $chip.CornerRadius = New-Object System.Windows.CornerRadius(7)
    $chip.Background = if ($onClick) { $win.FindResource('Accent') } else { $win.FindResource('BorderStrong') }
    $chip.VerticalAlignment = 'Top'
    $chip.Child = New-CardIcon $icon
    [System.Windows.Controls.Grid]::SetColumn($chip, 0)
    [void]$grid.Children.Add($chip)

    $text = New-Object System.Windows.Controls.StackPanel
    $text.Margin = New-Object System.Windows.Thickness(9, 0, 0, 0)
    $text.VerticalAlignment = 'Center'
    [System.Windows.Controls.Grid]::SetColumn($text, 1)

    $cap = New-Object System.Windows.Controls.TextBlock
    $cap.Text = $title.ToUpperInvariant()
    $cap.FontSize = 9.5
    $cap.FontWeight = [Windows.FontWeights]::Bold
    $cap.Foreground = $win.FindResource('FgSubtle')
    [void]$text.Children.Add($cap)

    $val = New-Object System.Windows.Controls.TextBlock
    $val.Text = '—'
    $val.FontSize = 13
    $val.FontWeight = [Windows.FontWeights]::Bold
    $val.Foreground = $win.FindResource('Fg')
    $val.Margin = New-Object System.Windows.Thickness(0, 1, 0, 0)
    $val.TextTrimming = 'CharacterEllipsis'
    [void]$text.Children.Add($val)

    if ($hint) {
        $small = New-Object System.Windows.Controls.TextBlock
        $small.Text = $hint
        $small.FontSize = 9.5
        $small.FontWeight = [Windows.FontWeights]::SemiBold
        $small.Foreground = $win.FindResource('FgSubtle')
        $small.Margin = New-Object System.Windows.Thickness(0, 1, 0, 0)
        $small.TextTrimming = 'CharacterEllipsis'
        [void]$text.Children.Add($small)
    }

    [void]$grid.Children.Add($text)
    $card.Child = $grid
    $script:cardValue[$key] = $val

    if ($onClick) {
        $card.Cursor = 'Hand'
        [System.Windows.Automation.AutomationProperties]::SetName($card, $title)
        $card.Add_MouseEnter({ $this.Background = $win.FindResource('SurfaceHover') }.GetNewClosure())
        $card.Add_MouseLeave({ $this.Background = $win.FindResource('Surface') }.GetNewClosure())
        $card.Add_MouseLeftButtonUp({ & $onClick }.GetNewClosure())
    }
    return $card
}

# Recorre una lista con cada pulsacion sobre la tarjeta.
function Step-List($combo) {
    if (-not $combo -or $combo.Items.Count -eq 0) { return }
    $next = $combo.SelectedIndex + 1
    if ($next -ge $combo.Items.Count -or $next -lt 0) { $next = 0 }
    $combo.SelectedIndex = $next
    Update-QuickCards
    Save-OptionsNow
}

function Save-OptionsNow {
    try {
        $options.frame_rate    = [string]$fpsBox.SelectedItem
        $options.cores         = if ($coresBox.SelectedIndex -ge 0) { $coreValues[$coresBox.SelectedIndex] } else { 'free' }
        $options.monitor       = if ($monitorBox.SelectedItem) { [string]$monitorBox.SelectedItem } else { 'auto' }
        $options.upscaler_mode = if ($scaleBox.SelectedItem) { [string]$scaleBox.SelectedItem } else { 'auto' }
        $options.console       = if ($script:seriesS) { 'series-s' } else { 'series-x' }
        Write-Options $options
    } catch { }
}

function Update-QuickCards {
    if (-not $script:cardValue -or $script:cardValue.Count -eq 0) { return }
    $monSel = if ($monitorBox.SelectedItem) { [string]$monitorBox.SelectedItem } else { 'auto' }
    $monTxt = if ($monSel -eq 'auto' -and $monitor) { "$($monitor.Width) x $($monitor.Height)" } else { $monSel }
    if ($script:cardValue.ContainsKey('monitor')) { $script:cardValue['monitor'].Text = $monTxt }
    if ($script:cardValue.ContainsKey('output'))  { $script:cardValue['output'].Text  = $outSize.Text }
    if ($script:cardValue.ContainsKey('render'))  { $script:cardValue['render'].Text  = "$($render[0]) x $($render[1])" }
    if ($script:cardValue.ContainsKey('light'))   { $script:cardValue['light'].Text   = 'RTGI' }
    if ($script:cardValue.ContainsKey('limit'))   { $script:cardValue['limit'].Text   = "$($fpsBox.SelectedItem) fps" }
    if ($script:cardValue.ContainsKey('cores')) {
        $c = switch ($coresBox.SelectedIndex) { 0 { 'Todos' } 1 { 'Rapidos' } 2 { 'Consola' } default { 'Todos' } }
        $script:cardValue['cores'].Text = $c
    }
}

# Textos de la pantalla.
$monitorLine = if ($monitor) { "$($monitor.Width) x $($monitor.Height)  -  $($monitor.Hz) Hz" } else { 'no se pudo leer' }
(& $el 'ScreenMonitor').Text = $monitorLine
(& $el 'ScreenOutput').Text  = $outSize.Text
(& $el 'ScreenRender').Text  = "$($render[0])x$($render[1])"
(& $el 'ScreenScale').Text   = $outScale.Text
(& $el 'ScreenWhy').Text = (
    "Se renderiza en $($render[0])x$($render[1]) y se reescala a $($outSize.Text). " +
    "Asi el juego trabaja en $('{0:N1}' -f ($render[0] * $render[1] / 1e6)) MP " +
    "y la imagen llega al panel sin doble escalado."
)
(& $el 'FactGpu').Text    = if ($gpuName) { $gpuName } else { 'GPU' }
(& $el 'FactGame').Text   = if ($script:chosen) { (Get-GameName $script:chosen) } else { 'Sin juego' }
(& $el 'OptionsPath').Text = $optFile

# Listas de los desplegables.
foreach ($v in @('30', '40', '60')) { [void]$fpsBox.Items.Add($v) }
$fpsBox.SelectedItem = if ($options.frame_rate -in @('30', '40', '60')) { $options.frame_rate } else { '30' }
foreach ($v in @('Todos los nucleos', 'Solo los nucleos rapidos', 'Como la consola')) { [void]$coresBox.Items.Add($v) }
$coreValues = @('free', 'fast', 'title')
$coreIndex = [array]::IndexOf($coreValues, [string]$options.cores)
$coresBox.SelectedIndex = if ($coreIndex -ge 0) { $coreIndex } else { 0 }

[void]$monitorBox.Items.Add('auto')
foreach ($s in $engineSizes) { [void]$monitorBox.Items.Add($s.Text) }
$monitorBox.SelectedItem = if ($options.monitor -and $monitorBox.Items.Contains($options.monitor)) { $options.monitor } else { 'auto' }

[void]$scaleBox.Items.Add('auto')
foreach ($s in $scaleChoices) { [void]$scaleBox.Items.Add($s.Text) }
$scaleBox.SelectedItem = if ($options.upscaler_mode -and $scaleBox.Items.Contains($options.upscaler_mode)) { $options.upscaler_mode } else { 'auto' }

# Las tarjetas de ajustes: cada una con su icono, en fila horizontal.
$quickCards.Children.Clear()
[void]$quickCards.Children.Add((New-QuickCard 'monitor' 'monitor' 'Monitor' 'auto = la del panel' { Step-List $monitorBox }))
[void]$quickCards.Children.Add((New-QuickCard 'output'  'output'  'Salida'  'lo que presenta' $null))
[void]$quickCards.Children.Add((New-QuickCard 'render'  'render'  'Render'  'antes del upscaler' $null))
[void]$quickCards.Children.Add((New-QuickCard 'light'   'light'   'Iluminacion' 'ray traced' $null))
[void]$quickCards.Children.Add((New-QuickCard 'limit'   'limit'   'Limite'  'pulsa para cambiar' { Step-List $fpsBox }))
[void]$quickCards.Children.Add((New-QuickCard 'cores'   'cores'   'Procesadores' 'pulsa para cambiar' { Step-List $coresBox }))
Update-QuickCards

# --------------------------------------------------------------- estado ----
function Say([string]$text, [string]$kind = 'ok') {
    $statusText.Text = $text
    $brush = switch ($kind) {
        'warn' { '#FBBF24' }
        'err'  { '#F87171' }
        default { '#4ADE80' }
    }
    $statusDot.Fill = [Windows.Media.SolidColorBrush]::new([Windows.Media.ColorConverter]::ConvertFromString($brush))
}

$panes = @{
    Play     = @{ Pane = $panePlay;    Nav = $navPlay;     Title = 'Jugar';    Meta = '' }
    Games    = @{ Pane = $paneGames;   Nav = $navGames;    Title = 'Juegos';   Meta = 'Detectados en este PC' }
    Screen   = @{ Pane = $paneScreen;  Nav = $navScreen;   Title = 'Pantalla'; Meta = 'Salida y escala salen del monitor' }
    Settings = @{ Pane = $paneSetting; Nav = $navSettings; Title = 'Ajustes';  Meta = 'Se guardan en options.ini al jugar' }
    Console  = @{ Pane = $paneConsole; Nav = $navConsole;  Title = 'Registro'; Meta = 'Lo que escribe el juego mientras corre' }
}

function Show-Pane([string]$id) {
    foreach ($k in $panes.Keys) {
        $panes[$k].Pane.Visibility = if ($k -eq $id) { 'Visible' } else { 'Collapsed' }
        $panes[$k].Nav.IsChecked = ($k -eq $id)
    }
    $pageTitle.Text = $panes[$id].Title
    $pageMeta.Text  = $panes[$id].Meta
    if ($id -eq 'Console') { Update-Log }
    if ($id -eq 'Play') { Update-Live }
}

function Update-GameList {
    $gamesList.Items.Clear()
    foreach ($g in @($script:games)) { [void]$gamesList.Items.Add($g) }
    $n = @($script:games).Count
    $gamesBadge.Text = "$n"
    if ($n -eq 0) {
        $noGames.Visibility = 'Visible'
        $playButton.IsEnabled = $false
        Update-Carousel
        return
    }
    $noGames.Visibility = 'Collapsed'
    $playButton.IsEnabled = $true
    $idx = -1
    $persist = $false
    if ($script:chosen) {
        for ($i = 0; $i -lt @($script:games).Count; $i++) {
            if ($script:games[$i].Path -eq $script:chosen) { $idx = $i; break }
        }
    }
    if ($idx -lt 0) {
        # Nadie eligio todavia (o la ruta guardada ya no sirve): toma el primero
        # detectado y deja la ruta configurada sin preguntar.
        $script:chosen = $script:games[0].Path
        $idx = 0
        $persist = $true
    }
    $gamesList.SelectedIndex = $idx
    if ($persist) {
        try { Set-Content -LiteralPath $gameFile -Value $script:chosen -Encoding utf8 } catch { }
        Write-Games
    }
    (& $el 'FactGame').Text = (Get-GameName $script:chosen)
    Update-Carousel
}

# ------------------------------------------------------------ biblioteca ----
# Portada sin imagen: azul entero de la casa, sin degradados.
$script:coverBlue = '#1D4ED8'

function Get-CoverBrush([string]$name) {
    return [Windows.Media.SolidColorBrush]::new(
        [Windows.Media.ColorConverter]::ConvertFromString($script:coverBlue))
}

function Get-Initials([string]$name) {
    $words = @($name -split '\s+' | Where-Object { $_ })
    if ($words.Count -eq 0) { return '?' }
    if ($words.Count -eq 1) { return $words[0].Substring(0, [math]::Min(2, $words[0].Length)).ToUpperInvariant() }
    return (($words[0][0].ToString() + $words[1][0].ToString()).ToUpperInvariant())
}

# El juego trae sus propias imagenes: splash 1920x1080 y logo cuadrado.
# Se busca primero en la carpeta del juego y luego un nivel arriba.
$script:artSplash = @('xbs_splash.*', '*splash*.png', '*splash*.jpg', '*keyart*.*', '*cover*.*', 'boxart*.*')
$script:artLogo   = @('xbs_logo_480.*', 'xbs_logo_150.*', 'xbs_logo_store.*', 'xbs_logo_44.*',
                      'xbs_logo*.*', '*logo*.png', '*logo*.ico', '*.ico')
$script:artCache  = @{}
$script:artFound  = @{}

function Find-GameImage([string]$dir, [string[]]$patterns) {
    $cacheKey = "$dir|$($patterns[0])"
    if ($script:artFound.ContainsKey($cacheKey)) { return $script:artFound[$cacheKey] }
    $roots = @($dir)
    $up = Split-Path -Parent $dir
    if ($up -and (Test-Path -LiteralPath $up)) { $roots += $up }
    foreach ($pat in $patterns) {
        foreach ($root in $roots) {
            $hit = $null
            try {
                $hit = Get-ChildItem -LiteralPath $root -File -Filter $pat -ErrorAction SilentlyContinue |
                       Sort-Object Length -Descending | Select-Object -First 1
            } catch { }
            if ($hit) {
                $script:artFound[$cacheKey] = $hit.FullName
                return $hit.FullName
            }
        }
    }
    $script:artFound[$cacheKey] = $null

    # ultimo recurso: el juego puede guardar su arte en una subcarpeta
    foreach ($pat in $patterns) {
        $hit = $null
        try {
            $hit = Get-ChildItem -LiteralPath $dir -File -Recurse -Depth 2 -Filter $pat -ErrorAction SilentlyContinue |
                   Sort-Object Length -Descending | Select-Object -First 1
        } catch { }
        if ($hit) {
            $script:artFound[$cacheKey] = $hit.FullName
            return $hit.FullName
        }
    }
    return $null
}

function Get-ArtSource([string]$path, [int]$decodeWidth) {
    $key = "$path|$decodeWidth"
    if ($script:artCache.ContainsKey($key)) { return $script:artCache[$key] }
    try {
        $bi = New-Object System.Windows.Media.Imaging.BitmapImage
        $bi.BeginInit()
        $bi.CacheOption = [System.Windows.Media.Imaging.BitmapCacheOption]::OnLoad
        $bi.CreateOptions = [System.Windows.Media.Imaging.BitmapCreateOptions]::IgnoreImageCache
        $bi.UriSource = New-Object System.Uri($path)
        if ($decodeWidth -gt 0) { $bi.DecodePixelWidth = $decodeWidth }
        $bi.EndInit()
        $bi.Freeze()
        $script:artCache[$key] = $bi
        return $bi
    } catch {
        $script:artCache[$key] = $null
        return $null
    }
}

function Get-ArtBrush([string]$path, [int]$decodeWidth) {
    $src = Get-ArtSource $path $decodeWidth
    if (-not $src) { return $null }
    $br = New-Object System.Windows.Media.ImageBrush
    $br.ImageSource = $src
    $br.Stretch = [Windows.Media.Stretch]::UniformToFill
    return $br
}

function New-GameArt($game, [bool]$selected) {
    $splash = Find-GameImage $game.Path $script:artSplash
    $logo   = Find-GameImage $game.Path $script:artLogo

    # capa base: degradado propio, por si el juego no trae imagenes
    $grid = New-Object System.Windows.Controls.Grid
    $grid.ClipToBounds = $true
    $base = New-Object System.Windows.Controls.Border
    $base.Background = Get-CoverBrush $game.Name
    $grid.Children.Add($base) | Out-Null

    if ($splash) {
        $paint = New-Object System.Windows.Controls.Border
        $brush = Get-ArtBrush $splash 400
        if ($brush) { $paint.Background = $brush }
        $grid.Children.Add($paint) | Out-Null
    }

    if ($logo) {
        $badge = New-Object System.Windows.Controls.Border
        $brush = Get-ArtBrush $logo 128
        if ($brush) {
            $brush.Stretch = [Windows.Media.Stretch]::UniformToFill
            $badge.Background = $brush
            $badge.CornerRadius = New-Object System.Windows.CornerRadius(6)
            $badge.BorderThickness = New-Object System.Windows.Thickness(1)
            $badge.BorderBrush = [Windows.Media.SolidColorBrush]::new(
                [Windows.Media.ColorConverter]::ConvertFromString('#66708A'))
            if ($splash) {
                # sello pequeno arriba a la izquierda, como Xbox
                $badge.Width = 32; $badge.Height = 32
                $badge.HorizontalAlignment = 'Left'
                $badge.VerticalAlignment = 'Top'
                $badge.Margin = New-Object System.Windows.Thickness(8, 8, 0, 0)
            } else {
                $badge.Width = 84; $badge.Height = 84
                $badge.HorizontalAlignment = 'Center'
                $badge.VerticalAlignment = 'Center'
            }
            $grid.Children.Add($badge) | Out-Null
        }
    } elseif (-not $splash) {
        $letter = New-Object System.Windows.Controls.TextBlock
        $letter.Text = Get-Initials $game.Name
        $letter.FontSize = 38
        $letter.FontWeight = [Windows.FontWeights]::Black
        $letter.Foreground = [Windows.Media.SolidColorBrush]::new(
            [Windows.Media.ColorConverter]::ConvertFromString('#FFFFFF'))
        $letter.Opacity = 1.0
        $letter.HorizontalAlignment = 'Center'
        $letter.VerticalAlignment = 'Center'
        $grid.Children.Add($letter) | Out-Null
    }

    $art = New-Object System.Windows.Controls.Border
    $art.Height = 104
    $art.CornerRadius = New-Object System.Windows.CornerRadius(6)
    $art.ClipToBounds = $true
    $art.Child = $grid
    return $art
}

function New-GameCard($game, [bool]$selected) {
    $card = New-Object System.Windows.Controls.Button
    $card.Width = 178
    $card.Margin = New-Object System.Windows.Thickness(0, 0, 12, 4)
    $card.Cursor = 'Hand'
    $card.Background = [Windows.Media.Brushes]::Transparent
    $card.BorderThickness = New-Object System.Windows.Thickness(0)
    $card.Padding = New-Object System.Windows.Thickness(0)
    [System.Windows.Automation.AutomationProperties]::SetName($card, $game.Name)

    $shell = New-Object System.Windows.Controls.Border
    $shell.CornerRadius = New-Object System.Windows.CornerRadius(9)
    $shell.Background = $win.FindResource('Surface')
    $shell.BorderBrush = if ($selected) { $win.FindResource('Accent') } else { $win.FindResource('Border') }
    $shell.BorderThickness = New-Object System.Windows.Thickness($(if ($selected) { 2 } else { 1 }))
    $shell.Padding = New-Object System.Windows.Thickness(6)
    $card.Content = $shell

    $inner = New-Object System.Windows.Controls.StackPanel

    # portada: imagen del juego (splash + logo) o degradado con iniciales
    [void]$inner.Children.Add((New-GameArt $game $selected))

    # nombre
    $title = New-Object System.Windows.Controls.TextBlock
    $title.Text = $game.Name
    $title.FontSize = 13
    $title.FontWeight = [Windows.FontWeights]::SemiBold
    $title.Foreground = $win.FindResource('Fg')
    $title.TextWrapping = 'Wrap'
    $title.TextTrimming = 'CharacterEllipsis'
    $title.MaxHeight = 34
    $title.Margin = New-Object System.Windows.Thickness(2, 9, 2, 0)
    [void]$inner.Children.Add($title)

    # pie: consola o etiqueta de elegido
    $foot = New-Object System.Windows.Controls.TextBlock
    $foot.Text = if ($selected) { 'ELEGIDO' } else { 'Pulsa para elegir' }
    $foot.FontSize = 10.5
    $foot.FontWeight = if ($selected) { [Windows.FontWeights]::Bold } else { [Windows.FontWeights]::Normal }
    $foot.Foreground = if ($selected) { $win.FindResource('Accent') } else { $win.FindResource('FgSubtle') }
    $foot.Margin = New-Object System.Windows.Thickness(2, 6, 2, 2)
    [void]$inner.Children.Add($foot)

    $shell.Child = $inner

    $target = $game.Path
    $card.Add_Click({ Set-Chosen $target }.GetNewClosure())
    return $card
}

function Set-Chosen([string]$path, [switch]$Quiet) {
    if (-not $path) { return }
    $script:chosen = $path
    try { Set-Content -LiteralPath $gameFile -Value $path -Encoding utf8 } catch { }
    Update-GameList
    if (-not $Quiet) { Say "Elegido: $(Get-GameName $path)" }
}

function Update-Carousel {
    $list = @($script:games)
    $gameCards.Children.Clear()

    if ($list.Count -eq 0) {
        $carIndex.Text = ''
        $empty = New-Object System.Windows.Controls.TextBlock
        $empty.Text = 'No se encontro ningun juego todavia. Anade la carpeta en Juegos.'
        $empty.Foreground = $win.FindResource('FgSubtle')
        $empty.FontSize = 13
        $empty.Margin = New-Object System.Windows.Thickness(2, 10, 0, 10)
        [void]$gameCards.Children.Add($empty)
        return
    }

    $at = 0
    for ($i = 0; $i -lt $list.Count; $i++) {
        if ($list[$i].Path -eq $script:chosen) { $at = $i; break }
    }
    $carIndex.Text = if ($list.Count -eq 1) { '1 juego' } else { "$($at + 1) de $($list.Count)" }

    for ($i = 0; $i -lt $list.Count; $i++) {
        [void]$gameCards.Children.Add((New-GameCard $list[$i] ($i -eq $at)))
    }
}

function Update-Live {
    # Del registro sale el ritmo real: la ultima linea de fps y la sesion.
    if (-not (Test-Path -LiteralPath $logFile)) {
        (& $el 'StatFps').Text = '—'
        (& $el 'StatMs').Text = '—'
        return
    }
    try {
        $tail = Get-Content -LiteralPath $logFile -Tail 60 -ErrorAction Stop
        $best = $null
        foreach ($line in $tail) {
            $plain = $line -replace '\x1b\[[0-9;]*m', ''
            if ($plain -match '([\d.]+) fps, ([\d.]+) ms/frame') {
                $best = @([double]$matches[1], [double]$matches[2])
            }
        }
        if ($best) {
            (& $el 'StatFps').Text = ('{0:N1}' -f $best[0])
            (& $el 'StatMs').Text  = ('{0:N1} ms' -f $best[1])
        }
    } catch { }
}

function Update-Log {
    if (-not (Test-Path -LiteralPath $logFile)) {
        $logBox.Text = "No hay registro todavia: $logFile"
        return
    }
    try {
        $lines = Get-Content -LiteralPath $logFile -Tail 400 -ErrorAction Stop
        $clean = foreach ($l in $lines) { $l -replace '\x1b\[[0-9;]*m', '' }
        $logBox.Text = ($clean -join "`r`n")
        $logBox.ScrollToEnd()
    } catch {
        $logBox.Text = "No se pudo leer el registro: $($_.Exception.Message)"
    }
}

# --------------------------------------------------------------- eventos ---
$titleBar.Add_MouseLeftButtonDown({ try { $win.DragMove() } catch { } })
(& $el 'CloseButton').Add_Click({ $win.Close() })
(& $el 'MinButton').Add_Click({ $win.WindowState = 'Minimized' })

$navPlay.Add_Click({ Show-Pane 'Play' })
$navGames.Add_Click({ Show-Pane 'Games' })
$navScreen.Add_Click({ Show-Pane 'Screen' })
$navSettings.Add_Click({ Show-Pane 'Settings' })
$navConsole.Add_Click({ Show-Pane 'Console' })

$gamesList.Add_SelectionChanged({
    if ($null -eq $gamesList.SelectedItem) { return }
    $script:chosen = $gamesList.SelectedItem.Path
    (& $el 'FactGame').Text = $gamesList.SelectedItem.Name
})

(& $el 'RescanButton').Add_Click({
    (& $el 'RescanButton').IsEnabled = $false
    Say 'Buscando juegos en las carpetas habituales...' 'warn'
    $win.Dispatcher.Invoke([action] { }, [System.Windows.Threading.DispatcherPriority]::Render)
    try {
        $script:games = @(Find-Games)
        Update-GameList
        Say "Encontrados: $(@($script:games).Count)."
    } catch {
        Say "No se pudo buscar: $($_.Exception.Message)" 'err'
    }
    (& $el 'RescanButton').IsEnabled = $true
})

(& $el 'AddFolderButton').Add_Click({
    Add-Type -AssemblyName System.Windows.Forms
    $dlg = New-Object System.Windows.Forms.FolderBrowserDialog
    $dlg.Description = "Carpeta del juego (la que tiene $titleExe)"
    $dlg.ShowNewFolderButton = $false
    if ($dlg.ShowDialog() -ne [System.Windows.Forms.DialogResult]::OK) { return }
    $dir = $dlg.SelectedPath
    if (-not (Test-Path -LiteralPath (Join-Path $dir $titleExe))) {
        Say "Esa carpeta no tiene $titleExe." 'err'
        return
    }
    $g = [pscustomobject]@{ Name = (Get-GameName $dir); Path = $dir; Exe = (Join-Path $dir $titleExe) }
    $list = New-Object System.Collections.ArrayList
    foreach ($old in @($script:games)) { if ($old.Path -ne $dir) { [void]$list.Add($old) } }
    [void]$list.Add($g)
    $script:games  = @($list | Sort-Object Name)
    $script:chosen = $dir
    Update-GameList
    Say "Anadido: $($g.Name)"
})

(& $el 'AllSettingsButton').Add_Click({ Show-Pane 'Settings' })
(& $el 'ConsoleButton').Add_Click({ Show-Pane 'Console' })
(& $el 'RefreshLogButton').Add_Click({ Update-Log; Say 'Registro actualizado.' })

(& $el 'FolderButton').Add_Click({
    Start-Process -FilePath 'explorer.exe' -ArgumentList "`"$here`""
})

(& $el 'OpenOptionsButton').Add_Click({
    if (Test-Path -LiteralPath $optFile) { Start-Process -FilePath 'notepad.exe' -ArgumentList "`"$optFile`"" }
})

$playButton.Add_Click({
    if (-not $script:chosen) {
        Say 'Elige un juego primero (o anade su carpeta).' 'warn'
        Show-Pane 'Games'
        return
    }
    if (-not (Test-Path -LiteralPath (Join-Path $script:chosen $titleExe))) {
        Say "No esta $titleExe en $($script:chosen)." 'err'
        Show-Pane 'Games'
        return
    }
    $options.frame_rate    = [string]$fpsBox.SelectedItem
    $options.cores         = if ($coresBox.SelectedIndex -ge 0) { $coreValues[$coresBox.SelectedIndex] } else { 'free' }
    $options.monitor       = if ($monitorBox.SelectedItem) { [string]$monitorBox.SelectedItem } else { 'auto' }
    $options.upscaler_mode = if ($scaleBox.SelectedItem) { [string]$scaleBox.SelectedItem } else { 'auto' }
    $options.console       = if ($script:seriesS) { 'series-s' } else { 'series-x' }
    Write-Options $options
    Set-Content -LiteralPath $gameFile -Value $script:chosen -Encoding utf8
    Write-Games

    $argList = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', ('"' + (Join-Path $bin 'launch.ps1') + '"'))
    if ($introBox.IsChecked) { $argList += '-Intro' }
    if ($script:seriesS) { $argList += '-SeriesS' }

    Say ('Arrancando en Series {0}...' -f $(if ($script:seriesS) { 'S' } else { 'X' })) 'warn'
    $playButton.IsEnabled = $false
    $win.Dispatcher.Invoke([action] { }, [System.Windows.Threading.DispatcherPriority]::Render)
    try {
        Start-Process -FilePath 'powershell.exe' -ArgumentList $argList -WorkingDirectory $here -WindowStyle Hidden
        Start-Sleep -Milliseconds 900
        $win.Close()
    } catch {
        Say "No se pudo arrancar: $($_.Exception.Message)" 'err'
        $playButton.IsEnabled = $true
    }
})

$win.Add_Loaded({
    Update-GameList
    Show-Pane 'Play'
    # El grupo de radios se recoloca al cargar: se fija aqui, al final.
    $seriesSBox.IsChecked = $script:seriesS
    $seriesXBox.IsChecked = -not $script:seriesS
    Update-Console
    if (@($script:games).Count -eq 0) {
        Say 'No se encontro ningun juego. Anade su carpeta en Juegos.' 'warn'
    } else {
        $n = @($script:games).Count
        Say ("Listo: {0} {1}, {2} en el panel." -f $n, $(if ($n -eq 1) { 'juego' } else { 'juegos' }), $outSize.Text)
    }
})

[void]$win.ShowDialog()
