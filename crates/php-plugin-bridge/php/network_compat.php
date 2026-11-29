<?php

declare(strict_types=1);

/**
 * Red: interfaces, transportes y query.
 *
 * Port de PocketMine-MP 5 (src/network/*, src/network/query/*,
 * src/network/upnp/*) al bridge PHP de pocketmine-rust. Se replican FQCN,
 * jerarquía, constantes y firmas públicas; la lógica es PHP puro.
 *
 * Degradaciones honestas (no hay host call o la pieza vive en Rust):
 * - \PrefixedLogger no existe en el runtime: los logs salen por el \Logger
 *   del servidor, sin prefijo de módulo.
 * - NetworkInterfaceRegisterEvent / NetworkInterfaceUnregisterEvent no están
 *   portados: Network los emite solo si existen (class_exists) y sigue.
 * - Server::getQueryInformation() devuelve array y no QueryInfo: QueryHandler
 *   construye su propio QueryInfo desde Server.
 * - Server::getPocketMineVersion() e YmlServerProperties no existen: el
 *   "server_engine" se compone con Server::getName() y la versión queda vacía.
 * - Utils::stringifyKeys()/Utils::assumeNotFalse() no existen: se sustituyen
 *   por bucles y comprobaciones explícitas equivalentes.
 * - NetworkSession, PacketBroadcaster, EntityEventBroadcaster y TypeConverter
 *   pertenecen al scope mcpe: aquí solo son tipos de firma.
 *
 * Requiere ext-pmmp-encoding (QueryHandler/QueryInfo) y ext-sockets (query y
 * UPnP): ambas están cargadas en el runtime del bridge.
 */

namespace pocketmine\network {

    use pocketmine\event\server\NetworkInterfaceRegisterEvent;
    use pocketmine\event\server\NetworkInterfaceUnregisterEvent;
    use pocketmine\lang\Translatable;
    use pocketmine\network\mcpe\convert\TypeConverter;
    use pocketmine\network\mcpe\EntityEventBroadcaster;
    use pocketmine\network\mcpe\NetworkSession;
    use pocketmine\network\mcpe\PacketBroadcaster;

    /**
     * PM `pocketmine\network\NetworkInterface`: capa de transporte que mueve
     * paquetes entre el servidor y los clientes.
     */
    interface NetworkInterface{

        /**
         * Acciones necesarias para arrancar la interfaz después de registrarla.
         * @throws NetworkInterfaceStartException
         */
        public function start() : void;

        public function setName(string $name) : void;

        /**
         * Se llama en cada tick para procesar los eventos de la interfaz.
         */
        public function tick() : void;

        /**
         * Apaga la interfaz de forma ordenada.
         */
        public function shutdown() : void;
    }

    /**
     * PM `pocketmine\network\AdvancedNetworkInterface`: interfaces con
     * capacidades extra (bloquear direcciones y procesar paquetes crudos).
     */
    interface AdvancedNetworkInterface extends NetworkInterface{

        /**
         * Evita que se procesen paquetes de la IP indicada durante el timeout.
         *
         * @param int $timeout Segundos
         */
        public function blockAddress(string $address, int $timeout = 300) : void;

        /**
         * Desbloquea una direccion previamente bloqueada.
         */
        public function unblockAddress(string $address) : void;

        public function setNetwork(Network $network) : void;

        /**
         * Envia un payload crudo a la interfaz, saltandose las sesiones.
         */
        public function sendRawPacket(string $address, int $port, string $payload) : void;

        /**
         * Añade un filtro regex de paquetes crudos a esta interfaz. Se usa para
         * validar los paquetes antes de reenviarlos al hilo principal.
         */
        public function addRawPacketFilter(string $regex) : void;
    }

    /**
     * PM `pocketmine\network\Transport`: transporte de red (RakNet, NetherNet)
     * que produce las interfaces de conexión de jugadores.
     */
    interface Transport{

        /**
         * Crea y devuelve las interfaces de red de este transporte.
         *
         * Los broadcasters deben pasarse a cada NetworkSession creada para que
         * los paquetes se difundan por todos los transportes.
         *
         * @return NetworkInterface[]
         * @throws NetworkInterfaceStartException
         */
        public function createInterfaces(
            PacketBroadcaster $packetBroadcaster,
            EntityEventBroadcaster $entityEventBroadcaster,
            TypeConverter $typeConverter
        ) : array;
    }

    /**
     * PM `pocketmine\network\RawPacketHandler`: maneja paquetes crudos que
     * llegan por una AdvancedNetworkInterface (p. ej. el protocolo Query).
     */
    interface RawPacketHandler{

        /**
         * Devuelve un patron compatible con preg_match() para filtrar paquetes.
         * Solo los paquetes que casen con el patron se entregan al handler.
         */
        public function getPattern() : string;

        /**
         * @throws PacketHandlingException
         */
        public function handle(AdvancedNetworkInterface $interface, string $address, int $port, string $packet) : bool;
    }

    /**
     * PM `pocketmine\network\TransportIdentityKey`: clave de identidad que
     * establece la capa de transporte para una conexión, independiente del
     * paquete de login.
     */
    interface TransportIdentityKey{

        /**
         * Devuelve los bytes de identidad en la forma que use el transporte
         * (NetherNet usa el digest SHA-256 de la clave pública del cliente), o
         * null si el cliente no presenta identidad.
         */
        public function getKey() : ?string;

        /**
         * Verifica que la clave pública del login pertenece al cliente asociado
         * a esta clave.
         *
         * @param string $clientPublicKey Clave pública DER de la cadena de login
         *
         * @throws TransportIdentityException si la clave no pertenece al cliente
         */
        public function verify(string $clientPublicKey) : void;
    }

    /**
     * PM `pocketmine\network\PacketHandlingException`: error al manejar un
     * paquete (mensaje con opciones invalidas, paquete corto, desconocido...).
     */
    class PacketHandlingException extends \RuntimeException{

        public static function wrap(\Throwable $previous, ?string $prefix = null) : self{
            return new self(($prefix !== null ? $prefix . ": " : "") . $previous->getMessage(), 0, $previous);
        }
    }

