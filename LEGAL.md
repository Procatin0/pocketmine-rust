# Legal y cumplimiento del EULA

Este repositorio **no distribuye datos del juego Java extraídos de Mojang**.

## Qué se sacó del repositorio

| Ruta | Origen | Estado |
| --- | --- | --- |
| `crates/bedrock-world/data/*.json` | `data/minecraft/worldgen/` del `server.jar` oficial | Sólo local; `.gitignore` lo excluye |
| `crates/java-protocol/resources/{registry,tags,tag_members}/*.json` | Volcados de registros/tags de Java Edition | Sólo local; `.gitignore` lo excluye |
| `.vanilla_cache/server-*.jar` | Descarga oficial de Mojang | Sólo local; `.gitignore` lo excluye |

El código Rust ya **no embebe** esos JSON con `include_str!`: los lee en tiempo de ejecución desde la ruta local. Un binario compilado sin esos archivos no contiene datos de Mojang.

El historial de `main` también fue reescrito para eliminar esos blobs de todos los commits. Los hashes viejos dejan de existir en el remoto; si el repositorio tuvo forks o cachés de GitHub, esas copias son independientes y hay que purgarlas aparte.

## Cómo preparar los datos en tu máquina

Los datos siguen siendo necesarios para el generador Java y para clientes Java, pero los aporta cada usuario desde su propia copia oficial:

```bash
# 1. Worldgen Java: descarga el server.jar oficial, verifica SHA-1 y extrae
python tools/fetch_vanilla_data.py

# 2. Registros/tags del puente Java: copiálos de tu JavaBridge local
#    (plugins/JavaBridge/resources) a crates/java-protocol/resources/
```

En PowerShell:

```powershell
python tools/fetch_vanilla_data.py
Copy-Item plugins/JavaBridge/resources/registry    crates/java-protocol/resources/registry    -Recurse -Force
Copy-Item plugins/JavaBridge/resources/tags        crates/java-protocol/resources/tags        -Recurse -Force
Copy-Item plugins/JavaBridge/resources/tag_members crates/java-protocol/resources/tag_members -Recurse -Force
```

También podés usar rutas externas:

```powershell
$env:POCKETMINE_WORLDGEN_DATA  = "C:\datos\worldgen"
$env:POCKETMINE_JAVA_RESOURCES = "C:\datos\javabridge-resources"
```

Sin esos datos el servidor Bedrock arranca; sólo fallan el generador Java y el login de clientes Java, con un mensaje que indica qué archivo falta.

## Por qué

La [EULA de Minecraft](https://www.minecraft.net/en-us/eula) permite descargar y usar el juego, pero no redistribuir el juego ni sus archivos modificados. Los JSON de `worldgen`, registros y tags son datos extraídos de `server.jar`; publicarlos en GitHub los distribuye a terceros. El `data/` de Bedrock que sí queda versionado es el conjunto de datos de PocketMine-MP/BDS (blocks states, recetas, capturas), no una extracción del `server.jar` de Java.

Minecraft es una marca de Mojang Studios / Microsoft. Este proyecto no está afiliado ni respaldado por Mojang.
