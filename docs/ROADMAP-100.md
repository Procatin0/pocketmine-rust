# Roadmap hacia un servidor 100 %

> Auditoría basada en el árbol actual (protocolo Bedrock 2225 / Minecraft 1.26.60,
> referencia PocketMine-MP 5.51.2-dev en `target/axolotl-pm`).
> Los números son mediciones del repositorio, no estimaciones de marketing.

## 0. Qué significa «100 %»

Hay que separar cuatro objetivos, porque se alcanzan en momentos distintos:

1. **100 % PocketMine/axolotl API**: las 1 540 clases ya están, pero faltan métodos
   y eventos. Es el objetivo más cercano y el que más plugins desbloquea.
2. **100 % jugabilidad vanilla**: dimensiones, estructuras, IA, aldeanos, jefes,
   vehículos, encantamientos, redstone completo. Es un proyecto de meses, no de
   un sprint.
3. **100 % producción**: autenticación real, rate limits, observabilidad, backups,
   CI y compatibilidad de formatos. Sin esto no se puede exponer a Internet.
4. **100 % Java cross-play**: hoy solo hay dos franjas de protocolo y dependen de
   datos externos de Mojang.

**Aviso de realismo:** la paridad 1:1 con BDS no es alcanzable solo con código:
las behavior packs, tablas de loot y datos de worldgen de Mojang son ARR y no se
pueden redistribuir. El objetivo correcto es *mecánicas completas y verificables*,
no copiar sus archivos. Este documento asume ese objetivo.

### Estado de partida (positivo)

- `cargo test -p server-core --lib`: **492 tests pasando**.
- **1 540/1 540** clases FQCN de PocketMine declaradas.
- **833** tipos de bloque y **834** entradas en `data/item_ids.txt`.
- **63** módulos de paquetes Bedrock; **25** handlers entrantes.
- PvP, muerte, drops, respawn, skins, emotes, pick de bloque/entidad y efectos
  básicos ya funcionan.

## 1. Tabla de prioridades

| Nivel | Significado | Cuándo |
|---|---|---|
| **P0** | Seguridad, pérdida de datos o función anunciada que no existe | Antes de abrir el puerto |
| **P1** | Bloquea decenas de features o rompe compatibilidad PM | Primer bloque de trabajo |
| **P2** | Jugabilidad vanilla que falta | Después de P1 |
| **P3** | Calidad, escala, versiones y documentación | Continuo |

## 2. P0 — antes de exponer el servidor

### [ ] P0-1. Verificar la identidad Xbox y el JWT

**Problema:** `crates/server-core/src/identity.rs` parsea el JWT sin comprobar la
firma; el nombre, XUID y UUID son datos declarativos del cliente. `xbox_auth` solo
se registra en el arranque y no se aplica. Un cliente puede entrar con el nombre y
XUID de otro.

**Trabajo:**
- Verificar la cadena de firma con las claves públicas de Xbox/Mojang.
- Validar `xid`, `xuid`, `identity`, `displayName`, `titleId` y expiración.
- Atar la sesión al XUID verificado; rechazar si `xbox-auth: true` y no hay firma.
- Respetar `verify-xuid` (hoy parseado y sin uso).
- Tests con tokens válidos, caducados, de otro `titleId` y firmados por otra clave.

**Hecho cuando:** un cliente modificado no puede suplantar nombre/XUID y el login
falla cerrado si la verificación no está disponible.

### [ ] P0-2. Eliminar la escritura de tokens y PII

**Problema:** `identity.rs` escribe el payload del login y el JWT en
`C:\Users\matic\AppData\Local\Temp\opencode\clientdata_payload.json` y
`clientdata_jwt.txt`, y registra payloads en logs. Es una fuga de credenciales y
de datos personales.

**Trabajo:**
- Borrar las escrituras y los `info!` con claims.
- Auditar todo el repo por `clientdata`, `jwt`, `token`, `authorization`.
- Añadir un test o lint que falle si vuelve una ruta de depuración fija.

**Hecho cuando:** el servidor no escribe tokens fuera de memoria y los logs no
contienen PII.

### [ ] P0-3. RakNet online real o retirar la promesa