    /**
     * PM `pocketmine\network\FilterNoisyPacketException`: la lanzan los packet
     * handlers para pedir a la sesión que descarte paquetes repetidos.
     */
    final class FilterNoisyPacketException extends \RuntimeException{

    }

    /**
     * PM `pocketmine\network\NetworkInterfaceStartException`: la interfaz no
     * pudo arrancar (por ejemplo, no puede enlazar el puerto).
     */
    final class NetworkInterfaceStartException extends \RuntimeException{

    }

    /**
     * PM `pocketmine\network\TransportIdentityException`: la identidad del
     * transporte no se puede verificar contra el login del cliente. El mensaje
     * se muestra en el log del servidor como motivo de desconexion.
     */
    final class TransportIdentityException extends \RuntimeException{

    }

    /**
     * PM `pocketmine\network\BandwidthStatsTracker`: historial circular de
     * bytes para calcular medias de ancho de banda.
     */
    final class BandwidthStatsTracker{
        /** @var int[] */
        private array $history;
        private int $nextHistoryIndex = 0;
        private int $bytesSinceLastRotation = 0;
        private int $totalBytes = 0;

        /** @phpstan-param positive-int $historySize */
        public function __construct(int $historySize){
            $this->history = array_fill(0, $historySize, 0);
        }

        public function add(int $bytes) : void{
            $this->totalBytes += $bytes;
            $this->bytesSinceLastRotation += $bytes;
        }

        public function getTotalBytes() : int{ return $this->totalBytes; }

        /**
         * Vuelca a la historia los bytes acumulados desde la última rotación,
         * sobrescribiendo la entrada más antigua. Debe llamarse con el mismo
         * intervalo con el que se quieran medias (cada segundo = bytes/s).
         */
        public function rotateHistory() : void{
            $this->history[$this->nextHistoryIndex] = $this->bytesSinceLastRotation;
            $this->bytesSinceLastRotation = 0;
            $this->nextHistoryIndex = ($this->nextHistoryIndex + 1) % count($this->history);
        }

        /**
         * Devuelve la media de todos los valores del historial.
         */
        public function getAverageBytes() : float{
            return array_sum($this->history) / count($this->history);
        }

        public function resetHistory() : void{
            $this->history = array_fill(0, count($this->history), 0);
        }
    }

    /**
     * PM `pocketmine\network\BidirectionalBandwidthStatsTracker`: par de
     * contadores (envío y recepción) con la misma historia.
     */
    final class BidirectionalBandwidthStatsTracker{
        private BandwidthStatsTracker $send;
        private BandwidthStatsTracker $receive;

        /** @phpstan-param positive-int $historySize */
        public function __construct(int $historySize){
            $this->send = new BandwidthStatsTracker($historySize);
            $this->receive = new BandwidthStatsTracker($historySize);
        }

        public function getSend() : BandwidthStatsTracker{ return $this->send; }

        public function getReceive() : BandwidthStatsTracker{ return $this->receive; }

        public function add(int $sendBytes, int $recvBytes) : void{
            $this->send->add($sendBytes);
            $this->receive->add($recvBytes);
        }

        /** @see BandwidthStatsTracker::rotateHistory() */
        public function rotateAverageHistory() : void{
            $this->send->rotateHistory();
            $this->receive->rotateHistory();
        }

        /** @see BandwidthStatsTracker::resetHistory() */
        public function resetHistory() : void{
            $this->send->resetHistory();
            $this->receive->resetHistory();
        }
    }

    /**
     * PM `pocketmine\network\NetworkSessionManager`: registro de sesiones
     * conectadas y de las que aun no han enviado el login.
     *
     * Nota de degradación: `NetworkSession` pertenece al scope mcpe y hoy no
     * está portado; la clase existe como contrato y sus métodos delegan en el
     * objeto recibido, pero solo funciona si alguien declara NetworkSession.
     */
    class NetworkSessionManager{

        /**
         * @var NetworkSession[]
         * @phpstan-var array<int, NetworkSession>
         */
        private array $sessions = [];

        /**
         * @var NetworkSession[]
         * @phpstan-var array<int, NetworkSession>
         */
        private array $pendingLoginSessions = [];

        /**
         * Añade una sesión al gestor. Solo debe llamarse al crearla.
         */
        public function add(NetworkSession $session) : void{
            $idx = spl_object_id($session);
            $this->sessions[$idx] = $session;
            $this->pendingLoginSessions[$idx] = $session;
        }

        /**
         * Marca la sesión como que ya envío el login. A partir de aquí cuenta
         * para el total de jugadores.
         */
        public function markLoginReceived(NetworkSession $session) : void{
            $idx = spl_object_id($session);
            unset($this->pendingLoginSessions[$idx]);
        }

        /**
         * Quita la sesión indicada por desconexion. Solo debe llamarlo la propia
         * sesión al desconectarse.
         */
        public function remove(NetworkSession $session) : void{
            $idx = spl_object_id($session);
            unset($this->sessions[$idx]);
            unset($this->pendingLoginSessions[$idx]);
        }

        /**
         * Numero de sesiones conectadas conocidas, incluidas las que aun no han
         * enviado el login.
         */
        public function getSessionCount() : int{
            return count($this->sessions);
        }

        /**
         * Numero de sesiones conectadas que ya enviaron el login o que ya lo
         * completaron.
         */
        public function getValidSessionCount() : int{
            return count($this->sessions) - count($this->pendingLoginSessions);
        }

        /** @return NetworkSession[] */
        public function getSessions() : array{ return $this->sessions; }

        /**
         * Actualiza las sesiones que lo necesitan.
         */
        public function tick() : void{
            foreach($this->sessions as $k => $session){
                $session->tick();
                if(!$session->isConnected()){
                    unset($this->sessions[$k]);
                }
            }
        }

        /**
         * Termina todas las sesiones conectadas con el motivo indicado.
         *
         * @param Translatable|string      $reason                  Se muestra en el log del servidor; debería ser una línea corta
         * @param Translatable|string|null $disconnectScreenMessage Se muestra en la pantalla de desconexion (null usa el motivo)
         */
        public function close(Translatable|string $reason = "", Translatable|string|null $disconnectScreenMessage = null) : void{
            foreach($this->sessions as $session){
                $session->disconnect($reason, $disconnectScreenMessage);
            }
            $this->sessions = [];
        }
    }

