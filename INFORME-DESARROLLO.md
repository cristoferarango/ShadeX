# ShadeX — Informe de desarrollo

Actualizado: 2026-12-14 (scratch touch + RGB565)

## Fase actual

**Fase 7 (fidelidad)**: RGB565 de probes GI instalado (`95f4874` + DXIL 13:27). Las capturas con azul neón en el borde del agua son de la partida `557f80f` (play.log 13:18, **antes** del DXIL). **Fase 1** validada (`extended=true`, 0 esperas de pipeline). **Fase 2**: soft faults de fills de scratch — corrección en `take_chunk` / scratch grande / `upload`.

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
| ETL ausente pese a hitches ≥250 ms | `xperf -on -buffering` + `-stop -d` buscaba `\kernel.etl` → `0x80070003` | Archivo circular `C:\Windows\Temp\shadex-kernel.etl` | ETL legibles |
| Azul neón en borde/reflejos de agua de noche | Packing 6-5-5: desfase de profundidad en bits bajos = azul en RGB565 | Writers/readers R5G6B5; profundidad en rojo (`95f4874`) | Capturas + HLSL; DXIL en `bin\shader-replace` 13:27 |
| Soft faults en "filling them" | Chunks scratch nuevos (4 MiB) first-touch página a página en el fill del frame (~1k faults/chunk; hitches con 12k–38k faults y 0 guards) | `touch_mapped_pages` al crear scratch/upload | play.log filling + faults; test `touch_mapped_pages_walks…` |

## Problemas pendientes

| Problema | Estado |
| --- | --- |
| Congelamientos residuales tras soft-fault de scratch | Validar con partida; ETL si siguen |
| Crecimiento de asked-keeps en partidas largas | Desalojo seguro aún no implementado |
| 30 FPS sostenidos (mediana ~23,5) | Abierto; pipelines ya no son la causa principal |
| Oscuridad / resto de GI | Fase 7, resto |
| Escenas 8 000+ draws ~21 fps | Fase 3–4 |

## Causas demostradas (detalle)

1. **EXTENDED_HOLD**: flag no se escribía si `paused == was`.
2. **ETL**: merge buffering fallaba sobre `\kernel.etl`.
3. **RGB565**: profundidad en campo bajo → azul; corregido a R5G6B5.
4. **Fills**: `STEP_US[1]` = CPU `copy_mapped` a scratch; card fills solo si vuelos escriben la fuente; chunks nuevos sin tocar = soft-fault storm en el present.

## Cambios de código

- `host.rs` — `touch_mapped_pages` en `take_chunk`, scratch >4 MiB, `HostList::upload`.
- `shaders/replace/{2dc364…,940c263…,34fb51…}.compute.hlsl` — RGB565.
- Pipelines: residencia + pins aprendidos (`557f80f` / `ed1c247`).
- ETL: `captura-circular.ps1`, `analizar-etl.ps1`.

## Commits relevantes

- `95f4874` — RGB565 probes GI.
- `557f80f` — prioridad pipelines.
- `ed1c247` — EXTENDED_HOLD.

## Binarios

| Archivo | Notas |
| --- | --- |
| `shadex.exe` | `D1E7F328…` (respaldo; no tocar) |
| `shadex.candidato-sin-b1.exe` | Tras build: RGB565 + touch scratch |

## Siguiente paso concreto

1. Instalar candidato con touch de scratch (sin tocar D1E7F328).
2. Si quedan freezes ≥250 ms, ETL → stack de Fill/scratch (ya nombrado).
3. Desalojo seguro asked-keeps (Fase 1 restante).