**Problema:** `crates/raklib-rs` solo tiene `offline.rs`; `main.rs` solo atiende
`RakNetEvent::Offline` y crea la sesión. No hay ACK/NACK, ordenación, frame sets,
fragmentación ni transporte de gameplay. El README anuncia RakNet/cross-play.

**Trabajo (una de dos):**
- Implementar el transporte online completo: handshake, ACK/NACK, reliable ordered,
  split/compound packets, ventanas, timeouts y cifrado si aplica.
- O declarar RakNet como **ping/offline solamente**, quitarlo de los transportes
  de juego y documentarlo con claridad.

**Hecho cuando:** un cliente Bedrock real completa login y juego por RakNet, o el
README deja de afirmar que lo soporta.

### [ ] P0-4. Límites de sesión y rate limiting

**Problema:** `SessionManager::create_session()` inserta una sesión sin tope y el
handshake offline puede crear muchas. No hay presupuesto de paquetes por sesión ni
límite de conexiones por IP.

**Trabajo:**
- Tope global y por IP de sesiones concurrentes.
- Presupuesto de paquetes/bytes por segundo; desconectar al abusar.
- Tamaño máximo de paquete y de `LoginPacket` antes de asignar buffers.
- Limpieza de sesiones que nunca completan login.

**Hecho cuando:** un script de handshakes/packets no agota memoria ni CPU.

### [ ] P0-5. Purga legal de datos de Mojang

**Problema:** `LEGAL.md` reconoce que dos SHAs antiguos aún sirven contenido de
Mojang:

- `b80d8952db341028fcfe7e83e545445f48efb9fb` → `crates/bedrock-world/data/noise_settings_overworld.json`
- `6eb1060140c3a75ef7eedb9d5cc720e5a7e0799d` → `crates/java-protocol/resources/registry/777.json`

Borrar el archivo en `HEAD` no elimina el blob del historial. Hay que pedir a
GitHub Support la purga de esos objetos o borrar/recrear el repositorio.

**Además:** auditar `data/bds-capture/`, `data/block_properties_table.json`,
`data/item_ids.txt` y las tablas de recetas para confirmar su origen y licencia.

**Hecho cuando:** los SHAs antiguos devuelven 404 y los datos derivados de BDS
están regenerados o sustituidos por fuentes permitidas.

### [ ] P0-6. Guardado atómico y errores visibles

**Problema:** `save_player_data()` usa `std::fs::write` directo y `save_all()`
ignora el resultado por jugador (`let _ =`). Un crash a mitad de escritura puede
dejar el `.json` truncado y el operador no se entera.

**Trabajo:**
- Escribir a `.tmp`, `fsync` y `rename` atómico.
- Propagar errores a `/save` y al log; no silenciar.
- Copia `.bak` de la versión anterior.
- Test de escritura interrumpida.

**Hecho cuando:** un fallo de disco se reporta y el jugador conserva la última
copia válida.

## 3. P1 — fundamentos que desbloquean el resto

### [ ] P1-1. NBT tipado para ítems, tiles y entidades

**Problema:** `ItemStack.nbt` es `Vec<u8>` opaco y no se interpreta. Sin NBT no
hay encantamientos, nombres, lore, libros, mapas, banners, shulkers ni tiles.

**Trabajo:**
- Lector/escritor NBT (tags compuestos, listas, arrays, long).
- Vistas tipadas: `display`, `ench`, `Damage`, `RepairCost`, `Book`, `Map`,
  `BlockEntityTag`, `Items`, `Fireworks`.
- Preservar bytes desconocidos al reenviar un ítem.
- Tests de ida y vuelta con NBT anidado y negativo.

**Desbloquea:** P1-2, P1-3, P2-7 y la mayor parte de la API de ítems.

### [ ] P1-2. Block entities / tiles reales

**Problema:** el servidor modela inventarios de contenedores, pero no tiles con
NBT. `World::getTileAt()` devuelve `null` y las 39 clases `block\tile\*` de PHP no
se materializan. `0x38 BlockActorData` no tiene handler.

**Trabajo:**
- Registro de tile por posición: tipo, NBT, dirty flag, persistencia y envío al
  cliente al cargar el chunk.