    /**
     * PM `pocketmine\network\Network`: registro de interfaces, transportes,
     * bloqueo de IPs y despacho de paquetes crudos.
     */
    class Network{
        /** @var NetworkInterface[] */
        private array $interfaces = [];

        /** @var AdvancedNetworkInterface[] */
        private array $advancedInterfaces = [];

        /**
         * @var Transport[]
         * @phpstan-var array<string, Transport>
         */
        private array $transports = [];

        /**
         * @var Transport[]
         * @phpstan-var array<string, Transport>
         */
        private array $activeTransports = [];

        private bool $transportsStarted = false;

        /** @var RawPacketHandler[] */
        private array $rawPacketHandlers = [];

        /**
         * @var int[]
         * @phpstan-var array<string, int>
         */
        private array $bannedIps = [];

        private BidirectionalBandwidthStatsTracker $bandwidthTracker;
        /**
         * PM5 declara `private string $name;` sin valor inicial: hasta que se
         * llama a setName() leerlo sería un error de estado no inicializado.
         * Aquí se inicializa a cadena vacía para que getName() sea seguro.
         */
        private string $name = "";
        private NetworkSessionManager $sessionManager;

        public function __construct(
            private \Logger $logger
        ){
            $this->sessionManager = new NetworkSessionManager();
            $this->bandwidthTracker = new BidirectionalBandwidthStatsTracker(5);
        }

        public function getBandwidthTracker() : BidirectionalBandwidthStatsTracker{ return $this->bandwidthTracker; }

        /**
         * @return NetworkInterface[]
         */
        public function getInterfaces() : array{
            return $this->interfaces;
        }

        public function getSessionManager() : NetworkSessionManager{
            return $this->sessionManager;
        }

        public function getConnectionCount() : int{
            return $this->sessionManager->getSessionCount();
        }

        public function getValidConnectionCount() : int{
            return $this->sessionManager->getValidSessionCount();
        }

        public function tick() : void{
            foreach($this->interfaces as $interface){
                $interface->tick();
            }

            $this->sessionManager->tick();
        }

        /**
         * @deprecated Registra un {@link Transport} con
         * {@link Network::registerTransport()} para que se pueda activar desde
         * pocketmine.yml.
         *
         * @throws NetworkInterfaceStartException
         */
        public function registerInterface(NetworkInterface $interface) : bool{
            return $this->addInterface($interface);
        }

        /**
         * @throws NetworkInterfaceStartException
         */
        private function addInterface(NetworkInterface $interface) : bool{
            // PM5 emite NetworkInterfaceRegisterEvent. Ese evento no está portado,
            // así que solo se emite si el runtime lo declara (ver cabecera).
            if(class_exists(NetworkInterfaceRegisterEvent::class)){
                $ev = new NetworkInterfaceRegisterEvent($interface);
                $ev->call();
                if($ev->isCancelled()){
                    return false;
                }
            }
            $interface->start();
            $this->interfaces[$hash = spl_object_id($interface)] = $interface;
            if($interface instanceof AdvancedNetworkInterface){
                $this->advancedInterfaces[$hash] = $interface;
                $interface->setNetwork($this);
                foreach($this->bannedIps as $ip => $until){
                    $interface->blockAddress($ip);
                }
                foreach($this->rawPacketHandlers as $handler){
                    $interface->addRawPacketFilter($handler->getPattern());
                }
            }
            $interface->setName($this->name);
            return true;
        }

        /**
         * Registra un transporte con el nombre dado.
         *
         * @throws \InvalidArgumentException si ya hay un transporte con ese nombre
         */
        public function registerTransport(string $name, Transport $transport) : void{
            $name = strtolower(trim($name));
            if(isset($this->transports[$name])){
                throw new \InvalidArgumentException("Transport \"$name\" is already registered");
            }
            $this->transports[$name] = $transport;
        }

        /**
         * Devuelve el transporte registrado con ese nombre, o null si no hay.
         */
        public function getTransport(string $name) : ?Transport{
            return $this->transports[strtolower(trim($name))] ?? null;
        }

        /**
         * Devuelve todos los transportes registrados, activos o no, por nombre.
         *
         * @return Transport[]
         * @phpstan-return array<string, Transport>
         */
        public function getTransports() : array{
            return $this->transports;
        }

        /**
         * Marca un transporte registrado para arrancarlo con la red. Debe
         * llamarse antes de arrancar los transportes activos.
         *
         * @throws \InvalidArgumentException si no hay transporte con ese nombre
         * @throws \LogicException si los transportes activos ya se arrancaron
         */
        public function activateTransport(string $name) : void{
            $name = strtolower(trim($name));
            if(!isset($this->transports[$name])){
                throw new \InvalidArgumentException("Transport \"$name\" is not registered");
            }
            if($this->transportsStarted){
                throw new \LogicException("Transports have already been started");
            }
            $this->activeTransports[$name] = $this->transports[$name];
        }

        /**
         * @return Transport[]
         * @phpstan-return array<string, Transport>
         */
        public function getActiveTransports() : array{
            return $this->activeTransports;
        }

        /**
         * Arranca todos los transportes activos y registra sus interfaces.
         *
         * @throws NetworkInterfaceStartException si un transporte falla al arrancar
         * @throws \LogicException si los transportes activos ya se arrancaron
         *
         * @internal
         */
        public function startActiveTransports(
            PacketBroadcaster $packetBroadcaster,
            EntityEventBroadcaster $entityEventBroadcaster,
            TypeConverter $typeConverter
        ) : void{
            if($this->transportsStarted){
                throw new \LogicException("Transports have already been started");
            }
            $this->transportsStarted = true;

            foreach($this->activeTransports as $name => $transport){
                try{
                    foreach($transport->createInterfaces($packetBroadcaster, $entityEventBroadcaster, $typeConverter) as $interface){
                        $this->addInterface($interface);
                    }
                }catch(NetworkInterfaceStartException $e){
                    throw new NetworkInterfaceStartException("Failed to start transport \"$name\": " . $e->getMessage(), 0, $e);
                }
            }
        }

