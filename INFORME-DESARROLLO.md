# ShadeX — Informe de desarrollo

Actualizado: 2026-12-14 (`49ef925` / `8441ee0` / `ad54e4a`)

## Fase actual (plan maestro)

| Fase | Estado |
| --- | --- |
| 1 Pipelines | Validada provisionalmente (5498 residentes, 0 esperas PSO, 0 drops). **No tocar gestor.** Desalojo seguro pendiente. |
| 2 Memoria / freezes | Touch scratch + re-touch al sacar del spare (`ad54e4a`). Hitches recientes: Fill + soft faults + VRAM sobre muro. Reserva adaptativa (`b966d4f`). |
| 3 GPU / shaders | Gap **9.2 ms** es tiempo de GPU (mediana 42.5 ms vs cap 33.3). **sendprep** instalado (default `report`). |
| 4 CPU | Prepare/translation ocultos tras GPU llena; `sendprep` mide ADVANCE_US en report. |
| 5 RAM/VRAM | Uso mediano ~10348/10805 MB; holgura min 65. `reserve()` → 256 MB si `used > target` (`b966d4f`). |
| 6 Fidelidad | Packing GI **6-5-5 ISA** (`ba87c1b`). Azules orilla: **no** era RGB565; causa = solape parcial UAV RGBA32F ↔ RT R11G11B10 en alias pool. Fix vodka #322/#443 portado (`8441ee0`). |
| 7 Vodka / larp-amd | Portado: RT compact (`8213f58`), shoreline alias (`8441ee0`), sendprep. GPU detile pendiente. |
| 8 Ultra Realism | Solo investigación; sin integración. |

## Restricciones vigentes

- `D1E7F328` + carpeta `shader-replace-original-pre-rgb565` como respaldo gráfico.
- Sin b1, sin drop de dibujos, sin recortes de calidad.
- Sin pager/DS/presupuesto sin función nombrada.

## Commits recientes

- `49ef925` — suelta heaps de streaming vacíos si VRAM > objetivo (tight).
- `ad54e4a` — re-touch scratch al sacar del spare + contadores.
- `b966d4f` — reserva VRAM 256 MB si uso > objetivo.
- `8441ee0` — alias pool: no solape parcial shoreline RGBA32F/R11G11B10 + límite bytes comunes.
- `b6d7b6e` — `sendprep` + `execute_late_group` (default report).
- `8213f58` — compactabilidad RT NVIDIA.
- `ba87c1b` — packing 6-5-5 ISA (revert de `95f4874` RGB565).

## Binarios

| Archivo | Notas |
| --- | --- |
| `shadex.exe` / `shadex.B-funcional-d1e7f328.exe` | Respaldo D1E7F328 |
| `shadex.candidato-sin-b1.exe` | shoreline alias + reserve adaptativa + re-touch spare |
| `series-x-pc.cmd` | Juego normal (sin CARD_TIMES) |
| `series-x-pc-cardtimes.cmd` | Solo profiling de pases (no para FPS) |

## Evidencia FPS (play.log 557f80f)

- Mediana ~23.5 fps / 42.5 ms; exceso 9.2 ms sobre 33.3 ms cap.
- GPU wait mediana ~18.4 ms en frames 100% busy; idle detrás del submit 0.0 ms.
- Funcional play-B heavy: ~38.8 ms (sigue ~5.5 ms sobre cap).
- play-B fases: lighting 9.39, post 5.30, g-buffer opaque 4.40, shadows ~3+2+1, water 2.88.

## Siguiente paso concreto

1. Jugar de noche en orilla: confirmar que el azul neón desapareció con `8441ee0`.
2. En hitch.log: Fill/faults deben bajar vs sesión 15:xx; si Fill sigue alto, seguir soft faults fuera de scratch.
3. `SHADEX_CARD_TIMES=1` candidato vs play-B.
4. sendprep: si ADVANCE_US ayuda → `SHADEX_SEND_AS_PREPARED=1`.
