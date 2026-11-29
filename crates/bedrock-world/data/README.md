# Datos de Generación de Mundo Vanilla

Esta carpeta **NO** contiene archivos propietarios de Minecraft en el repositorio Git para cumplir con el EULA y los derechos de autor de Mojang / Microsoft. Los archivos `.json` se leen en tiempo de ejecución desde esta ruta local; no se embeben en el binario.

## Descarga y Preparación Local

Para obtener los datos oficiales de generación de mundo en tu máquina:

```bash
python tools/fetch_vanilla_data.py
```

La herramienta:
1. Consulta la API pública de versiones de Mojang (`piston-meta.mojang.com`).
2. Descarga el `server.jar` oficial de Minecraft para la versión seleccionada (por defecto 26.3).
3. Verifica el checksum SHA-1 oficial de Mojang.
4. Extrae los archivos de `data/minecraft/worldgen/` a esta carpeta.
5. No versiona ni redistribuye nada: `.vanilla_cache/` y esta carpeta están en `.gitignore`.

Para usar otra ruta:

```powershell
$env:POCKETMINE_WORLDGEN_DATA = "C:\ruta\a\worldgen"
```

Si faltan los archivos, el generador Java falla con un mensaje que indica ejecutar el extractor. El resto del servidor Bedrock no depende de ellos.
