# Lanzador visual

`ShadeX Launcher.cmd` (en la raíz del paquete) abre el panel. La disposición y la
paleta son las del panel de VODKA (`vodka-src/launcher/src/shell.css` y
`main.ts`), no una invención:

- **Barra lateral de 212 px** con el nombre de marca en itálica negra, pestañas
  de 42 px (Jugar, Juegos, Pantalla, Ajustes, Registro) y el pie con la versión.
- **Lienzo** (`#141210`) con cabecera de página y las tarjetas de ajustes.
- **Barra inferior de 72 px**: el estado a la izquierda y los botones a la
  derecha, con «Jugar» relleno del color de acento.
- Paleta «ember» de VODKA: marco `#0C0B0A`, superficie `#1C1917`, acento
  naranja `#F97316`, radios de 8 y 6 px.

## Qué hace

- **Juegos**: busca `game_scarlett_master.exe` en el Escritorio, Documentos,
  `C:\Games`, `C:\XboxGames`, `Program Files*`, otras unidades y las
  bibliotecas de Steam; añade los que elijas a mano y los recuerda
  (`games.json`).
- **Pantalla**: lee el monitor real (tamaño y Hz) y elige salida y escala. Nada
  de tamaños fijos: el motor solo acepta unos pocos tamaños, así que se toma el
  del panel y, si no está en su lista, el mayor que quepa.
- **Jugar**: muestra el ritmo real leyendo la última línea de `logs\play.log`;
  guarda `options.ini` y `game-dir.txt` y arranca `bin\launch.ps1`.
- **Registro**: las últimas 400 líneas de `logs\play.log`, sin códigos de color.

![panel](launcher-preview.png)

## Por qué la salida es la del monitor

Medido en una hora de partida con salida 4K sobre un panel 3440×1440: el juego
reescalaba a 8,3 MP y Windows lo volvía a bajar a 5 MP. Eran 12,0 MP de trabajo
por cuadro y 42,3 ms de mediana (23,6 fps), con la GPU sin descansar ni 2 ms.
A 3440×1440 son 7,9 MP (−34 %) y los píxeles llegan 1:1 al panel, sin el doble
escalado.

## Archivos

| archivo | papel |
|---|---|
| `ShadeX Launcher.cmd` | entrada: abre el lanzador por `bin\launcher.vbs` (sin consola) |
| `bin\launcher.vbs` | arranca PowerShell oculto con `-STA` (WPF lo necesita) |
| `bin\shadex-launcher.ps1` | el panel (WPF, sin dependencias) |
| `bin\launch.ps1` | arranque real del juego; también se puede llamar solo |

El lanzador escribe `options.ini` con `monitor = auto` y `upscaler_mode = auto`;
`launch.ps1` repite la misma detección, así que los `.cmd` de siempre siguen
funcionando aunque se lance sin la ventana.


## Por qué la salida es la del monitor

Medido en una hora de partida con salida 4K sobre un panel 3440×1440: el juego
reescalaba a 8,3 MP y Windows lo volvía a bajar a 5 MP. Eran 12,0 MP de trabajo
por cuadro y 42,3 ms de mediana (23,6 fps), con la GPU sin descansar ni 2 ms.
A 3440×1440 son 7,9 MP (−34 %) y los píxeles llegan 1:1 al panel, sin el doble
escalado.

## Archivos

| archivo | papel |
|---|---|
| `ShadeX Launcher.cmd` | entrada: abre el lanzador por `bin\launcher.vbs` (sin consola) |
| `bin\launcher.vbs` | arranca PowerShell oculto con `-STA` (WPF lo necesita) |
| `bin\shadex-launcher.ps1` | la ventana (WPF, sin dependencias) |
| `bin\launch.ps1` | arranque real del juego; también se puede llamar solo |

El lanzador escribe `options.ini` con `monitor = auto` y `upscaler_mode = auto`;
`launch.ps1` repite la misma detección, así que los `.cmd` de siempre siguen
funcionando aunque se lance sin la ventana.