        /**
         * @throws \InvalidArgumentException
         */
        public function unregisterInterface(NetworkInterface $interface) : void{
            if(!isset($this->interfaces[$hash = spl_object_id($interface)])){
                throw new \InvalidArgumentException("Interface " . get_class($interface) . " is not registered on this network");
            }
            // Ver cabecera: NetworkInterfaceUnregisterEvent no está portado.
            if(class_exists(NetworkInterfaceUnregisterEvent::class)){
                (new NetworkInterfaceUnregisterEvent($interface))->call();
            }
            unset($this->interfaces[$hash], $this->advancedInterfaces[$hash]);
            $interface->shutdown();
        }

        /**
         * Fija el nombre del servidor que se muestra en el Query de cada interfaz.
         */
        public function setName(string $name) : void{
            $this->name = $name;
            foreach($this->interfaces as $interface){
                $interface->setName($this->name);
            }
        }

        public function getName() : string{
            return $this->name;
        }

        public function updateName() : void{
            foreach($this->interfaces as $interface){
                $interface->setName($this->name);
            }
        }

        public function sendPacket(string $address, int $port, string $payload) : void{
            foreach($this->advancedInterfaces as $interface){
                $interface->sendRawPacket($address, $port, $payload);
            }
        }

        /**
         * Bloquea una IP en la interfaz principal. Un timeout de -1 la bloquea
         * para siempre.
         */
        public function blockAddress(string $address, int $timeout = 300) : void{
            $this->bannedIps[$address] = $timeout > 0 ? time() + $timeout : PHP_INT_MAX;
            foreach($this->advancedInterfaces as $interface){
                $interface->blockAddress($address, $timeout);
            }
        }

        public function unblockAddress(string $address) : void{
            unset($this->bannedIps[$address]);
            foreach($this->advancedInterfaces as $interface){
                $interface->unblockAddress($address);
            }
        }

        /**
         * Registra un handler de paquetes crudos en la red.
         */
        public function registerRawPacketHandler(RawPacketHandler $handler) : void{
            $this->rawPacketHandlers[spl_object_id($handler)] = $handler;

            $regex = $handler->getPattern();
            foreach($this->advancedInterfaces as $interface){
                $interface->addRawPacketFilter($regex);
            }
        }

        /**
         * Da de baja un handler de paquetes crudos previamente registrado.
         */
        public function unregisterRawPacketHandler(RawPacketHandler $handler) : void{
            unset($this->rawPacketHandlers[spl_object_id($handler)]);
        }

        public function processRawPacket(AdvancedNetworkInterface $interface, string $address, int $port, string $packet) : void{
            if(isset($this->bannedIps[$address]) && time() < $this->bannedIps[$address]){
                $this->logger->debug("Dropped raw packet from banned address $address $port");
                return;
            }
            $handled = false;
            foreach($this->rawPacketHandlers as $handler){
                if(preg_match($handler->getPattern(), $packet) === 1){
                    try{
                        $handled = $handler->handle($interface, $address, $port, $packet);
                    }catch(PacketHandlingException $e){
                        $handled = true;
                        $this->logger->error("Bad raw packet from /$address:$port: " . $e->getMessage());
                        $this->blockAddress($address, 600);
                        break;
                    }
                }
            }
            if(!$handled){
                $this->logger->debug("Unhandled raw packet from /$address:$port: " . base64_encode($packet));
            }
        }
    }
}

namespace pocketmine\network\query {

    use pmmp\encoding\BE;
    use pmmp\encoding\Byte;
    use pmmp\encoding\ByteBufferReader;
    use pmmp\encoding\ByteBufferWriter;
    use pmmp\encoding\DataDecodeException;
    use pmmp\encoding\LE;
    use pocketmine\network\AdvancedNetworkInterface;
    use pocketmine\network\Network;
    use pocketmine\network\RawPacketHandler;
    use pocketmine\player\GameMode;
    use pocketmine\player\Player;
    use pocketmine\plugin\Plugin;
    use pocketmine\Server;

    /**
     * PM `pocketmine\network\query\QueryInfo`: datos que se publican por el
     * protocolo Query (UT3/GameSpot) en formato largo y corto.
     */
    final class QueryInfo{
        public const GAME_ID = "MINECRAFTPE";

        private string $serverName;
        private bool $listPlugins;
        /** @var Plugin[] */
        private array $plugins;
        /** @var string[] */
        private array $players;

        private string $gametype;
        private string $version;
        private string $server_engine;
        private string $map;
        private int $numPlayers;
        private int $maxPlayers;
        private string $whitelist;
        private int $port;
        private string $ip;

        /**
         * @var string[]
         * @phpstan-var array<string, string>
         */
        private array $extraData = [];

        private ?string $longQueryCache = null;
        private ?string $shortQueryCache = null;

        public function __construct(Server $server){
            $this->serverName = $server->getMotd();

            // PM5 lee `ServerConfigGroup::getPropertyBool(YmlServerProperties::SETTINGS_QUERY_PLUGINS)`.
            // El puente devuelve el Config de pocketmine.yml (sin getPropertyBool) y
            // YmlServerProperties no está portado: se conserva el default de PM (true).
            $this->listPlugins = true;
            $config = $server->getConfigGroup();
            if(is_object($config) && method_exists($config, "getPropertyBool")){
                $this->listPlugins = (bool) $config->getPropertyBool("settings.query-plugins", true);
            }

            $this->plugins = array_values($server->getPluginManager()->getPlugins());
            $this->players = array_map(fn(Player $p) => $p->getName(), $server->getOnlinePlayers());

            // PM5 compara con GameMode; el Server del puente devuelve int, así que
            // se aceptan ambas formas.
            $gamemode = $server->getGamemode();
            if($gamemode instanceof GameMode){
                $survival = $gamemode->equals(GameMode::SURVIVAL());
                $adventure = $gamemode->equals(GameMode::ADVENTURE());
            }elseif(class_exists(GameMode::class)){
                $survival = (int) $gamemode === GameMode::SURVIVAL;
                $adventure = (int) $gamemode === GameMode::ADVENTURE;
            }else{
                $survival = (int) $gamemode === 0;
                $adventure = (int) $gamemode === 2;
            }
            $this->gametype = ($survival || $adventure) ? "SMP" : "CMP";

            $this->version = $server->getVersion();
            // `Server::getPocketMineVersion()` no está portado: sin host call la
            // versión del motor queda vacía y "server_engine" es solo el nombre.
            $engineVersion = method_exists($server, "getPocketMineVersion") ? (string) $server->getPocketMineVersion() : "";
            $this->server_engine = rtrim($server->getName() . " " . $engineVersion);

            $world = $server->getWorldManager()->getDefaultWorld();
            $this->map = $world === null ? "unknown" : $world->getDisplayName();
            $this->numPlayers = count($this->players);
            $this->maxPlayers = $server->getMaxPlayers();
            $this->whitelist = $server->hasWhitelist() ? "on" : "off";
            $this->port = $server->getPort();
            $this->ip = $server->getIp();
        }

