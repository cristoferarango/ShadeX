# ShadeX — Informe de desarrollo

Actualizado: 2026-12-14 (`8213f58` / `ba87c1b` / `1f1c95d`)

## Fase actual (plan maestro)

| Fase | Estado |
| --- | --- |
| 1 Pipelines | Validada provisionalmente (5498 residentes, 0 esperas PSO, 0 drops). **No tocar gestor.** Desalojo seguro pendiente. |
| 2 Memoria / freezes | Touch scratch (`1f1c95d`) instalado; **no** se declara solución total. ETL sin símbolos útiles aún; PDB junto al exe. Criterios de verificación del touch pendientes de partida. |
| 3 GPU / shaders | Gap **9.2 ms** es tiempo de GPU (mediana 42.5 ms vs cap 33.3). Sin `CARD_TIMES` en candidato. play-B: lighting ~9.4, post ~5.3, gbuffer ~4.4. Script `series-x-pc-cardtimes.cmd` listo. |
| 4 CPU | Prepare/translation ocultos tras GPU llena; no es el gap de 9.2 ms mientras la cola esté al 100%. |
| 5 RAM/VRAM | VRAM ~10345/10805 MB en partida; desglose adaptativo pendiente. |
| 6 Fidelidad | **`95f4874` era WRONG** vs ISA. Restaurado packing **6-5-5** (`ba87c1b`). Respaldo DXIL: `bin\shader-replace-original-pre-rgb565\` (WRONG-rgb565 + ISA-6-5-5 + HLSL pre). Azules de agua: causa abierta (no el packing R5G6B5). |
| 7 Vodka / larp-amd | Portado: compactabilidad RT (`8213f58`). Candidatos: sendprep (split submit), GPU detile. No importar GI vodka (sigue 6-5-5 depth-low = consola). |
| 8 Ultra Realism | Solo investigación; sin integración. |

## Restricciones vigentes

- `D1E7F328` + carpeta `shader-replace-original-pre-rgb565` como respaldo gráfico.
- Sin b1, sin drop de dibujos, sin recortes de calidad.
- Sin pager/DS/presupuesto sin función nombrada.

## Commits recientes

- `8213f58` — compactabilidad RT tras update in-place (NVIDIA strip + preserve).
- `ba87c1b` — restaura packing 6-5-5 probes al ISA.
- `1f1c95d` — touch de páginas en scratch nuevo.
- `95f4874` — **revertido en semántica** por `ba87c1b` (no coincidía con productor ISA).

## Binarios

| Archivo | Notas |
| --- | --- |
| `shadex.exe` / `shadex.B-funcional-d1e7f328.exe` | Respaldo D1E7F328 |
| `shadex.candidato-sin-b1.exe` | `A29A191C…` + PDB; ISA DXIL + RT compact + scratch touch |
| `series-x-pc.cmd` | Juego normal (sin CARD_TIMES) |
| `series-x-pc-cardtimes.cmd` | Solo profiling de pases (no para FPS) |

## Evidencia FPS (play.log 557f80f)

- Mediana ~23.5 fps / 42.5 ms; exceso 9.2 ms sobre 33.3 ms cap.
- GPU wait mediana ~18.4 ms en frames 100% busy; idle detrás del submit 0.0 ms.
- Funcional play-B heavy: ~38.8 ms (sigue ~5.5 ms sobre cap).
- play-B fases: lighting 9.39, post 5.30, g-buffer opaque 4.40, shadows ~3+2+1, water 2.88.

## Siguiente paso concreto

1. Captura `SHADEX_CARD_TIMES=1` en candidato (script cardtimes) vs play-B → nombrar pase que creció.
2. Portar `sendprep`: requiere `execute_late_group` + `submit(..., unique, submitted)` como vodka; `host/` ya es módulo. Default con kill-switch.
3. Simbolizar ETL con el **PDB del mismo exe** que grabó el ETL (partida `557f80f` / `E0FD01E5`); el PDB actual (`A29A191C`) no sirve para esos stacks.
4. Verificar touch `1f1c95d` con contadores de faults / ALIVE scratch (no asumir).
5. Azules nocturnos: tras ISA restore, buscar vista B5G6R5 / bloom / otro shader (no reabrir packing).
