# Lanzador visual

`ShadeX Launcher.cmd` (en la raíz del paquete) abre una ventana WPF con:

- **Juegos detectados**: busca `game_scarlett_master.exe` en las carpetas
  habituales (Escritorio, Documentos, `C:\Games`, `C:\XboxGames`,
  `C:\Program Files*`, unidades `D:`/`E:`/`F:` y las bibliotecas de Steam) y
  recuerda los que se añadan a mano (`games.json`). «+ Añadir carpeta» pide la
  carpeta del juego; «Buscar otra vez» repite la búsqueda.
- **Pantalla**: lee el monitor real (tamaño y Hz) y elige la salida y la escala
  del upscaler. Nada de tamaños fijos: el motor solo acepta unos pocos tamaños,
  así que se toma el del panel si está en su lista y, si no, el mayor que quepa.
- **Rendimiento**: límite de FPS y reparto de procesadores (escribe
  `options.ini`), y los vídeos de intro.
- **JUGAR**: guarda `options.ini` y `game-dir.txt` y lanza `bin\launch.ps1`.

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