        private function destroyCache() : void{
            $this->longQueryCache = null;
            $this->shortQueryCache = null;
        }

        public function getServerName() : string{
            return $this->serverName;
        }

        public function setServerName(string $serverName) : void{
            $this->serverName = $serverName;
            $this->destroyCache();
        }

        public function canListPlugins() : bool{
            return $this->listPlugins;
        }

        public function setListPlugins(bool $value) : void{
            $this->listPlugins = $value;
            $this->destroyCache();
        }

        /**
         * @return Plugin[]
         */
        public function getPlugins() : array{
            return $this->plugins;
        }

        /**
         * PM5 valida con `Utils::validateArrayValueType()`, que no existe en el
         * puente: la comprobación se hace a mano con el mismo efecto.
         *
         * @param Plugin[] $plugins
         */
        public function setPlugins(array $plugins) : void{
            foreach($plugins as $plugin){
                if(!$plugin instanceof Plugin){
                    throw new \InvalidArgumentException("Array must contain only Plugin instances");
                }
            }
            $this->plugins = array_values($plugins);
            $this->destroyCache();
        }

        /**
         * @return string[]
         */
        public function getPlayerList() : array{
            return $this->players;
        }

        /**
         * @param string[] $players
         */
        public function setPlayerList(array $players) : void{
            foreach($players as $player){
                if(!is_string($player)){
                    throw new \InvalidArgumentException("Array must contain only strings");
                }
            }
            $this->players = array_values($players);
            $this->destroyCache();
        }

        public function getPlayerCount() : int{
            return $this->numPlayers;
        }

        public function setPlayerCount(int $count) : void{
            $this->numPlayers = $count;
            $this->destroyCache();
        }

        public function getMaxPlayerCount() : int{
            return $this->maxPlayers;
        }

        public function setMaxPlayerCount(int $count) : void{
            $this->maxPlayers = $count;
            $this->destroyCache();
        }

        public function getWorld() : string{
            return $this->map;
        }

        public function setWorld(string $world) : void{
            $this->map = $world;
            $this->destroyCache();
        }

        /**
         * Devuelve los datos extra de Query en forma clave => valor.
         *
         * @return string[]
         * @phpstan-return array<string, string>
         */
        public function getExtraData() : array{
            return $this->extraData;
        }

        /**
         * @param string[] $extraData
         *
         * @phpstan-param array<string, string> $extraData
         */
        public function setExtraData(array $extraData) : void{
            $this->extraData = $extraData;
            $this->destroyCache();
        }

        public function getLongQuery() : string{
            if($this->longQueryCache !== null){
                return $this->longQueryCache;
            }
            $query = "";

            $plist = $this->server_engine;
            if(count($this->plugins) > 0 && $this->listPlugins){
                $plist .= ":";
                foreach($this->plugins as $p){
                    $d = $p->getDescription();
                    $plist .= " " . str_replace([";", ":", " "], ["", "", "_"], $d->getName()) . " " . str_replace([";", ":", " "], ["", "", "_"], $d->getVersion()) . ";";
                }
                $plist = substr($plist, 0, -1);
            }

            $KVdata = [
                "splitnum" => chr(128),
                "hostname" => $this->serverName,
                "gametype" => $this->gametype,
                "game_id" => self::GAME_ID,
                "version" => $this->version,
                "server_engine" => $this->server_engine,
                "plugins" => $plist,
                "map" => $this->map,
                "numplayers" => $this->numPlayers,
                "maxplayers" => $this->maxPlayers,
                "whitelist" => $this->whitelist,
                "hostip" => $this->ip,
                "hostport" => $this->port
            ];

            foreach($KVdata as $key => $value){
                $query .= $key . "\x00" . $value . "\x00";
            }

            // PM5 usa `Utils::stringifyKeys()`; las claves ya son strings.
            foreach($this->extraData as $key => $value){
                $query .= $key . "\x00" . $value . "\x00";
            }

            $query .= "\x00\x01player_\x00\x00";
            foreach($this->players as $player){
                $query .= $player . "\x00";
            }
            $query .= "\x00";

            return $this->longQueryCache = $query;
        }

        public function getShortQuery() : string{
            return $this->shortQueryCache ?? ($this->shortQueryCache = $this->serverName . "\x00" . $this->gametype . "\x00" . $this->map . "\x00" . $this->numPlayers . "\x00" . $this->maxPlayers . "\x00" . $this->packPort($this->port) . $this->ip . "\x00");
        }

        /**
         * PM5 usa `LE::packUnsignedShort()`. ext-pmmp-encoding está presente en
         * el runtime; si faltara, `pack("v")` produce exactamente los mismos
         * bytes (little-endian sin signo).
         */
        private function packPort(int $port) : string{
            if(class_exists(LE::class)){
                return LE::packUnsignedShort($port);
            }
            return pack("v", $port);
        }
    }

    /**
     * PM `pocketmine\network\query\QueryHandler`: implementación del
     * protocolo UT3 Query (GameSpot) sobre paquetes crudos UDP.
     *
     * El socket UDP y su tick viven en la interfaz; aquí solo se decodifica el
     * paquete 0xFE 0xFD y se responde en crudo.
     */
    class QueryHandler implements RawPacketHandler{
        private string $lastToken;
        private string $token;

