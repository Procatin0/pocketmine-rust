# Legal y cumplimiento del EULA

Este repositorio **no distribuye datos del juego Java extraídos de Mojang**.

## Qué se sacó del repositorio

| Ruta | Origen | Estado |
| --- | --- | --- |
| `crates/bedrock-world/data/*.json` | `data/minecraft/worldgen/` del `server.jar` oficial | Sólo local; `.gitignore` lo excluye |
| `crates/java-protocol/resources/{registry,tags,tag_members}/*.json` | Volcados de registros/tags de Java Edition | Sólo local; `.gitignore` lo excluye |
| `.vanilla_cache/server-*.jar` | Descarga oficial de Mojang | Sólo local; `.gitignore` lo excluye |

El código Rust ya **no embebe** esos JSON con `include_str!`: los lee en tiempo de ejecución desde la ruta local. Un binario compilado sin esos archivos no contiene datos de Mojang.

El historial de `main` también fue reescrito para eliminar esos blobs de todos los commits. Además se borraron las ramas locales y las referencias (`refs/original`, `refs/t3`) que todavía apuntaban a árboles con datos, se expiraron los reflogs y se ejecutó `git gc --prune=now`. Hoy `git rev-list --objects --all` sólo lista los dos `README.md` de esas carpetas.

Eso limpia el repositorio local y las ramas, pero **no** borra los objetos viejos que GitHub todavía sirve por SHA (ver la sección de purga). Si el repositorio tuvo forks o cachés, esas copias también son independientes.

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

## Purga pendiente en GitHub

El `force-push` limpió `main`, pero GitHub sigue sirviendo commits viejos por su SHA desde vistas cacheadas aunque ya no estén en ninguna rama. Verificado el 29/11/2026: los raw de estos commits todavía responden 200 con JSON de Mojang.

| Commit viejo | Contenido | Raw |
| --- | --- | --- |
| `b80d8952db341028fcfe7e83e545445f48efb9fb` | `crates/bedrock-world/data/noise_settings_overworld.json` | 200 |
| `6eb1060140c3a75ef7eedb9d5cc720e5a7e0799d` | `crates/java-protocol/resources/registry/777.json` | 200 |

Eso no se arregla con otro `push`: hay que pedirle a GitHub Support que purgue las vistas cacheadas y las referencias de pull requests.

- Portal: <https://support.github.com/contact>
- Asunto sugerido: `Purge unreachable commits containing Mojang server.jar data`
- Incluir: URL del repositorio, que se reescribió el historial, y que los blobs son datos del `server.jar` de Mojang (no credenciales).

Mientras el ticket no esté resuelto, el repositorio no debe considerarse completamente libre de esos blobs en el remoto. No hay forks (0 al momento de la limpieza), así que no hay copias de terceros que coordinar.

Minecraft es una marca de Mojang Studios / Microsoft. Este proyecto no está afiliado ni respaldado por Mojang.
