# ShadeX Launcher - ventana visual (WPF, sin dependencias).
#
#   - Detecta el monitor y elige la salida y la escala del upscaler (nada fijo).
#   - Detecta los juegos (game_scarlett_master.exe), deja elegirlos o anadir
#     una carpeta a mano.
#   - Guarda options.ini y game-dir.txt y arranca launch.ps1.
#
# Lo abre "ShadeX Launcher.cmd" (que lo lanza con -STA, que WPF necesita).

param([switch]$NoScan)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName PresentationFramework, PresentationCore, WindowsBase

$bin  = $PSScriptRoot
$here = Split-Path -Parent $bin
if (-not (Test-Path (Join-Path $bin 'launch.ps1'))) {
    # Ejecutado desde la carpeta del paquete, no desde bin.
    $here = $PSScriptRoot
    $bin = Join-Path $here 'bin'
}

$optFile   = Join-Path $here 'options.ini'
$gameFile  = Join-Path $here 'game-dir.txt'
$gamesFile = Join-Path $here 'games.json'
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
'@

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

# Los tamanos y las escalas que el motor acepta (no admite otros).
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
    foreach ($s in $engineSizes) { if (($s.W * $s.H) -le $pixels -and (-not $best -or ($s.W * $s.H) -gt ($best.W * $best.H))) { $best = $s } }
    if ($best) { return $best }
    return $engineSizes[7]
}

function Select-Scale($out) {
    $low, $high = 2.2e6, 3.8e6
    $picked = $null
    foreach ($s in $scaleChoices) {
        $px = ($out.W * $s.Value) * ($out.H * $s.Value)
        if ($px -ge $low) { $picked = $s; break }
    }
    if (-not $picked) { $picked = $scaleChoices[-1] }
    $fits = $null
    foreach ($s in $scaleChoices) {
        $px = ($out.W * $s.Value) * ($out.H * $s.Value)
        if ($px -le $high) { $fits = $s; break }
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
        $dir = Split-Path -Parent $dir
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
    # Bibliotecas de Steam, si estan.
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
                $found[$k] = [pscustomobject]@{
                    Name = (Get-GameName $dir)
                    Path = $dir
                    Exe  = $h.FullName
                }
            }
        } catch { }
    }
    # Los ya conocidos, aunque hoy no esten en las carpetas buscadas.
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
        cores = 'free'; monitor = 'auto'; upscaler_mode = 'auto'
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
    $text = @"
; ShadeX Series X - 12 GB real. Cap 30. Look Quality intact.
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
"@
    Set-Content -LiteralPath $optFile -Value $text -Encoding utf8
}