        private \Logger $logger;

        public const HANDSHAKE = 9;
        public const STATISTICS = 0;

        public function __construct(
            private Server $server
        ){
            // `\PrefixedLogger` no existe en el runtime: si no está, se usa el
            // logger del servidor tal cual (sin prefijo de módulo).
            $logger = $this->server->getLogger();
            if(class_exists(\PrefixedLogger::class)){
                $logger = new \PrefixedLogger($logger, "Query Handler");
            }
            $this->logger = $logger;

            /*
            El protocolo Query va sobre la pila UDP de Minecraft PE. Como el
            paquete 0xFE no existe en el protocolo MCPE, se pueden identificar
            los paquetes Query y sacarlos de la cola de paquetes. A partir de
            ahí, Query responde en crudo porque pueden chocar con los de MCPE.
            */

            $this->token = $this->generateToken();
            $this->lastToken = $this->token;
        }

        public function getPattern() : string{
            return '/^\xfe\xfd.+$/s';
        }

        private function generateToken() : string{
            return random_bytes(16);
        }

        public function regenerateToken() : void{
            $this->lastToken = $this->token;
            $this->token = $this->generateToken();
        }

        public static function getTokenString(string $token, string $salt) : int{
            return BE::unpackSignedInt(substr(hash("sha512", $salt . ":" . $token, true), 7, 4));
        }

        /**
         * QueryInfo vigente. PM5 pide `Server::getQueryInformation(): QueryInfo`;
         * el Server del puente devuelve el array de datos, así que se construye
         * un QueryInfo local desde el propio Server (misma información).
         */
        private function getQueryInfo() : QueryInfo{
            $info = $this->server->getQueryInformation();
            if($info instanceof QueryInfo){
                return $info;
            }
            return new QueryInfo($this->server);
        }

        public function handle(AdvancedNetworkInterface $interface, string $address, int $port, string $packet) : bool{
            try{
                $stream = new ByteBufferReader($packet);
                $header = $stream->readByteArray(2);
                if($header !== "\xfe\xfd"){ // el filtro regex de arriba ya debería haberlo descartado
                    return false;
                }
                $packetType = Byte::readUnsigned($stream);
                $sessionID = BE::readUnsignedInt($stream);

                switch($packetType){
                    case self::HANDSHAKE: // Handshake
                        $writer = new ByteBufferWriter();
                        Byte::writeUnsigned($writer, self::HANDSHAKE);
                        BE::writeUnsignedInt($writer, $sessionID);
                        $writer->writeByteArray(self::getTokenString($this->token, $address) . "\x00");

                        $interface->sendRawPacket($address, $port, $writer->getData());

                        return true;
                    case self::STATISTICS: // Stat
                        $token = BE::readSignedInt($stream);
                        if($token !== ($t1 = self::getTokenString($this->token, $address)) && $token !== ($t2 = self::getTokenString($this->lastToken, $address))){
                            $this->logger->debug("Bad token $token from $address $port, expected $t1 or $t2");

                            return true;
                        }
                        $writer = new ByteBufferWriter();
                        Byte::writeUnsigned($writer, self::STATISTICS);
                        BE::writeUnsignedInt($writer, $sessionID);

                        $remaining = $stream->getUnreadLength();
                        if($remaining === 4){ // según la spec debería ser siempre FF FF FF 01
                            $writer->writeByteArray($this->getQueryInfo()->getLongQuery());
                        }else{
                            $writer->writeByteArray($this->getQueryInfo()->getShortQuery());
                        }
                        $interface->sendRawPacket($address, $port, $writer->getData());

                        return true;
                    default:
                        return false;
                }
            }catch(DataDecodeException $e){
                $this->logger->debug("Bad packet from $address $port: " . $e->getMessage());
                return false;
            }
        }
    }

    /**
     * PM `pocketmine\network\query\DedicatedQueryNetworkInterface`: interfaz
     * UDP propia para mantener Query cuando RakLibInterface no está registrada o
     * corre en otro puerto.
     */
    final class DedicatedQueryNetworkInterface implements AdvancedNetworkInterface{
        private \Socket $socket;
        private Network $network;
        /**
         * @var int[] address => instante de fin del bloqueo
         * @phpstan-var array<string, int>
         */
        private array $blockedIps = [];
        /** @var string[] */
        private array $rawPacketPatterns = [];

        public function __construct(
            private string $ip,
            private int $port,
            bool $ipV6,
            private \Logger $logger
        ){
            if(!function_exists("socket_create")){
                throw new \RuntimeException("Failed to create socket: ext-sockets is not loaded");
            }
            $socket = @socket_create($ipV6 ? AF_INET6 : AF_INET, SOCK_DGRAM, SOL_UDP);
            if($socket === false){
                throw new \RuntimeException("Failed to create socket");
            }
            if($ipV6){
                socket_set_option($socket, IPPROTO_IPV6, IPV6_V6ONLY, 1); // desactiva el stack ipv4-over-ipv6 de linux
            }
            $this->socket = $socket;
        }

        public function start() : void{
            if(!@socket_bind($this->socket, $this->ip, $this->port)){
                $error = socket_last_error($this->socket);
                if($error === SOCKET_EADDRINUSE){ // los mensajes de error no son consistentes entre plataformas
                    throw new \RuntimeException("Failed to bind socket: Something else is already running on $this->ip $this->port", $error);
                }
                throw new \RuntimeException("Failed to bind to $this->ip $this->port: " . trim((string) socket_strerror($error)), $error);
            }
            socket_set_nonblock($this->socket);
            $this->logger->info("Running on $this->ip $this->port");
        }

        public function setName(string $name) : void{
            // NOOP: Query no usa el nombre del servidor en la interfaz.
        }

