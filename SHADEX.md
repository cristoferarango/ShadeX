# ShadeX

Descripción pública: `DESCRIPTION.txt`.

Código fuente Series X PC: mesh oficial + opts VODKA (shaders, host zero-GS, f16 / host-float / TLAS rápido, mouse estable). Un solo perfil de juego (`series-x-pc`).

## Integrado (fuente)

| Pieza | Estado |
| --- | --- |
| `SHADEX_F16_NATIVE` | Activo (default on; no forzar `=1` en env) |
| `SHADEX_RT_FAST_TRACE` (TLAS) | Activo |
| `SHADEX_HOST_FLOAT` | Activo |
| `SHADEX_FG_MIDFRAME` | Activo (default on; pacing FG 2x estable) |
| Mips emergency trim ≤24 MiB/frame | Activo (`mips.rs`) |
| Prompts stick izq. + `left_stick_drag` → icono ratón | Activo |
| MeshAllocPlan (counts diferidos) | Activo |
| `v_interp_p2_f16` high-half + clamp/omod | Activo |
| Mouse Alt+Tab recapture | Activo |
| Right-stick teclado unbound (hotwire solo mouse) | Activo |
| Rectángulos zero-GS (tiled light + DoF) | Host + `shaders/replace/` |
| Compute ligeros (GI, nubes, masks…) | `shaders/replace/` |
| Foliage / ped / deferred / hair / terrain agresivo | `quarantine/` o `disabled/` — no activos |

## Objetivo de juego

- **Mínimo estable ~30 FPS** (lo que promete el perfil en GPU tipo 5070): el código evita tirones/caídas, **no** bloquea el cap.
- **Default del paquete = 30** en `options.ini`; si la GPU da más → `40` o `60` en `options.ini` / F10.
- Con FG **2x** la pantalla se ve ~2× el cap (30→~60, 60→~120).
- **Salida 4K (3840×2160)** con **DLSS Quality** (render interno → escala a 4K).

## Perfil Series X PC (4K + escala)

Ver `tools/shadex-series-x.env`. Resumen:

```
SHADEX_RESOLUTION=3840x2160
SHADEX_HOST_FLOAT=1
SHADEX_RT_FAST_TRACE=1
SHADEX_FG_MIDFRAME=1
# cap: options.ini (default 30; 40/60 libres)
```

## Flujo

1. Cambios → **ShadeX** (este repo / `shadex/main`).
2. Compilar: `_build-shadex.cmd` o `cargo build --release -p shadex`.
3. Desplegar: `tools\deploy-play.ps1` → `shadex.exe` + sync shaders al paquete de juego.
4. Jugar solo con **`series-x-pc.cmd`**.