- Handler `0x38` con validación de distancia y propiedad.
- API `World::getTileAt()`, `getTilesAt()`, `addTile()`, `removeTile()`.
- Tiles iniciales: cartel, banner, cofre, horno, shulker, jukebox, note block,
  beacon, spawner, lectern, ender chest.

**Hecho cuando:** colocar un cartel, escribir texto, salir y volver lo conserva, y
un plugin puede leerlo como `Sign`.

### [ ] P1-3. Carteles, libros y lecterns

**Problema:** faltan `0x38 BlockActorData`, `0x61 BookEdit` y `0x7D LecternUpdate`;
sin tiles/NBT no hay dónde guardar el texto. Los ítems libro no se pueden editar y
el lectern no abre ni pasa páginas.

**Trabajo:**
- Cartel: validar 4 líneas, longitud, color, glow y edición permitida.
- Libro y pluma: `BookEdit` (replace/sign), copia, título y autor.
- Lectern: colocar libro, abrir, página actual y señales de redstone.
- Eventos `PlayerBlockPickEvent`/`PlayerEditBookEvent` si aplica.

**Hecho cuando:** un cartel y un libro sobreviven a relog y a reinicio, y el
lectern muestra la página correcta a todos.

### [ ] P1-4. Registro de ítems data-driven

**Problema:** `ITEM_REGISTRY` solo contiene los ítems con id numérico clásico y
`data/item_ids.txt` tiene 834 entradas. Los ítems modernos/data-driven no se
pueden dar, craftear ni colocar con `/give` aunque el bloque exista (por ejemplo
`blast_furnace`, `smoker`, `carved_pumpkin`, `deepslate_redstone_ore`).

**Trabajo:**
- Resolver bloque→ítem con `data/block_id_to_item_id_map.json` y el registro de
  runtime ids de Bedrock 1.26.60.
- Completar el catálogo con todos los ítems de la versión, incluidos data-driven.
- Soportar componentes/`ItemStack` con NBT y estados de bloque.
- Un test que recorra el catálogo y falle si un bloque colocable no tiene ítem.

**Hecho cuando:** `/give minecraft:blast_furnace` funciona, el creativo lo muestra
y romper un bloque lo devuelve con el id correcto.

### [ ] P1-5. Encantamientos y yunques completos

**Problema:** `/enchant` es un no-op (solo `debug!` y mensaje). No hay mesa de
encantar, combinación de libros, renombrado ni reparación con lingotes. El yunque
solo repara el mismo ítem por durabilidad.

**Trabajo:**
- Tabla de encantamientos por ítem, nivel máximo, incompatibilidades y costo.
- Aplicar `ench` al combate/minería/armadura (Sharpness, Protection, Efficiency,
  Unbreaking, Fortune, Silk Touch, Mending, Power, Infinity...).
- Mesa de encantar con lapislázuli, niveles y semilla.
- Yunque: renombrar, combinar libros, reparar con material, costo y penalización.
- `/enchant` real y evento de cambio de ítem.

**Hecho cuando:** encantar una espada cambia el daño real y un libro se combina en
el yunque conservando NBT.

### [ ] P1-6. Contenedores que faltan

**Problema:** hay cofre/barrel/shulker/ender chest, dispensador, dropper, hopper,
brewing y horno, pero:
- el cofre doble no se empareja (27 slots por bloque, sin 54);
- el ender chest se guarda **por bloque**, no por jugador;
- el hopper no transfiere ítems;
- la brewing stand no tickea recetas;
- el shulker no guarda su contenido en el ítem al romperse;
- enchanting table, grindstone, loom, cartography, smithing, stonecutter, beacon,
  cauldron y composter no tienen UI.

**Trabajo:**
- Emparejamiento de cofres y ventana de 54 slots.
- Ender chest por jugador (persistente, no por posición).
- Tick de hopper (5 slots, cooldown 8, dirección) y de brewing (400 ticks).
- `BlockEntityTag` de shulker con `Items`.
- UIs de estaciones con sus recetas.

**Hecho cuando:** un hopper mueve ítems a un cofre, una brew termina en pociones y
el ender chest de dos jugadores es distinto.

### [ ] P1-7. Motor de luz

