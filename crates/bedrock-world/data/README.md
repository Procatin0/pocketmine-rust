# Datos de Generación de Mundo Vanilla

Esta carpeta **NO** contiene archivos propietarios de Minecraft en el repositorio Git para cumplir con el EULA y los derechos de autor de Mojang / Microsoft.

## Descarga y Preparación Local

Para obtener y compilar los datos oficiales de generación de mundo en su máquina local:

```bash
cargo run --bin fetch-vanilla-data
```

Esta herramienta oficial del proyecto:
1. Consulta la API pública de versiones de Mojang (`piston-meta.mojang.com`).
2. Descarga el `server.jar` oficial de Minecraft para la versión seleccionada (1.21.4).
3. Verifica el checksum SHA-1 oficial de Mojang.
4. Extrae los archivos de `worldgen` a `.vanilla_data/` localmente.
5. Genera el código Rust nativo optimizado para el motor de generación sin redistribuir propiedad intelectual en Git.
