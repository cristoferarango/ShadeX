# Cuarentena ShadeX — no se compilan

Archivos fuera de `shaders/replace/` hasta validar imagen y estabilidad.

## Siguen aquí

| Grupo | Riesgo |
| --- | --- |
| Foliage pixel + `prop_foliage_gbuffer.hlsli` | Pareja de mesh en `shaders/disabled/` (vértices rotos en plantas). |
| Terrain pixel `43fc2af1…` | Pareja de mesh terrain deshabilitado. |
| Ped mesh + `ped_mesh_common.hlsli` | Mesh nuevo; falta validar counts. |
| Deferred `43e24028…` / hair `2d0cace6…` | Alto impacto visual; validar antes. |

`build.rs` solo compila `shaders/replace/`.

## Ya reactivados (host zero-GS)

Vertex tiled-light + DoF y pixel DoF (`1d7b…`, `25eb…`, `23f7…`, `72c7…`, `e732…`, `456f…`, `tiled_light_rect.hlsli`) están de nuevo en `replace/` con `RectMode::ExpandTriangles` y expansión 3→6 en draw/indirect.