**Problema:** no hay propagación de luz. `random_tick.rs` lo documenta: la luz de
cielo se deriva de la columna y la luz de bloque no existe; una antorcha no ilumina
una cueva y las cosechas no crecen con antorcha. `World::getFullLight()` no puede
devolver luz de bloque real.

**Trabajo:**
- Arrays de skylight/blocklight por sección y cola de propagación.
- Actualización al colocar/romper bloques y al cargar chunks.
- Envío de `LevelChunk` con light data coherente.
- `getBlockLightAt()`, `getSkyLightAt()` y `getFullLight()` reales.
- Reglas de spawn/mobs y crecimiento que usen esa luz.

**Hecho cuando:** una antorcha ilumina y un cultivo bajo techo no crece.

### [ ] P1-8. Chunk loaders y ticking areas

**Problema:** el random tick solo cubre el área de simulación alrededor de cada
jugador (`SIMULATION_DISTANCE = 4`). No hay API para que un plugin cargue/mantenga
un chunk ni para forzar ticking sin jugadores.

**Trabajo:**
- `World::loadChunk()`, `unloadChunk()`, `isChunkLoaded()`, `getLoadedChunks()`.
- `loadChunk(x, z, true)` / `unloadChunk(..., true)` con save.
- Forceload persistente y límite por plugin.
- Tick de chunks sin jugadores para granjas/redstone.

**Hecho cuando:** un plugin mantiene una granja funcionando con el jugador lejos.

### [ ] P1-9. Dimensiones y estructuras

**Problema:** solo Overworld. No hay Nether, End, portales, fortalezas, aldeas,
minas, templos ni ciudades; `generator/structures.rs` solo calcula posiciones,
no genera bloques. La paridad de biomas medida es 82-96 % y el MAE de altura en
tierra es 5.7-12.2 bloques; no hay validación bloque a bloque.

**Trabajo:**
- Dimensiones Nether/End con `StartGame`/`ChangeDimension` y generadores propios.
- Portales y viaje entre dimensiones.
- Estructuras como bloques: aldea, fuerte, mina, templo, ciudad antigua, etc.
- Validación contra capturas BDS: bioma, altura, bloques, cuevas y estructuras.
- Datos de worldgen con licencia clara; no extraerlos de `server.jar`.

**Hecho cuando:** se puede entrar al Nether, volver y encontrar una aldea generada.

### [ ] P1-10. Formato de mundo y datos de jugador

**Problema:** el almacenamiento es un formato propio `pmregion`
(`region/r.<rx>.<rz>.pmr`, `PMCK` v1, zlib + JSON). No abre LevelDB de BDS/PM ni
produce un mundo que esas implementaciones puedan leer. El jugador se guarda en
JSON v2 (27 campos), no en `.dat` NBT de PM, y no incluye stats, advancements,
recipe book ni ender chest.

**Trabajo:**
- Import/export LevelDB (BDS y PM) usando el lector que ya existe en `bds-probe`.
- `level.dat` y `players/<name>.dat` NBT compatibles.
- Tiles/contenedores dentro del chunk NBT, no en un blob JSON aparte.
- Migración y backup antes de escribir.
- Tests de ida/vuelta con un mundo real.

**Hecho cuando:** un mundo de BDS se abre, se juega y se vuelve a exportar sin
perder tiles ni inventarios.

### [ ] P1-11. Eventos de plugin que faltan

**Problema:** hay **152 eventos declarados y solo 32 despachados**; 120 listeners
nunca se ejecutan. Entre los que más rompen plugins:
`PlayerPreLoginEvent`, `PlayerLoginEvent`, `PlayerKickEvent`,
`PlayerGameModeChangeEvent`, `PlayerItemUseEvent`, `PlayerItemConsumeEvent`,
`PlayerBlockPickEvent`, `PlayerEntityPickEvent`, `PlayerEmoteEvent`,
`PlayerChangeSkinEvent`, `PlayerToggleSprint/Sneak/FlightEvent`,
`InventoryTransactionEvent`, `BlockGrowEvent`, `LeavesDecayEvent`,
`BlockBurnEvent`, `EntityItemPickupEvent`, `PlayerBedEnter/LeaveEvent`.

