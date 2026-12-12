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
| `SHADEX_ALIAS_SHARE` / `SHARE_UNDER` 13 GiB | Activo (4K en 8–12 GB) |
| `UPSCALER_ROOM` 512 MiB + FG eWarnOutOfVRAM | Activo (Vodka 8 GB) |
| `SHADEX_PACK_COPIES` | Activo en perfil Series X |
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
- **Objetivo: 4K ~30 FPS estable en 8 GB VRAM** (también 12 GB con margen): ahorro en heaps/share/FG room (Vodka/Larp), **sin** pedir más VRAM.
- Look prioritario: **luz / reflejos / GI / agua high**; texturas 1 down + volumetrics medium solo como margen de streaming.

## Perfil Series X PC (4K / 8–12 GB)

Ver `tools/shadex-series-x.env`. Resumen:

```
SHADEX_RESOLUTION=3840x2160
SHADEX_ALIAS_SHARE=1
SHADEX_PACK_COPIES=1
SHADEX_RESIDENCY_ALIAS_POOL=1
SHADEX_HOST_FLOAT=1
SHADEX_RT_FAST_TRACE=1
SHADEX_FG_MIDFRAME=1
SHADEX_KEPT_MIPS_MB=96
# cap 30 + stream_budget 2500 en options.ini
```

## Flujo

1. Cambios → **ShadeX** (este repo / `shadex/main`).
2. Compilar: `_build-shadex.cmd` o `cargo build --release -p shadex`.
3. Desplegar: `tools\deploy-play.ps1` → `shadex.exe` + sync shaders al paquete de juego.
4. Jugar solo con **`series-x-pc.cmd`**.