        public function tick() : void{
            $r = [$this->socket];
            $w = null;
            $e = null;
            if(@socket_select($r, $w, $e, 0, 0) === 1){
                $address = "";
                $port = 0;
                $buffer = "";
                while(true){
                    $bytes = @socket_recvfrom($this->socket, $buffer, 65535, 0, $address, $port);
                    if($bytes !== false){
                        if(isset($this->blockedIps[$address]) && $this->blockedIps[$address] > time()){
                            $this->logger->debug("Dropped packet from banned address $address");
                            continue;
                        }
                        foreach($this->rawPacketPatterns as $pattern){
                            if(preg_match($pattern, $buffer) === 1){
                                $this->network->processRawPacket($this, $address, $port, $buffer);
                                break;
                            }
                        }
                    }else{
                        $errno = socket_last_error($this->socket);
                        if($errno === SOCKET_EWOULDBLOCK){
                            break;
                        }
                        if($errno !== SOCKET_ECONNRESET){ // el peer desapareció: podría inundar el log, no se registra
                            $this->logger->debug("Failed to recv (errno $errno): " . trim((string) socket_strerror($errno)));
                        }
                    }
                }
            }
        }

        public function blockAddress(string $address, int $timeout = 300) : void{
            $this->blockedIps[$address] = $timeout > 0 ? time() + $timeout : PHP_INT_MAX;
        }

        public function unblockAddress(string $address) : void{
            unset($this->blockedIps[$address]);
        }

        public function setNetwork(Network $network) : void{
            $this->network = $network;
        }

        public function sendRawPacket(string $address, int $port, string $payload) : void{
            if(@socket_sendto($this->socket, $payload, strlen($payload), 0, $address, $port) === false){
                $errno = socket_last_error($this->socket);
                throw new \RuntimeException("Failed to send to $address $port (errno $errno): " . trim((string) socket_strerror($errno)), $errno);
            }
        }

        public function addRawPacketFilter(string $regex) : void{
            $this->rawPacketPatterns[] = $regex;
        }

        public function shutdown() : void{
            @socket_close($this->socket);
        }
    }
}

namespace pocketmine\network\upnp {

    use pocketmine\network\NetworkInterface;
    use pocketmine\utils\Internet;
    use pocketmine\utils\InternetException;

    /**
     * PM `pocketmine\network\upnp\UPnPException`: fallo al descubrir el
     * router o al negociar el port forwarding.
     */
    final class UPnPException extends \RuntimeException{

    }

    /**
     * PM `pocketmine\network\upnp\UPnP`: descubrimiento SSDP y port
     * forwarding SOAP contra el IGD del router.
     *
     * @deprecated Deprecado junto a {@link UPnPNetworkInterface} desde Minecraft
     *             Bedrock 1.26.50.
     */
    class UPnP{
        private const MAX_DISCOVERY_ATTEMPTS = 3;

        private static function makePcreError() : \RuntimeException{
            $errorCode = preg_last_error();
            $message = [
                PREG_INTERNAL_ERROR => "Internal error",
                PREG_BACKTRACK_LIMIT_ERROR => "Backtrack limit reached",
                PREG_RECURSION_LIMIT_ERROR => "Recursion limit reached",
                PREG_BAD_UTF8_ERROR => "Malformed UTF-8",
                PREG_BAD_UTF8_OFFSET_ERROR => "Bad UTF-8 offset",
                PREG_JIT_STACKLIMIT_ERROR => "PCRE JIT stack limit reached"
            ][$errorCode] ?? "Unknown (code $errorCode)";
            throw new \RuntimeException("PCRE error: $message");
        }

        /**
         * Descubre el IGD del router y devuelve la URL de control del servicio
         * WANIPConnection.
         *
         * @throws UPnPException
         */
        public static function getServiceUrl() : string{
            if(!function_exists("socket_create")){
                throw new UPnPException("Socket error: ext-sockets is not loaded");
            }
            // PM5 usa `Utils::assumeNotFalse()`; el puente no lo tiene, así que
            // las comprobaciones son explicitas y lanzan UPnPException igual que PM5.
            $socket = @socket_create(AF_INET, SOCK_DGRAM, SOL_UDP);
            if($socket === false){
                throw new UPnPException("Socket error: " . trim((string) socket_strerror(socket_last_error())));
            }
            try{
                if(!@socket_set_option($socket, SOL_SOCKET, SO_RCVTIMEO, ["sec" => 3, "usec" => 0])){
                    throw new UPnPException("Socket error: " . trim((string) socket_strerror(socket_last_error($socket))));
                }
                $contents =
                    "M-SEARCH * HTTP/1.1\r\n" .
                    "MX: 2\r\n" .
                    "HOST: 239.255.255.250:1900\r\n" .
                    "MAN: \%ssdp:discover\%\r\n" .
                    "ST: upnp:rootdevice\r\n\r\n";
                $location = null;
                for($i = 0; $i < self::MAX_DISCOVERY_ATTEMPTS; ++$i){
                    $sendbyte = @socket_sendto($socket, $contents, strlen($contents), 0, "239.255.255.250", 1900);
                    if($sendbyte === false){
                        throw new UPnPException("Socket error: " . trim((string) socket_strerror(socket_last_error($socket))));
                    }
                    if($sendbyte !== strlen($contents)){
                        throw new UPnPException("Socket error: Unable to send the entire contents.");
                    }
                    while(true){
                        $buffer = "";
                        $responseHost = "";
                        $responsePort = 0;
                        if(@socket_recvfrom($socket, $buffer, 1024, 0, $responseHost, $responsePort) === false){
                            if(socket_last_error($socket) === SOCKET_ETIMEDOUT){
                                continue 2;
                            }
                            throw new UPnPException("Socket error: " . trim((string) socket_strerror(socket_last_error($socket))));
                        }
                        $pregResult = preg_match('/location\s*:\s*(.+)\n/i', $buffer, $matches);
                        if($pregResult === false){
                            throw self::makePcreError();
                        }
                        if($pregResult !== 0){ // podría ser basura que no venga del router
                            $location = trim($matches[1]);
                            break 2;
                        }
                    }
                }
            }finally{
                socket_close($socket);
            }
            if($location === null){
                throw new UPnPException("Unable to find the router. Ensure that network discovery is enabled in Control Panel.");
            }
            $url = parse_url($location);
            if($url === false){
                throw new UPnPException("Failed to parse the router's url: {$location}");
            }
            if(!isset($url["host"])){
                throw new UPnPException("Failed to recognize the host name from the router's url: {$location}");
            }
            $urlHost = $url["host"];
            if(!isset($url["port"])){
                throw new UPnPException("Failed to recognize the port number from the router's url: {$location}");
            }
            $urlPort = $url["port"];
            $err = "";
            $response = Internet::getURL($location, 3, [], $err);
            if($response === null){
                throw new UPnPException("Unable to access XML: {$err}");
            }
            if($response->getCode() !== 200){
                throw new UPnPException("Unable to access XML: " . $response->getBody());
            }

            if(!class_exists("SimpleXMLElement")){
                throw new UPnPException("Unable to access XML: ext-simplexml is not loaded");
            }
            $defaultInternalError = libxml_use_internal_errors(true);
            try{
                $root = new SimpleXMLElement($response->getBody());
            }catch(\Exception $e){
                throw new UPnPException("Broken XML.", 0, $e);
            }finally{
                libxml_use_internal_errors($defaultInternalError);
            }
            $root->registerXPathNamespace("upnp", "urn:schemas-upnp-org:device-1-0");
            $xpathQuery =
                '//upnp:device[upnp:deviceType="urn:schemas-upnp-org:device:InternetGatewayDevice:1"]' .
                '/upnp:deviceList/upnp:device[upnp:deviceType="urn:schemas-upnp-org:device:WANDevice:1"]' .
                '/upnp:deviceList/upnp:device[upnp:deviceType="urn:schemas-upnp-org:device:WANConnectionDevice:1"]' .
                '/upnp:serviceList/upnp:service[upnp:serviceType="urn:schemas-upnp-org:service:WANIPConnection:1"]' .
                '/upnp:controlURL';
            $xpathResult = $root->xpath($xpathQuery);
            if($xpathResult === false){
                throw new UPnPException("xpath query is borked");
            }
            if(count($xpathResult) === 0){
                throw new UPnPException("Your router does not support portforwarding");
            }
            $controlURL = (string) $xpathResult[0];
            return sprintf("%s:%d/%s", $urlHost, $urlPort, $controlURL);
        }