**Trabajo:**
- Emitir en el punto real del código, no en un stub.
- Respetar `Cancellable` y prioridades; probar cancelación.
- Añadir un test por evento crítico (cancelado = efecto revertido).
- Documentar en `EVENT_TRIGGERS.md` solo lo que de verdad se emite.

**Hecho cuando:** un plugin puede cancelar login, uso de ítem, pick y transacción
y el servidor obedece.

### [ ] P1-12. Cobertura de métodos de la API PM

**Problema:** las clases están, pero faltan **775 de 5 642 métodos públicos**.
Peor en `Entity`+`Living` (31/143), `Player`+`IPlayer` (53/145) y `World` (98/139);
`Block` e `Item` están completos (67/67 y 59/59).

**Trabajo:**
- Priorizar `Player`, `Living`, `Entity`, `World`, `Inventory`, `Item`.
- Implementar getters/setters que ya tienen dato en Rust (vida, comida, XP,
  gamemode, efectos, inventario, posición, mundo).
- Devolver `null`/excepción documentada donde aún no hay modelo, en vez de stubs
  silenciosos.
- Generar un reporte de cobertura por release y evitar que baje.

**Hecho cuando:** los métodos usados por los 20 plugins más comunes existen y
tienen efecto observable.

### [ ] P1-13. Handlers entrantes que faltan

**Problema:** hay 25 handlers. Faltan familias que rompen UI o comandos:
`ClientCacheStatus` (0x81), `SubChunkRequest` (0x8D), `CommandBlockUpdate`,
`StructureBlockUpdate`, `NpcRequest`, `SetDefaultGameType`, `SettingsCommand`,
`ClientStartItemCooldown`, `NetworkStackLatency`, `BookEdit` y `LecternUpdate`.

**Trabajo:**
- Implementar cada uno con validación de permisos/distancia.
- Para los que sean no-op, responder con el paquete correcto (latency, cache).
- Un test de dispatch que verifique que ningún id conocido cae al `_ =>`.

**Hecho cuando:** el cliente no se queda esperando respuesta en caché, subchunks,
latencia ni comandos.

### [ ] P1-14. Resource packs de verdad

**Problema:** la respuesta de resource packs está vacía; no se leen
`resource_packs/`, no hay manifiesto, stack, cifrado ni aceptación forzada.

**Trabajo:**
- Escanear `resource_packs/`, validar `manifest.json` y UUID/versión.
- Construir `ResourcePackStack` y `ResourcePackDataInfo` con chunks.
- `force_resources`, claves de cifrado y descarga por chunk.
- Rechazo si el cliente no acepta el pack obligatorio.

**Hecho cuando:** un pack local se descarga, se aplica y un pack forzado bloquea
la entrada sin él.

### [ ] P1-15. CI y pruebas de integración

**Problema:** no hay `.github/workflows`; los 492 tests unitarios no cubren login,
dos clientes, reinicio ni compatibilidad de mundo.

**Trabajo:**
- CI: `cargo fmt --check` (sin reformatear `session.rs` entero), `clippy -D warnings`,
  `cargo test`, build release en Windows y Linux.
- E2E con dos clientes: login, movimiento, PvP, muerte, respawn, relog.
- Test de reinicio: guardar, matar, arrancar, verificar inventario/mundo.
- Fuzz de decodificación de paquetes y NBT.

**Hecho cuando:** un PR no se puede mergear con tests rojos y el E2E corre en CI.

## 4. P2 — jugabilidad vanilla que falta

### [ ] P2-1. IA de mobs hostiles

**Problema:** todos los mobs usan el paseo pasivo de `Entity::mob_tick`; no hay
objetivos, ataque, huida, pathfinding ni percepción. Un zombi no persigue, un
esqueleto no dispara y un creeper no explota.

**Trabajo:**
- Pathfinding A* sobre la rejilla y evitación de agua/cactus/daño.
- Target selection, melee, ranged, línea de visión y cooldowns.
- Creeper fuse/explosion, enderman teleport, spider climbing, zombie burning,
  skeleton arrows, blaze fireballs, witch potions.
- Despawn por distancia, spawn natural y mob caps.
- Equipamiento, drops raros y loot tables.

