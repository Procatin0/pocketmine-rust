# Recursos locales del puente Java

Esta carpeta **no** contiene datos de Minecraft en el repositorio. Los
`registry/<protocolo>.json`, `tags/<protocolo>.json` y
`tag_members/<protocolo>.json` se generan a partir de un `server.jar` de
Mojang y el EULA prohíbe redistribuirlos.

## Cómo obtenerlos en tu máquina

Copiá las tablas de tu instalación local de JavaBridge:

```powershell
New-Item -ItemType Directory -Force crates/java-protocol/resources | Out-Null
Copy-Item plugins/JavaBridge/resources/registry     crates/java-protocol/resources/registry     -Recurse -Force
Copy-Item plugins/JavaBridge/resources/tags         crates/java-protocol/resources/tags         -Recurse -Force
Copy-Item plugins/JavaBridge/resources/tag_members  crates/java-protocol/resources/tag_members  -Recurse -Force
```

También podés apuntar el servidor a otra ruta con:

```powershell
$env:POCKETMINE_JAVA_RESOURCES = "C:\ruta\a\JavaBridge\resources"
```

Sin estos archivos el servidor Bedrock arranca normalmente; sólo los clientes
Java fallan al iniciar sesión con un error que indica qué archivo falta.

## Por qué no se versionan

Los archivos son una extracción de datos del juego Java. Aunque son datos
funcionales (IDs y tags), Mojang los distribuye dentro de `server.jar` y su
EULA no permite redistribuir el juego ni sus archivos modificados. Mantenerlos
en Git los distribuiría a cualquiera que clone el repositorio.