        /**
         * @throws UPnPException
         */
        public static function portForward(string $serviceURL, string $internalIP, int $internalPort, int $externalPort) : void{
            $body =
                '<u:AddPortMapping xmlns:u="urn:schemas-upnp-org:service:WANIPConnection:1">' .
                    '<NewRemoteHost></NewRemoteHost>' .
                    '<NewExternalPort>' . $externalPort . '</NewExternalPort>' .
                    '<NewProtocol>UDP</NewProtocol>' .
                    '<NewInternalPort>' . $internalPort . '</NewInternalPort>' .
                    '<NewInternalClient>' . $internalIP . '</NewInternalClient>' .
                    '<NewEnabled>1</NewEnabled>' .
                    '<NewPortMappingDescription>PocketMine-MP</NewPortMappingDescription>' .
                    '<NewLeaseDuration>0</NewLeaseDuration>' .
                '</u:AddPortMapping>';

            $contents =
                '<?xml version="1.0"?>' .
                '<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/">' .
                '<s:Body>' . $body . '</s:Body></s:Envelope>';

            $headers = [
                'Content-Type: text/xml',
                'SOAPAction: "urn:schemas-upnp-org:service:WANIPConnection:1#AddPortMapping"'
            ];

            $err = "";
            if(Internet::postURL($serviceURL, $contents, 3, $headers, $err) === null){
                throw new UPnPException("Failed to portforward using UPnP: " . $err);
            }
        }

        public static function removePortForward(string $serviceURL, int $externalPort) : void{
            $body =
                '<u:DeletePortMapping xmlns:u="urn:schemas-upnp-org:service:WANIPConnection:1">' .
                    '<NewRemoteHost></NewRemoteHost>' .
                    '<NewExternalPort>' . $externalPort . '</NewExternalPort>' .
                    '<NewProtocol>UDP</NewProtocol>' .
                '</u:DeletePortMapping>';

            $contents =
                '<?xml version="1.0"?>' .
                '<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/">' .
                '<s:Body>' . $body . '</s:Body></s:Envelope>';

            $headers = [
                'Content-Type: text/xml',
                'SOAPAction: "urn:schemas-upnp-org:service:WANIPConnection:1#DeletePortMapping"'
            ];

            Internet::postURL($serviceURL, $contents, 3, $headers);
        }
    }

    /**
     * PM `pocketmine\network\upnp\UPnPNetworkInterface`: interfaz de red que
     * abre el puerto UDP del servidor en el router mediante UPnP.
     *
     * @deprecated Deprecado junto a RakNet desde Minecraft Bedrock 1.26.50: está
     *             interfaz solo reenvía el puerto UDP de RakNet. NetherNet resuelve
     *             el NAT con relés STUN/TURN.
     */
    final class UPnPNetworkInterface implements NetworkInterface{
        private ?string $serviceURL = null;

        public function __construct(
            private \Logger $logger,
            private string $ip,
            private int $port
        ){
            if(!Internet::$online){
                throw new \RuntimeException("Server is offline");
            }

            // PM5 envuelve el logger en `\PrefixedLogger`; no existe en el runtime,
            // así que se conserva el logger recibido.
            if(class_exists(\PrefixedLogger::class)){
                $this->logger = new \PrefixedLogger($logger, "UPnP Port Forwarder");
            }
        }

        public function start() : void{
            $this->logger->info("Attempting to portforward...");

            try{
                $this->serviceURL = UPnP::getServiceUrl();
                UPnP::portForward($this->serviceURL, Internet::getInternalIP(), $this->port, $this->port);
                $this->logger->info("Forwarded $this->ip:$this->port to external port $this->port");
            }catch(UPnPException | InternetException $e){
                $this->logger->error("UPnP portforward failed: " . $e->getMessage());
            }
        }

        public function setName(string $name) : void{
            // NOOP: UPnP no usa el nombre del servidor.
        }

        public function tick() : void{
            // NOOP: el port forwarding es puntual (start/shutdown).
        }

        public function shutdown() : void{
            if($this->serviceURL === null){
                return;
            }

            UPnP::removePortForward($this->serviceURL, $this->port);
        }
    }
}