**Hecho cuando:** una noche con mobs hostiles es peligrosa y los mobs rodean
obstáculos.

### [ ] P2-2. IA pasiva, cría y monturas

**Problema:** `docs/mob-ai-bedrock.md` lista lo que falta: pánico/huida,
tentación por comida, cría y crecimiento, pastoreo, consumo de cultivos, despawneo
por distancia y monturas.

**Trabajo:**
- Huida al recibir daño y mirada ociosa.
- Seguir al jugador con el alimento correcto.
- Cría, escala de bebé, herencia de variante y seguimiento de la madre.
- Oveja come hierba, gallina pone huevos, conejo come zanahorias.
- Cerdo/caballo montables, silla, control y almacenamiento de llama.

**Hecho cuando:** dos vacas alimentadas crían y la cría sigue a la madre.

### [ ] P2-3. Jefes, aldeas y comercio

**Problema:** `wither` y `ender_dragon` existen como tipos, pero no tienen
comportamiento de jefe. No hay aldeanos que comercien, raids, hierro de golem ni
avances de aldea.

**Trabajo:**
- Wither: fases, proyectiles, invocación, barra de jefe y drops.
- Dragón: cristales, fases, portal del End y huevo.
- Aldeano: profesiones, trades, reposición, niveles y reputación.
- Raids, campanas, camas y golems.

**Hecho cuando:** se puede derrotar al dragón y comerciar con un aldeano.

### [ ] P2-4. Vehículos y entidades decorativas

**Problema:** no hay botes, minecarts, vías, item frames, cuadros, anzuelos de
pesca ni nudos de correa; el armor stand existe solo de forma básica.

**Trabajo:**
- Botes y minecarts con física, pasajeros y inventario.
- Vías, impulso, curvas y detectores.
- Item frames, cuadros, armaduras en soporte y poses.
- Caña de pescar con minijuego y loot.
- Correas y transporte de animales.

**Hecho cuando:** se puede montar un bote, un minecart y colgar un cuadro.

### [ ] P2-5. Estaciones de supervivencia

**Problema:** mesa de encantar, grindstone, loom, cartography, smithing,
stonecutter, beacon, conduit, cauldron, composter y campfire no tienen UI o
comportamiento; `crafting.rs` y `session.rs` las tratan como no-op.

**Trabajo:**
- UIs y recetas propias de cada estación.
- Beacon: pirámide, efectos y rayo.
- Conduit: activación, efectos y ataque a ahogados.
- Cauldron: agua, lava, polvo de concreto y tintes.
- Composter: niveles y hueso.
- Campfire: cocina, humo y daño.

**Hecho cuando:** cada estación del inventario creativo abre y hace su función.

### [ ] P2-6. Efectos de estado completos

**Problema:** solo regeneración, veneno, wither y daño instantáneo tienen pulso.
Velocidad, lentitud, fuerza, resistencia, breath, fire resistance, levitation,
slow falling, absorption, hunger, saturation, darkness y bad omen no cambian el
juego (algunos solo atributos parciales).

**Trabajo:**
- Aplicar cada efecto en movimiento, daño, caída, respiración, hambre y visión.
- Absorción con corazones extra y su retirada.
- Leche, muerte y relog limpian efectos correctamente.
- Iconos/partículas y `MobEffectPacket` para mobs, no solo jugadores.

**Hecho cuando:** una poción de resistencia reduce daño real y la de respiración
acuática evita ahogarse.

### [ ] P2-7. Redstone completo

**Problema:** `redstone.rs` documenta lo que no modela: burnout de antorchas,
lectura de contenedores por comparador, observers, rails, target blocks, sculk
sensors, quasi-connectivity y animación de pistón.

**Trabajo:**
- Burnout, comparator de inventario/cake/cauldron.
- Observer, rails, target, sculk, daylight detector.
- Quasi-connectivity y orden de actualización.
- `moving_block` para animación de pistones.
- Noteblock/jukebox y sonidos.

**Hecho cuando:** un circuito clásico de observer/pistón/comparador se comporta
como en Bedrock.

### [ ] P2-8. Mecánicas de mundo que faltan