function Write-Games {
    if (-not $script:games -or $script:games.Count -eq 0) { return }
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

# ------------------------------------------------------------------ XAML ---
[xml]$xaml = @'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        Title="ShadeX Launcher" Height="660" Width="1020"
        WindowStartupLocation="CenterScreen" WindowStyle="None" AllowsTransparency="True"
        Background="Transparent" ResizeMode="NoResize" FontFamily="Segoe UI">
  <Window.Resources>
    <SolidColorBrush x:Key="Panel" Color="#141A22"/>
    <SolidColorBrush x:Key="Line" Color="#222C38"/>
    <SolidColorBrush x:Key="Muted" Color="#7C8A9A"/>
    <Style TargetType="TextBlock">
      <Setter Property="Foreground" Value="#E8EEF5"/>
    </Style>
    <Style x:Key="Label" TargetType="TextBlock">
      <Setter Property="Foreground" Value="#7C8A9A"/>
      <Setter Property="FontSize" Value="11"/>
      <Setter Property="FontWeight" Value="SemiBold"/>
    </Style>
    <Style x:Key="Field" TargetType="TextBlock">
      <Setter Property="Foreground" Value="#E8EEF5"/>
      <Setter Property="FontSize" Value="14"/>
      <Setter Property="Margin" Value="0,3,0,0"/>
    </Style>
    <Style TargetType="ListBox">
      <Setter Property="Background" Value="Transparent"/>
      <Setter Property="BorderThickness" Value="0"/>
      <Setter Property="ScrollViewer.HorizontalScrollBarVisibility" Value="Disabled"/>
    </Style>
    <Style TargetType="ListBoxItem">
      <Setter Property="Padding" Value="12,10"/>
      <Setter Property="Margin" Value="0,0,0,6"/>
      <Setter Property="Background" Value="#10151C"/>
      <Setter Property="AutomationProperties.Name" Value="{Binding Name}"/>
      <Setter Property="Template">
        <Setter.Value>
          <ControlTemplate TargetType="ListBoxItem">
            <Border x:Name="b" Background="{TemplateBinding Background}" CornerRadius="8"
                    BorderThickness="1" BorderBrush="#1B232D" Padding="{TemplateBinding Padding}">
              <ContentPresenter/>
            </Border>
            <ControlTemplate.Triggers>
              <Trigger Property="IsMouseOver" Value="True">
                <Setter TargetName="b" Property="Background" Value="#18202A"/>
              </Trigger>
              <Trigger Property="IsSelected" Value="True">
                <Setter TargetName="b" Property="Background" Value="#15251F"/>
                <Setter TargetName="b" Property="BorderBrush" Value="#3DDC97"/>
              </Trigger>
            </ControlTemplate.Triggers>
          </ControlTemplate>
        </Setter.Value>
      </Setter>
    </Style>
    <Style TargetType="ComboBox">
      <Setter Property="Background" Value="#10151C"/>
      <Setter Property="Foreground" Value="#E8EEF5"/>
      <Setter Property="BorderBrush" Value="#222C38"/>
      <Setter Property="Padding" Value="8,5"/>
      <Setter Property="FontSize" Value="13"/>
    </Style>
    <Style x:Key="Ghost" TargetType="Button">
      <Setter Property="Background" Value="#10151C"/>
      <Setter Property="Foreground" Value="#C9D4E0"/>
      <Setter Property="BorderBrush" Value="#222C38"/>
      <Setter Property="BorderThickness" Value="1"/>
      <Setter Property="Padding" Value="10,6"/>
      <Setter Property="Cursor" Value="Hand"/>
      <Setter Property="FontSize" Value="12"/>
      <Setter Property="Template">
        <Setter.Value>
          <ControlTemplate TargetType="Button">
            <Border x:Name="b" Background="{TemplateBinding Background}" BorderBrush="{TemplateBinding BorderBrush}"
                    BorderThickness="{TemplateBinding BorderThickness}" CornerRadius="6" Padding="{TemplateBinding Padding}">
              <ContentPresenter HorizontalAlignment="Center" VerticalAlignment="Center"/>
            </Border>
            <ControlTemplate.Triggers>
              <Trigger Property="IsMouseOver" Value="True">
                <Setter TargetName="b" Property="Background" Value="#18202A"/>
                <Setter TargetName="b" Property="BorderBrush" Value="#3DDC97"/>
              </Trigger>
            </ControlTemplate.Triggers>
          </ControlTemplate>
        </Setter.Value>
      </Setter>
    </Style>
    <Style x:Key="Play" TargetType="Button">
      <Setter Property="Foreground" Value="#07110D"/>
      <Setter Property="FontSize" Value="17"/>
      <Setter Property="FontWeight" Value="Bold"/>
      <Setter Property="Cursor" Value="Hand"/>
      <Setter Property="Template">
        <Setter.Value>
          <ControlTemplate TargetType="Button">
            <Border x:Name="b" CornerRadius="10" Padding="18,13">
              <Border.Background>
                <LinearGradientBrush StartPoint="0,0" EndPoint="1,1">
                  <GradientStop Color="#4BE3A4" Offset="0"/>
                  <GradientStop Color="#2FC98A" Offset="1"/>
                </LinearGradientBrush>
              </Border.Background>
              <ContentPresenter HorizontalAlignment="Center" VerticalAlignment="Center"/>
            </Border>
            <ControlTemplate.Triggers>
              <Trigger Property="IsMouseOver" Value="True">
                <Setter TargetName="b" Property="Opacity" Value="0.88"/>
              </Trigger>
              <Trigger Property="IsPressed" Value="True">
                <Setter TargetName="b" Property="Opacity" Value="0.72"/>
              </Trigger>
            </ControlTemplate.Triggers>
          </ControlTemplate>
        </Setter.Value>
      </Setter>
    </Style>
  </Window.Resources>

  <Border CornerRadius="14" Background="#0B0E13" BorderBrush="#1D2632" BorderThickness="1">
    <Grid>
      <Grid.RowDefinitions>
        <RowDefinition Height="64"/>
        <RowDefinition Height="*"/>
        <RowDefinition Height="36"/>
      </Grid.RowDefinitions>

      <Grid x:Name="TitleBar" Grid.Row="0" Background="Transparent">
        <StackPanel Orientation="Horizontal" VerticalAlignment="Center" Margin="22,0,0,0">
          <Border Width="26" Height="26" CornerRadius="7" Background="#3DDC97" VerticalAlignment="Center">
            <TextBlock Text="S" Foreground="#07110D" FontWeight="Bold" FontSize="15"
                       HorizontalAlignment="Center" VerticalAlignment="Center"/>
          </Border>
          <StackPanel Margin="12,0,0,0" VerticalAlignment="Center">
            <TextBlock Text="ShadeX" FontSize="17" FontWeight="Bold"/>
            <TextBlock x:Name="VersionText" Text="Launcher" FontSize="10" Foreground="#7C8A9A"/>
          </StackPanel>
        </StackPanel>
        <Button x:Name="CloseButton" Content="&#x2715;" HorizontalAlignment="Right" VerticalAlignment="Center"
                Margin="0,0,16,0" Width="30" Height="30" FontSize="13" Style="{StaticResource Ghost}"/>
      </Grid>

      <Grid Grid.Row="1" Margin="22,0,22,0">
        <Grid.ColumnDefinitions>
          <ColumnDefinition Width="360"/>
          <ColumnDefinition Width="22"/>
          <ColumnDefinition Width="*"/>
        </Grid.ColumnDefinitions>

        <Grid Grid.Column="0">
          <Grid.RowDefinitions>
            <RowDefinition Height="Auto"/>
            <RowDefinition Height="*"/>
            <RowDefinition Height="Auto"/>
          </Grid.RowDefinitions>
          <DockPanel Grid.Row="0" Margin="0,0,0,10">
            <TextBlock Text="JUEGOS DETECTADOS" Style="{StaticResource Label}" VerticalAlignment="Center"/>
            <TextBlock x:Name="CountText" Text="" HorizontalAlignment="Right" Style="{StaticResource Label}"
                       DockPanel.Dock="Right"/>
          </DockPanel>
          <Grid Grid.Row="1">
            <ListBox x:Name="GamesList">
              <ListBox.ItemTemplate>
                <DataTemplate>
                  <StackPanel>
                    <TextBlock Text="{Binding Name}" FontSize="14" FontWeight="SemiBold"/>
                    <TextBlock Text="{Binding Path}" FontSize="10" Foreground="#7C8A9A"
                               TextTrimming="CharacterEllipsis"/>
                  </StackPanel>
                </DataTemplate>
              </ListBox.ItemTemplate>
            </ListBox>
            <TextBlock x:Name="NoGames" Text="Ninguno detectado. Anade la carpeta del juego."
                       TextWrapping="Wrap" Foreground="#7C8A9A" FontSize="12" Margin="4,8,8,0"
                       Visibility="Collapsed"/>
          </Grid>
          <StackPanel Grid.Row="2" Orientation="Horizontal" Margin="0,12,0,0">
            <Button x:Name="AddFolderButton" Content="+ Anadir carpeta" Style="{StaticResource Ghost}"/>
            <Button x:Name="RescanButton" Content="Buscar otra vez" Style="{StaticResource Ghost}" Margin="8,0,0,0"/>
          </StackPanel>
        </Grid>

        <ScrollViewer Grid.Column="2" VerticalScrollBarVisibility="Auto">
          <StackPanel>
            <TextBlock Text="PANTALLA" Style="{StaticResource Label}" Margin="0,0,0,8"/>

            <Border Background="{StaticResource Panel}" CornerRadius="10" BorderBrush="{StaticResource Line}"
                    BorderThickness="1" Padding="14,12">
              <StackPanel>
                <Grid>
                  <TextBlock Text="Monitor detectado" Style="{StaticResource Label}"/>
                  <TextBlock Text="AUTO" HorizontalAlignment="Right" FontSize="10" FontWeight="Bold"
                             Foreground="#3DDC97"/>
                </Grid>
                <TextBlock x:Name="MonitorText" Text="-" Style="{StaticResource Field}"/>
                <Grid Margin="0,10,0,0">
                  <Grid.ColumnDefinitions>
                    <ColumnDefinition Width="*"/>
                    <ColumnDefinition Width="*"/>
                  </Grid.ColumnDefinitions>
                  <StackPanel Grid.Column="0">
                    <TextBlock Text="Salida" Style="{StaticResource Label}"/>
                    <TextBlock x:Name="OutputText" Text="-" Style="{StaticResource Field}"/>
                  </StackPanel>
                  <StackPanel Grid.Column="1">
                    <TextBlock Text="Render interno" Style="{StaticResource Label}"/>
                    <TextBlock x:Name="RenderText" Text="-" Style="{StaticResource Field}"/>
                  </StackPanel>
                </Grid>
                <TextBlock x:Name="ScaleText" Text="-" Style="{StaticResource Label}" Margin="0,10,0,0"
                           TextWrapping="Wrap"/>
              </StackPanel>
            </Border>

            <TextBlock Text="RENDIMIENTO" Style="{StaticResource Label}" Margin="0,18,0,8"/>

            <Border Background="{StaticResource Panel}" CornerRadius="10" BorderBrush="{StaticResource Line}"
                    BorderThickness="1" Padding="14,12">
              <Grid>
                <Grid.ColumnDefinitions>
                  <ColumnDefinition Width="*"/>
                  <ColumnDefinition Width="*"/>
                </Grid.ColumnDefinitions>
                <Grid.RowDefinitions>
                  <RowDefinition Height="Auto"/>
                  <RowDefinition Height="Auto"/>
                </Grid.RowDefinitions>
                <StackPanel Grid.Row="0" Grid.Column="0" Margin="0,0,10,0">
                  <TextBlock Text="Limite de FPS" Style="{StaticResource Label}"/>
                  <ComboBox x:Name="FpsBox" Margin="0,5,0,0"/>
                </StackPanel>
                <StackPanel Grid.Row="0" Grid.Column="1">
                  <TextBlock Text="Procesadores" Style="{StaticResource Label}"/>
                  <ComboBox x:Name="CoresBox" Margin="0,5,0,0"/>
                </StackPanel>
                <CheckBox x:Name="IntroBox" Grid.Row="1" Grid.ColumnSpan="2"
                          Content="Mostrar los videos de intro" Foreground="#C9D4E0" FontSize="12"
                          Margin="0,14,0,0"/>
              </Grid>
            </Border>

            <Button x:Name="PlayButton" Content="JUGAR" Style="{StaticResource Play}" Margin="0,20,0,0"/>
            <TextBlock x:Name="StatusText" Text="" Foreground="#7C8A9A" FontSize="11"
                       Margin="2,10,0,0" TextWrapping="Wrap"/>
          </StackPanel>
        </ScrollViewer>
      </Grid>

      <Border Grid.Row="2" BorderThickness="0,1,0,0" BorderBrush="#1B232D" Background="#0C1015">
        <TextBlock x:Name="FooterText" Text="" Foreground="#6C7A8A" FontSize="10"
                   VerticalAlignment="Center" Margin="22,0,22,0" TextTrimming="CharacterEllipsis"/>
      </Border>
    </Grid>
  </Border>
</Window>
'@

$reader = New-Object System.Xml.XmlNodeReader $xaml
$win = [Windows.Markup.XamlReader]::Load($reader)

$gamesList  = $win.FindName('GamesList')
$countText  = $win.FindName('CountText')
$noGames    = $win.FindName('NoGames')
$monitorT   = $win.FindName('MonitorText')
$outputT    = $win.FindName('OutputText')
$renderT    = $win.FindName('RenderText')
$scaleT     = $win.FindName('ScaleText')
$fpsBox     = $win.FindName('FpsBox')
$coresBox   = $win.FindName('CoresBox')
$introBox   = $win.FindName('IntroBox')
$playButton = $win.FindName('PlayButton')
$statusT    = $win.FindName('StatusText')
$footerT    = $win.FindName('FooterText')
$titleBar   = $win.FindName('TitleBar')
$rescanBtn  = $win.FindName('RescanButton')
$addBtn     = $win.FindName('AddFolderButton')
$closeBtn   = $win.FindName('CloseButton')
$versionT   = $win.FindName('VersionText')

$buildTxt = Join-Path $here 'BUILD.txt'
if (Test-Path -LiteralPath $buildTxt) { $v = (Get-Content -LiteralPath $buildTxt -TotalCount 1).Trim(); $versionT.Text = ($v -split '\s+-\s+')[0] }

if ($monitor) {
    $monitorT.Text = "$($monitor.Width) x $($monitor.Height)   -   $($monitor.Hz) Hz"
} else {
    $monitorT.Text = 'no se pudo leer; se usa 1920x1080'
}
$outputT.Text = $outSize.Text
$renderT.Text = "$($render[0]) x $($render[1])"
$scaleT.Text  = "DLSS $($outScale.Text): los pixeles llegan 1:1 al panel, sin doble escalado."

$footerT.Text = (
    "Salida {0} ({1:N1} MP)  |  render {2}x{3} ({4:N1} MP)  |  {5}  |  GI Ray Traced en high" -f
    $outSize.Text, ($outSize.W * $outSize.H / 1e6), $render[0], $render[1],
    ($render[0] * $render[1] / 1e6), $outScale.Text
)

foreach ($v in @('30', '40', '60')) { [void]$fpsBox.Items.Add($v) }
$fpsBox.SelectedItem = if ($options.frame_rate -in @('30', '40', '60')) { $options.frame_rate } else { '30' }
foreach ($v in @('free', 'fast', 'title')) { [void]$coresBox.Items.Add($v) }
$coresBox.SelectedItem = if ($options.cores -in @('free', 'fast', 'title')) { $options.cores } else { 'free' }

# --------------------------------------------------------------- dibujar ---
function Update-GameList {
    $gamesList.Items.Clear()
    foreach ($g in $script:games) { [void]$gamesList.Items.Add($g) }
    $countText.Text = "$(@($script:games).Count)"
    if (@($script:games).Count -eq 0) {
        $noGames.Visibility = 'Visible'
        $playButton.IsEnabled = $false
        return
    }
    $noGames.Visibility = 'Collapsed'
    $playButton.IsEnabled = $true
    $idx = 0
    if ($script:chosen) {
        for ($i = 0; $i -lt @($script:games).Count; $i++) {
            if ($script:games[$i].Path -eq $script:chosen) { $idx = $i; break }
        }
    } else {
        $script:chosen = $script:games[0].Path
    }
    $gamesList.SelectedIndex = $idx
}

function Busy([string]$text) {
    $statusT.Text = $text
    $win.Dispatcher.Invoke([action] { }, [System.Windows.Threading.DispatcherPriority]::Render)
}

Update-GameList

# ---------------------------------------------------------------- eventos ---
$titleBar.Add_MouseLeftButtonDown({ try { $win.DragMove() } catch { } })
$closeBtn.Add_Click({ $win.Close() })
$playButton.Add_Click({ })

$gamesList.Add_SelectionChanged({
    if ($null -eq $gamesList.SelectedItem) { return }
    $script:chosen = $gamesList.SelectedItem.Path
    $statusT.Text = ''
})

$rescanBtn.Add_Click({
    $rescanBtn.IsEnabled = $false
    $rescanBtn.Content = 'Buscando...'
    Busy 'Buscando juegos en las carpetas habituales (unos segundos)...'
    try {
        $script:games = @(Find-Games)
        Update-GameList
        $statusT.Text = "Encontrados: $(@($script:games).Count)."
    } catch {
        $statusT.Text = "Error al buscar: $($_.Exception.Message)"
    }
    $rescanBtn.Content = 'Buscar otra vez'
    $rescanBtn.IsEnabled = $true
})

$addBtn.Add_Click({
    Add-Type -AssemblyName System.Windows.Forms
    $dlg = New-Object System.Windows.Forms.FolderBrowserDialog
    $dlg.Description = "Carpeta del juego (la que tiene $titleExe)"
    $dlg.ShowNewFolderButton = $false
    if ($dlg.ShowDialog() -ne [System.Windows.Forms.DialogResult]::OK) { return }
    $dir = $dlg.SelectedPath
    if (-not (Test-Path -LiteralPath (Join-Path $dir $titleExe))) {
        $statusT.Text = "Esa carpeta no tiene $titleExe."
        return
    }
    $g = [pscustomobject]@{ Name = (Get-GameName $dir); Path = $dir; Exe = (Join-Path $dir $titleExe) }
    $list = New-Object System.Collections.ArrayList
    foreach ($old in $script:games) { if ($old.Path -ne $dir) { [void]$list.Add($old) } }
    [void]$list.Add($g)
    $script:games = @($list | Sort-Object Name)
    $script:chosen = $dir
    Update-GameList
    $statusT.Text = "Anadido: $($g.Name)"
})

$playButton.Add_Click({
    if (-not $script:chosen) {
        $statusT.Text = 'Elige un juego primero (o anade su carpeta).'
        return
    }
    if (-not (Test-Path -LiteralPath (Join-Path $script:chosen $titleExe))) {
        $statusT.Text = "No esta $titleExe en $($script:chosen). Anade la carpeta correcta."
        return
    }
    $options.frame_rate = [string]$fpsBox.SelectedItem
    $options.cores = [string]$coresBox.SelectedItem
    Write-Options $options
    Set-Content -LiteralPath $gameFile -Value $script:chosen -Encoding utf8
    Write-Games

    $argList = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', ('"' + (Join-Path $bin 'launch.ps1') + '"'))
    if ($introBox.IsChecked) { $argList += '-Intro' }
    Busy 'Arrancando el juego...'
    $playButton.IsEnabled = $false
    Start-Process -FilePath 'powershell.exe' -ArgumentList $argList -WorkingDirectory $here -WindowStyle Hidden
    Start-Sleep -Milliseconds 800
    $win.Close()
})

$win.Add_Loaded({
    if (@($script:games).Count -eq 0) {
        $statusT.Text = 'No se encontro ningun juego. Anade su carpeta.'
    } else {
        $statusT.Text = "Listo. $(@($script:games).Count) juego(s) detectado(s)."
    }
})

[void]$win.ShowDialog()
