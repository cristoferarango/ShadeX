# ShadeX

Descripción pública: `DESCRIPTION.txt`.

Código fuente Series X PC: shaders afinados, host zero-GS (iluminación tiled + DoF), f16 / host-float / TLAS rápido, mouse estable. Un solo perfil de juego (`series-x-pc`).

## Integrado

| Pieza | Estado |
| --- | --- |
| `LARP_F16_NATIVE` | Activo |
| `LARP_RT_FAST_TRACE` (TLAS) | Activo |
| `LARP_HOST_FLOAT` | Activo |
| MeshAllocPlan (counts diferidos) | Activo |
| `v_interp_p2_f16` high-half + clamp/omod | Activo |
| Mouse Alt+Tab recapture | Activo |
| Right-stick teclado unbound (arranque / hotwire solo mouse) | Activo |
| `LARP_CPU_SAMPLE` | Disponible |
| Rectángulos zero-GS (tiled light + DoF) | Host + `shaders/replace/` |
| Compute ligeros (GI, nubes, masks…) | `shaders/replace/` |
| Foliage / ped / deferred / hair / terrain agresivo | `quarantine/` o `disabled/` — no activos |

## Estabilidad / gama baja / sin pérdida de imagen

1. No activar `shaders/disabled/` (plantas).
2. No sacar de quarantine foliage / terrain / ped / deferred / hair sin validar en juego.
3. Compute y zero-GS activos bajan coste GPU sin romper G-buffer.
4. Si algo se ve mal: `LARP_SHADER_REPLACE=0`.

## Perfil Series X PC

```
LARP_HOST_FLOAT=1
LARP_RESOLUTION=3309x1353
LARP_F16_NATIVE=1
LARP_RT_FAST_TRACE=1
```

Copia: `tools/shadex-series-x.env`.

## Flujo

1. Cambios → **ShadeX** (`shadex/main`).
2. Compilar release → instalar `larp.exe` y `shader-replace` en el paquete de juego.
3. Jugar solo con **`series-x-pc.cmd`**.