**Problema:** no hay propagación de fuego, hielo/nieve, hidratación de farmland,
pisotear cultivos, bone meal, variantes de árboles, coral/kelp, oxidación de
cobre, amatista, dripstone, sculk spread ni rayos.

**Trabajo:**
- Fuego: ignite, spread, burn, extinción y daño.
- Nieve/hielo y temperatura.
- Farmland hydration y trample.
- Bone meal y crecimiento de plantas.
- Oxidación de cobre, amatista, dripstone y sculk.
- Tormenta con rayos y daño.

**Hecho cuando:** un rayo enciende un bosque y el fuego se propaga y se apaga.

### [ ] P2-9. Ítems y equipamiento avanzado

**Problema:** escudo, ballesta, tótem, elytra, flechas con efecto, mapas, libros,
fireworks con NBT, armaduras completas y encantamientos no tienen comportamiento.

**Trabajo:**
- Escudo bloqueando y desgaste.
- Ballesta, multishot, fireworks.
- Tótem de inmortalidad.
- Elytra y cohetes.
- Flechas con efecto, mapas, libros, brújula/reloj.
- Equipamiento visible de mobs y jugadores.

**Hecho cuando:** un escudo bloquea un ataque y un tótem salva de la muerte.

### [ ] P2-10. Camas, portales y progresión

**Problema:** no hay dormir, spawn point de cama, respawn anchor, portales de
Nether/End, raids, avances, estadísticas ni recipe book.

**Trabajo:**
- Dormir, noche, tormenta y spawn seguro.
- Respawn anchor y carga.
- Portales y dimensiones.
- Stats/advancements/recipe book y persistencia.

**Hecho cuando:** dormir cambia la noche y el respawn ocurre en la cama.

## 5. P3 — producción, escala y documentación

### [ ] P3-1. Rendimiento y concurrencia

**Problema:** el puente PHP tiene un solo worker IPC que bloquea a todos los
plugins; el snapshot Java es O(P²); `poll_bytes` usa un mutex global de sesiones;
`/status` sigue siendo un stub de un solo mundo con `loadedChunks: 0` y
`tickingChunks: 0`.

**Trabajo:**
- Pool de workers PHP con colas por plugin y timeout.
- Java snapshot incremental, no O(P²).
- Reducir el lock global en el camino caliente.
- `/status` real: mundos, chunks cargados/tick, entidades, TPS y tiempo de tick.
- Load test de 100/500 bots y perfilado p99.

**Hecho cuando:** 100 jugadores mantienen 20 TPS y `/status` dice la verdad.

### [ ] P3-2. Observabilidad

**Problema:** `/timings` es un no-op explícito (`command.rs:2981`) y no hay
histograma de tick, contadores de paquetes descartados ni métricas por mundo.

**Trabajo:**
- Timings reales y `/profiler` conectado al mismo muestreo.
- Histograma de tick, cola de chunks, GC y memoria.
- Contador de paquetes descartados/desconocidos por id.
- Logs estructurados y endpoint de métricas (Prometheus o similar).

**Hecho cuando:** un pico de lag se explica con `/timings` sin reiniciar.

### [ ] P3-3. Backups y operación

**Problema:** no hay backup automático, rotación, restauración probada ni
`/save`, `/saveoff`, `/saveon`; faltan `/banip`, `/pardonip` y `/vanilla`.

**Trabajo:**
- Snapshot consistente de mundo + jugadores, rotación y restore.
- Comandos de guardado y baneo por IP.
- Healthcheck, reinicio limpio y actualización sin corrupción.

**Hecho cuando:** se puede restaurar un backup y seguir jugando.

### [ ] P3-4. Java cross-play

**Problema:** solo hay dos franjas (340 y 769-777), y el worldgen/login dependen
de datos externos de Mojang. No hay 1.13-1.21.3 ni validación de combate,
inventario o luz entre ediciones.

**Trabajo:**
- Definir franjas soportadas y descargar/generar datos en el setup, no en el repo.
- Traducir chunk light, entidades, inventario y animaciones.
- Tests de dos clientes (Bedrock + Java) en la misma zona.

**Hecho cuando:** un cliente Java y uno Bedrock ven el mismo mundo y se atacan.

### [ ] P3-5. Versiones Bedrock y compatibilidad

