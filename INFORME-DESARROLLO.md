# ShadeX — Informe de desarrollo

Actualizado: 2026-12-14 (557f80fa25d1)

## Fase actual

**Fase 1** avanzada: residencia + `EXTENDED_HOLD` + prioridad aprendida (espera/frecuencia). **Fase 2** con captura ETL operativa; causa de page-fault storms pendiente de traza de partida.

Fases 3–8 aún no abiertas.

## Restricciones vigentes

- Respaldo funcional `D1E7F328` intacto (`shadex.exe` / `shadex.B-funcional-d1e7f328.exe`).
- `b1` no reincorporado.
- Sin recortes de calidad ni dibujos descartados a propósito.
- Sin tocar paginador / DirectStorage / presupuestos sin función nombrada en una traza.

## Problemas resueltos (demostrados)

| Problema | Causa | Corrección | Evidencia |
| --- | --- | --- | --- |
| Imagen destruida en `8a8f9f3` | `V::Const(0)` no es el offset cero | `at_element` en `lower.rs` (`40d3d49`) | 0 rechazos typed en partida `40d3d49` |
| Más lag que el funcional en `40d3d49` | `EXTENDED_HOLD` nunca se escribía si la pausa no cambiaba | Escribir el flag en cada muestra (`ed1c247`) | Test `drawn_residency_is_decided_before_any_object_exists` |
| ETL ausente pese a hitches ≥250 ms | `xperf -on -buffering` + `-stop -d` buscaba `\kernel.etl` → `0x80070003` y descartaba el logger | Archivo circular `C:\Windows\Temp\shadex-kernel.etl` + fusión a Temp sin espacios | `congelamiento-112055-1.etl` 233 832 448 bytes, legible con stacks |

## Problemas pendientes

| Problema | Estado |
| --- | --- |
| Congelamientos ~1 s con 625 565 / 542 033 page faults | Sin ETL de esa partida; causa de código aún no nombrada |
| Validación en juego de `557f80fa25d1` | Instalado; no jugado todavía |
| Crecimiento de asked-keeps durante partidas largas | Desalojo seguro aún no implementado |
| Oscuridad / reflejos / GI | Fase 7, sin empezar |
| Escenas 8 000+ draws ~21 fps | Fase 3–4, tras estabilizar pipelines + memoria |

## Causas demostradas (detalle)

1. **EXTENDED_HOLD**: nacía en `false`; `apply_drawn_commit_guard` salía antes de almacenarlo cuando `paused == was`. En este PC el headroom no bajaba de 4 GiB, así que el flag nunca se ponía y `resident_graphics` quedó en 2 051 de 5 489.
2. **ETL**: el merge de `xperf -stop -d` fallaba con ruta no encontrada sobre el nombre interno `\kernel.etl` del modo buffering; el logger ya estaba parado.

## Cambios de código (esta sesión / en árbol candidato)

- `crates/shadex-gpu/src/pipeline/make.rs` — helpers de residencia + test; pins aprendidos; `note_drawn_wait` en esperas largas.
- `crates/shadex-gpu/src/pipeline/created.rs` — `priority_pins_from`, `learned_priority_pins`, `WAITS_FILE`.
- `Larp/bin/captura-circular.ps1` — circular ETL, límite 8 dumps/sesión, cooldown 45 s, poda a 12 archivos.
- `Larp/bin/captura-flags.txt` — stackwalk soft faults.
- `Larp/bin/analizar-etl.ps1` — resumen hardfault / pagefault / stacks.

## Commits relevantes (candidato)

- `557f80fa25d1` — prioridad por espera/frecuencia; pruebas de residencia; informe (instalado).
- `ed1c24717663` — margen extendido anotado aunque la pausa no cambie.
- `40d3d4991598` — typed element.
- `8a8f9f337a01` / `f4a4a02` / `c00bcd9` — cadena previa.

## Binarios

| Archivo | SHA256 / commit |
| --- | --- |
| `shadex.exe` | `D1E7F328…` (respaldo) |
| `shadex.candidato-sin-b1.exe` | `E0FD01E5…` / `557f80fa25d1` (instalado; no jugado) |

## Pruebas

- `drawn_residency_is_decided_before_any_object_exists` — OK.
- `priority_pins_rank_waits_then_frequency_without_inventing_keys` — OK.
- Captura controlada sin juego — ETL existe y es legible; límites 8 dumps / cooldown 45 s / poda 12.
- `-Comprobar` del candidato nuevo — OK.
- Equivalencia gráfica / FPS — sin partida todavía.

## Métricas (última partida jugada: `40d3d49`, no `ed1c247`)

- Mediana ~24,4 fps / 41,0 ms (funcional D1E7F328 ~26,3 / 38,0).
- `extended=false`, `resident_graphics=2051`, history 5489.
- Hitches pipeline hasta ~1,5 s; fallos de página de memoria con pipeline≈0 siguen abiertos.

## Siguiente paso concreto

1. Completar tests + commit de prioridad aprendida.
2. Compilar e instalar candidato solo tras tests verdes (sin tocar D1E7F328).
3. Partida breve con captura ETL; analizar con `analizar-etl.ps1`.
4. Nombrar hilo/función de los fallos de página y corregir ese código.