**Problema:** el servidor está fijado a protocolo 2225/1.26.60; un cliente distinto
no entra. No hay matriz de versiones ni negociación.

**Trabajo:**
- Decidir si se soporta una sola versión (simple) o varias (multi-protocolo).
- Si es una sola, rechazar con mensaje claro y documentar la versión.
- Si son varias, capa de traducción y tests por versión.

**Hecho cuando:** la versión soportada está escrita y el cliente incorrecto
recibe un error útil, no un timeout.

### [ ] P3-6. Endurecimiento y anticheat

**Problema:** hay validación de alcance de ataque, pero no de velocidad,
fly, fast-break, reach de bloque, packets duplicados ni movimiento imposible.

**Trabajo:**
- Validar velocidad, vuelo, colocación y ruptura por distancia/tiempo.
- Limitar packets por tick y acciones por segundo.
- Sanciones configurables y logs de anticheat.

**Hecho cuando:** un cliente con speed/fly no puede moverse ni minar más rápido.

### [ ] P3-7. Documentación honesta

**Problema:** el README afirma 100 % de compatibilidad de plugins y RakNet; ambas
cosas exceden lo implementado. Eso genera expectativas falsas y bugs reportados
como regresiones.

**Trabajo:**
- Actualizar README con matriz real: API, eventos, red, mundos, Java.
- Enlazar este roadmap y `docs/plugin-compatibility.md`.
- Marcar cada función como estable, parcial o no soportada.

**Hecho cuando:** un usuario puede saber qué funciona antes de instalar.

## 6. Orden recomendado

### Fase 0 — cerrar la puerta (P0)

1. Auth/JWT y limpieza de tokens.
2. Rate limiting y tope de sesiones.
3. RakNet real o retirarlo.
4. Guardado atómico.
5. Purga legal.

**Salida:** servidor que no filtra credenciales, no se cae con un script y no
miente sobre su transporte.

### Fase 1 — cimientos (P1)

1. NBT + tiles + carteles/libros/lecterns.
2. Registro de ítems data-driven + encantamientos.
3. Contenedores (hopper, brewing, cofre doble, ender chest).
4. Luz y chunk loaders.
5. Eventos y métodos de API prioritarios.
6. Formato LevelDB/NBT.
7. CI/E2E.

**Salida:** un plugin medio y una partida survival básica funcionan sin stubs.

### Fase 2 — mundo y combate (P2)

1. IA hostil y pathfinding.
2. Nether/End y estructuras.
3. Jefes, aldeas y comercio.
4. Estaciones y efectos completos.
5. Redstone y mecánicas de mundo.
6. Vehículos y equipamiento.

**Salida:** una partida vanilla recognizable de principio a fin.

### Fase 3 — producción (P3)

1. Rendimiento y observabilidad.
2. Backups y operación.
3. Java y versiones.
4. Anticheat y documentación.

**Salida:** se puede operar un servidor público sin sorpresas.

## 7. Criterio de «terminado»

Un ítem solo se marca cuando cumple las cuatro condiciones:

- **Funciona en cliente real**, no solo en un test unitario.
- **Sobrevive a relog y reinicio** (persistencia).
- **Se puede cancelar/configurar** por plugin o permiso cuando aplica.
- **Tiene test de regresión** y una línea en la documentación de compatibilidad.

## 8. Lo que no conviene prometer

- Paridad 1:1 con BDS en RNG, behavior packs y loot tables: datos ARR de Mojang.
- Todos los clientes Bedrock y Java a la vez: multiplica el coste de test.
- «100 % de plugins» sin ejecutar los plugins reales en CI.
- RakNet si solo existe el handshake offline.

## 9. Referencias internas

- `docs/plugin-compatibility.md`: 775 métodos y 32/152 eventos.
- `docs/bds-biome-parity.md`: 82-96 % de bioma, MAE 5.7-12.2.
- `docs/mob-ai-bedrock.md`: lista exacta de IA pasiva faltante.
- `crates/server-core/src/random_tick.rs`: límites de luz y random tick.
- `crates/server-core/src/redstone.rs`: límites de redstone.
- `crates/server-core/src/identity.rs`: login sin verificación.
- `LEGAL.md`: SHAs pendientes de purga.

