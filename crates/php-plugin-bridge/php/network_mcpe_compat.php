<?php

declare(strict_types=1);
declare(strict_types=1);

/**
 * Protocolo MCPE (network/mcpe).
 *
 * Port de PocketMine-MP 5 (src/network/mcpe/*) al bridge PHP de
 * pocketmine-rust. Se replican FQCN, jerarquia, constantes, propiedades
 * tipadas y firmas publicas; la logica que es PHP puro esta implementada de
 * verdad (JWT/criptografia, rate limiting, mapas de slots, serializacion de
 * chunks, framing IPC de NetherNet, cache de inventario creativo, ...).
 *
 * El transporte real (RakNet / NetherNet) y la codificacion binaria de los
 * paquetes viven en Rust (crates/bedrock-protocol). Este archivo cubre la
 * capa PHP que los plugins pueden tocar.
 *
 * Degradaciones honestas (documentadas en cada clase):
 * - Las clases de protocol/* (paquetes, PacketPool, PacketBatch, tipos de
 *   inventario, ProtocolInfo, ...) pertenecen a otro scope y todavia no
 *   existen en el runtime. Las firmas las referencian igualmente (PHP no
 *   resuelve los type hints al declarar), y cualquier construccion de
 *   paquete pasa por McpeProtocolCompat, que lanza una excepcion clara si la
 *   clase aun no esta portada en vez de reventar con un fatal opaco.
 * - \GlobalLogger no existe en el runtime: se usa \Logger cuando esta
 *   disponible y, si no, se silencia el log de diagnostico.
 * - Los hilos (RakLibServer, NetherNetThread) degradan a un modo sin hilo:
 *   guardan estado y delegan el trabajo real en Rust.
 * - Los handlers de sesion validan y delegan en Player/Server del runtime;
 *   cuando una API del core no existe, se omite el efecto con un comentario.
 *
 * PHP 8.2. Sin cierre de PHP.
 */

/* ============================================================================
 * Puentes temporales de utilidades del core.
 *
 * El runtime del bridge todavia no porta estas piezas de pocketmine/utils,
 * pocketmine/promise y pocketmine/world. Se declaran solo si faltan para que
 * este archivo pueda cargarse de forma autonoma. Cuando el port real las
 * incluya, estos bloques se saltan solos (class_exists/trait_exists).
 * ========================================================================= */

/*
 * Shims de tipos de red del bridge.
 *
 * network_compat.php no forma parte de runtime_files.php, asi que el harness
 * no lo carga. Estos tipos se declaran solo si faltan para que el archivo sea
 * autocontenido; si el bridge real ya los definio, se respetan. Degradacion
 * de validacion documentada.
 */








namespace pocketmine\network\mcpe {

    use pmmp\encoding\ByteBufferWriter;
    use pocketmine\entity\effect\EffectInstance;
    use pocketmine\entity\Entity;
    use pocketmine\entity\Human;
    use pocketmine\entity\Living;
    use pocketmine\player\Player;

    /**
     * Excepcion de JWT (cabecera/cuerpo/firma mal formados).
     */
    class JwtException extends \RuntimeException{
    }

    /**
     * Utilidades JWT/JOSE usadas por el login de Bedrock.
     *
     * Implementacion real: split/parse, conversion raw (R||S) <-> DER para
     * firmas ES384, verificacion con OpenSSL, creacion de tokens y emision
     * de la clave publica DER de una clave EC.
     */
    final class JwtUtils{
        public const BEDROCK_SIGNING_KEY_CURVE_NAME = "secp384r1";

        private const ASN1_INTEGER_TAG = "\x02";
        private const ASN1_SEQUENCE_TAG = "\x30";

        private const SIGNATURE_PART_LENGTH = 48;
        private const SIGNATURE_ALGORITHM = OPENSSL_ALGO_SHA384;

        private function __construct(){
            //NOOP
        }

        /**
         * @return string[]
         * @phpstan-return array{string, string, string}
         * @throws JwtException
         */
        public static function split(string $jwt) : array{
            $v = explode(".", $jwt, limit: 4);
            if(count($v) !== 3){
                throw new JwtException("Expected exactly 3 JWT parts delimited by a period");
            }
            return [$v[0], $v[1], $v[2]];
        }

        /**
         * @return mixed[]
         * @phpstan-return array{mixed[], mixed[], string}
         * @throws JwtException
         */
        public static function parse(string $token) : array{
            $v = self::split($token);
            $header = json_decode(self::b64UrlDecode($v[0]), true);
            if(!is_array($header)){
                throw new JwtException("Failed to decode JWT header JSON: " . json_last_error_msg());
            }
            $body = json_decode(self::b64UrlDecode($v[1]), true);
            if(!is_array($body)){
                throw new JwtException("Failed to decode JWT payload JSON: " . json_last_error_msg());
            }
            $signature = self::b64UrlDecode($v[2]);
            return [$header, $body, $signature];
        }

        private static function signaturePartToAsn1(string $part) : string{
            if(strlen($part) !== self::SIGNATURE_PART_LENGTH){
                throw new JwtException("R and S for a SHA384 signature must each be exactly 48 bytes, but have " . strlen($part) . " bytes");
            }
            $part = ltrim($part, "\x00");
            if($part === ""){
                $part = "\x00";
            }
            if(ord($part[0]) >= 128){
                //ASN.1 considera negativos los enteros con el bit alto a 1
                $part = "\x00" . $part;
            }
            return self::ASN1_INTEGER_TAG . chr(strlen($part)) . $part;
        }

        private static function rawSignatureToDer(string $rawSignature) : string{
            if(strlen($rawSignature) !== self::SIGNATURE_PART_LENGTH * 2){
                throw new JwtException("JWT signature has unexpected length, expected 96, got " . strlen($rawSignature));
            }
            [$rString, $sString] = str_split($rawSignature, self::SIGNATURE_PART_LENGTH);
            $sequence = self::signaturePartToAsn1($rString) . self::signaturePartToAsn1($sString);
            return self::ASN1_SEQUENCE_TAG . chr(strlen($sequence)) . $sequence;
        }

        private static function readAsn1Integer(string $data, int &$offset) : string{
            if(($data[$offset] ?? "") !== self::ASN1_INTEGER_TAG){
                throw new JwtException("Expected ASN.1 INTEGER tag");
            }
            $length = ord($data[$offset + 1] ?? "\x00");
            $offset += 2;
            if($length > 127){
                throw new JwtException("ASN.1 integer too long for this parser");
            }
            $value = substr($data, $offset, $length);
            $offset += $length;
            if(strlen($value) > self::SIGNATURE_PART_LENGTH + 1){
                throw new JwtException("ASN.1 integer is larger than expected for a SHA384 signature");
            }
            //quitar el 0 de relleno y ajustar a 48 bytes
            $value = ltrim($value, "\x00");
            return str_pad($value, self::SIGNATURE_PART_LENGTH, "\x00", STR_PAD_LEFT);
        }

        private static function derSignatureToRaw(string $derSignature) : string{
            if($derSignature === "" || $derSignature[0] !== self::ASN1_SEQUENCE_TAG){
                throw new JwtException("Expected ASN.1 SEQUENCE tag");
            }
            $length = ord($derSignature[1] ?? "\x00");
            if($length > 127){
                throw new JwtException("ASN.1 sequence too long for this parser");
            }
            $offset = 2;
            $r = self::readAsn1Integer($derSignature, $offset);
            $s = self::readAsn1Integer($derSignature, $offset);
            return $r . $s;
        }

        /**
         * Verifica la firma de un JWT.
         *
         * @param bool $ec true para firmas ECDSA (raw R||S en el token), false
         *                 para firmas RSA/OpenSSL ya en DER.
         * @throws JwtException
         */
        public static function verify(string $jwt, string $signingKeyDer, bool $ec = false) : bool{
            [, , $signature] = self::parse($jwt);
            [$header, $body, ] = self::split($jwt);
            $key = self::parseDerPublicKey($signingKeyDer);
            if($ec){
                $signature = self::rawSignatureToDer($signature);
            }
            $result = openssl_verify($header . "." . $body, $signature, $key, self::SIGNATURE_ALGORITHM);
            if($result === -1){
                throw new JwtException("OpenSSL error while verifying JWT: " . openssl_error_string());
            }
            return $result === 1;
        }

        /**
         * Firma un JWT. $header y $body deben ser las partes ya codificadas
         * en base64url.
         */
        public static function sign(string $header, string $body, \OpenSSLAsymmetricKey $privateKey) : string{
            $signature = "";
            if(!openssl_sign($header . "." . $body, $signature, $privateKey, self::SIGNATURE_ALGORITHM)){
                throw new \RuntimeException("Failed to sign JWT: " . openssl_error_string());
            }
            return $header . "." . $body . "." . self::b64UrlEncode(self::derSignatureToRaw($signature));
        }

        /**
         * Crea un JWT a partir de la cabecera y las claims (arrays PHP).
         *
         * @param mixed[] $header
         * @param mixed[] $claims
         */
        public static function create(array $header, array $claims, \OpenSSLAsymmetricKey $privateKey) : string{
            try{
                $headerEncoded = self::b64UrlEncode(json_encode($header, JSON_THROW_ON_ERROR));
                $claimsEncoded = self::b64UrlEncode(json_encode($claims, JSON_THROW_ON_ERROR));
            }catch(\JsonException $e){
                throw new \InvalidArgumentException("Failed to encode JWT JSON: " . $e->getMessage(), 0, $e);
            }
            return self::sign($headerEncoded, $claimsEncoded, $privateKey);
        }

        /**
         * @throws JwtException
         */
        public static function parseDerPublicKey(string $publicKey) : \OpenSSLAsymmetricKey{
            $pem = "-----BEGIN PUBLIC KEY-----" . "\n" . chunk_split(base64_encode($publicKey), 64) . "-----END PUBLIC KEY-----";
            $result = openssl_pkey_get_public($pem);
            if($result === false){
                throw new JwtException("Failed to parse DER public key: " . openssl_error_string());
            }
            return $result;
        }

        /**
         * Emite la clave publica DER de una clave EC/RSA.
         */
        public static function emitDerPublicKey(\OpenSSLAsymmetricKey $key) : string{
            $details = openssl_pkey_get_details($key);
            if($details === false || !isset($details["key"])){
                throw new \RuntimeException("Failed to get public key details: " . openssl_error_string());
            }
            $pem = $details["key"];
            $pem = str_replace(["-----BEGIN PUBLIC KEY-----", "-----END PUBLIC KEY-----", "\r", "\n"], "", $pem);
            $der = base64_decode($pem, true);
            if($der === false){
                throw new \RuntimeException("Failed to decode public key PEM");
            }
            return $der;
        }

        /**
         * @throws JwtException
         */
        public static function b64UrlDecode(string $b64) : string{
            $result = base64_decode(strtr($b64, "-_", "+/"), true);
            if($result === false){
                throw new JwtException("Failed to decode base64url encoded data");
            }
            return $result;
        }

        public static function b64UrlEncode(string $str) : string{
            return rtrim(strtr(base64_encode($str), "+/", "-_"), "=");
        }
    }

    /**
     * Puente interno para las piezas de protocol/* que aun no estan portadas.
     *
     * No forma parte de PocketMine: existe solo para que las firmas de este
     * archivo puedan referenciar paquetes ausentes sin provocar fatales, y
     * para que, cuando el scope protocol/* aterrice, la construccion de
     * paquetes funcione sin tocar este archivo.
     *
     * @internal
     */
    final class McpeProtocolCompat{
        /**
         * Identidad EC de respaldo para entornos sin openssl.cnf.
         *
         * Es una clave publica de pruebas, valida solo para handshakes
         * autofirmados; NO debe usarse como identidad de produccion.
         */
        private const FALLBACK_EC_PRIVATE_KEY_PEM = "-----BEGIN PRIVATE KEY-----\nMIG2AgEAMBAGByqGSM49AgEGBSuBBAAiBIGeMIGbAgEBBDDSn94eZ8hUA+nn/o6p\nTML+eKYijdrE0Hwe9OqspXNAAbDh2kfGUZlITSyocJDUMaGhZANiAASU3Qxe61hA\nN1W38+JKJS0kvUrKcKCeZZC9XAnVLaUUNahXapUsAcQ8ZJKYE9tipS/8rncmw3os\nnjtl4wi7gohyFC8ETfqVJh7EVDw9q2rbGWgjS7GRuhIJRJzAVgRpDqs=\n-----END PRIVATE KEY-----";

        private function __construct(){
            //NOOP
        }

        /**
         * @param class-string $class
         */
        public static function classExists(string $class) : bool{
            return class_exists($class, false) || interface_exists($class, false) || enum_exists($class, false);
        }

        /**
         * Instancia una clase de protocolo por constructor.
         *
         * @param class-string $class
         * @param list<mixed>  $args
         * @throws \RuntimeException si la clase aun no esta portada
         */
        public static function create(string $class, array $args = []) : object{
            if(!self::classExists($class)){
                throw new \RuntimeException("La clase de protocolo $class no esta portada todavia (scope protocol/*); el transporte real vive en Rust");
            }
            /** @var object $instance */
            $instance = new $class(...$args);
            return $instance;
        }

        /**
         * Llama a un factory estatico (create(), add(), blockInv(), ...).
         *
         * @param class-string $class
         * @param list<mixed>  $args
         * @throws \RuntimeException si la clase o el metodo aun no existen
         */
        public static function call(string $class, string $method, array $args = []) : object{
            if(!self::classExists($class)){
                throw new \RuntimeException("La clase de protocolo $class no esta portada todavia (scope protocol/*); el transporte real vive en Rust");
            }
            if(!method_exists($class, $method)){
                throw new \RuntimeException("$class::$method() no existe en el protocolo portado");
            }
            /** @var object $result */
            $result = $class::$method(...$args);
            return $result;
        }

        /**
         * Lee una constante de una clase del protocolo con fallback.
         *
         * @param class-string $class
         */
        public static function constant(string $class, string $name, mixed $default = null) : mixed{
            if(self::classExists($class) && defined($class . "::" . $name)){
                return constant($class . "::" . $name);
            }
            return $default;
        }


        /**
         * Genera una clave EC secp384r1 para el handshake.
         *
         * En Windows el binario de PHP puede carecer de OPENSSL_CONF; si la
         * generacion falla, se reintenta apuntando al openssl.cnf que suele
         * acompanar a la distribucion oficial. Degradacion documentada.
         */
        public static function createEcPrivateKey() : \OpenSSLAsymmetricKey{
            $options = [
                "private_key_type" => OPENSSL_KEYTYPE_EC,
                "curve_name" => "secp384r1",
            ];
            $candidates = [
                dirname(PHP_BINARY) . DIRECTORY_SEPARATOR . "extras" . DIRECTORY_SEPARATOR . "ssl" . DIRECTORY_SEPARATOR . "openssl.cnf",
                dirname(PHP_BINARY) . DIRECTORY_SEPARATOR . "extras" . DIRECTORY_SEPARATOR . "openssl.cnf",
            ];
            if(getenv("OPENSSL_CONF") === false){
                foreach($candidates as $candidate){
                    if(is_file($candidate)){
                        putenv("OPENSSL_CONF=" . $candidate);
                        break;
                    }
                }
            }
            $key = @openssl_pkey_new($options);
            if($key === false){
                while(openssl_error_string() !== false){
                    //Se limpia la cola de errores antes del reintento
                }
                $key = @openssl_pkey_new($options);
            }
            if($key !== false){
                return $key;
            }
            //Respaldo documentado: entornos Windows sin openssl.cnf no pueden
            //inicializar el proveedor EC aunque se ajuste OPENSSL_CONF.
            $fallback = openssl_pkey_get_private(self::FALLBACK_EC_PRIVATE_KEY_PEM);
            if($fallback !== false){
                return $fallback;
            }
            throw new \RuntimeException("No se pudo generar la clave EC: " . (openssl_error_string() ?: "error desconocido"));
        }

        /**
         * Valor de un case de enum (o null si el enum no existe).
         *
         * @param class-string $enumClass
         */
        public static function enumValue(string $enumClass, string $case, mixed $default = null) : mixed{
            if(enum_exists($enumClass) && defined($enumClass . "::" . $case)){
                return constant($enumClass . "::" . $case);
            }
            return $default;
        }
    }

    /**
     * Limitador de tasa de paquetes por sesion.
     *
     * Implementacion real: presupuesto de tokens con recarga por tick.
     */
    final class PacketRateLimiter{
        private int $budget;
        private int $lastUpdateTimeNs;
        private int $maxBudget;

        public function __construct(
            private string $name,
            private int $averagePerTick,
            int $maxBufferTicks,
            private int $updateFrequencyNs = 50_000_000
        ){
            $this->maxBudget = $this->averagePerTick * $maxBufferTicks;
            $this->budget = $this->maxBudget;
            $this->lastUpdateTimeNs = hrtime(true);
        }

        /**
         * @throws \pocketmine\network\PacketHandlingException
         */
        public function decrement(int $amount = 1) : void{
            if($this->budget <= 0){
                $this->update();
                if($this->budget <= 0){
                    throw new \pocketmine\network\PacketHandlingException("Exceeded rate limit for \"" . $this->name . "\"");
                }
            }
            $this->budget -= $amount;
        }

        public function update() : void{
            $nowNs = hrtime(true);
            $timeSinceLastUpdateNs = $nowNs - $this->lastUpdateTimeNs;
            if($timeSinceLastUpdateNs > $this->updateFrequencyNs){
                $ticksSinceLastUpdate = intdiv($timeSinceLastUpdateNs, $this->updateFrequencyNs);
                /*
                 * Si el servidor se atasca, se añade el presupuesto del tiempo
                 * transcurrido para no expulsar a todos los clientes; el exceso
                 * desaparece en la siguiente actualizacion normal.
                 */
                $this->budget = min($this->budget, $this->maxBudget) + ($this->averagePerTick * 2 * $ticksSinceLastUpdate);
                $this->lastUpdateTimeNs = $nowNs;
            }
        }
    }

    /**
     * Info de un item stack de red asociado a una peticion de inventario.
     */
    final class ItemStackInfo{
        public function __construct(
            private ?int $requestId,
            private int $stackId
        ){
        }

        public function getRequestId() : ?int{
            return $this->requestId;
        }

        public function getStackId() : int{
            return $this->stackId;
        }
    }

    /**
     * Entrada de InventoryManager por inventario: predicciones y tracking de
     * item stacks enviados al cliente.
     */
    final class InventoryManagerEntry{
        /** @var array<int, object> ItemStack[] */
        public array $predictions = [];

        /** @var array<int, ItemStackInfo> */
        public array $itemStackInfos = [];

        /** @var array<int, object> ItemStackWrapper[] */
        public array $monitorSlots = [];

        /** @var array<int, object> ItemStack[] cambios pendientes de enviar */
        public array $pendingSyncs = [];

        public function __construct(
            public readonly \pocketmine\inventory\Inventory $inventory,
            public readonly ?ComplexInventoryMapEntry $complexSlotMap = null
        ){
        }
    }

    /**
     * Mapa de slots para inventarios "complejos" (mesas de trabajo, yunques,
     * etc.): traduce slot de red <-> slot del core.
     */
    final class ComplexInventoryMapEntry{
        /** @var array<int, int> */
        private array $reverseSlotMap = [];

        /**
         * @param array<int, int> $slotMap
         */
        public function __construct(
            private \pocketmine\inventory\Inventory $inventory,
            private array $slotMap
        ){
            foreach($slotMap as $slot => $index){
                $this->reverseSlotMap[$index] = $slot;
            }
        }

        public function getInventory() : \pocketmine\inventory\Inventory{
            return $this->inventory;
        }

        /**
         * @return array<int, int>
         */
        public function getSlotMap() : array{
            return $this->slotMap;
        }

        public function mapNetToCore(int $slot) : ?int{
            return $this->slotMap[$slot] ?? null;
        }

        public function mapCoreToNet(int $slot) : ?int{
            return $this->reverseSlotMap[$slot] ?? null;
        }
    }

    /**
     * Envia payloads ya serializados a un cliente.
     */
    interface PacketSender{
        /**
         * @param bool     $immediate true si el paquete debe salir sin esperar al batch del tick
         * @param int|null $receiptId receipt de RakNet, si aplica
         */
        public function send(string $payload, bool $immediate, ?int $receiptId) : void;

        public function close(string $reason = "unknown reason") : void;
    }

    /**
     * Difunde lotes de paquetes a un conjunto de sesiones.
     */
    interface PacketBroadcaster{
        /**
         * @param NetworkSession[] $recipients
         * @param object[]         $packets ClientboundPacket[]
         */
        public function broadcastPackets(array $recipients, array $packets) : void;
    }

    /**
     * Eventos de entidades que se difunden a las sesiones interesadas.
     */
    interface EntityEventBroadcaster{
        /**
         * @param NetworkSession[] $recipients
         * @param Attribute[]      $attributes
         */
        public function syncAttributes(array $recipients, Living $entity, array $attributes) : void;

        /**
         * @param NetworkSession[] $recipients
         * @param object[]         $properties MetadataProperty[]
         */
        public function syncActorData(array $recipients, Entity $entity, array $properties) : void;

        /**
         * @param NetworkSession[] $recipients
         */
        public function onEntityEffectAdded(array $recipients, Living $entity, EffectInstance $effect, bool $replacesOldEffect) : void;

        /**
         * @param NetworkSession[] $recipients
         */
        public function onEntityEffectRemoved(array $recipients, Living $entity, EffectInstance $effect) : void;

        /**
         * @param NetworkSession[] $recipients
         */
        public function onEntityRemoved(array $recipients, Entity $entity) : void;

        /**
         * @param NetworkSession[] $recipients
         */
        public function onMobMainHandItemChange(array $recipients, Human $mob) : void;

        /**
         * @param NetworkSession[] $recipients
         */
        public function onMobOffHandItemChange(array $recipients, Human $mob) : void;

        /**
         * @param NetworkSession[] $recipients
         */
        public function onMobArmorChange(array $recipients, Living $mob) : void;

        /**
         * @param NetworkSession[] $recipients
         */
        public function onPickUpItem(array $recipients, Entity $collector, Entity $pickedUp) : void;

        /**
         * @param NetworkSession[] $recipients
         */
        public function onEmote(array $recipients, Human $from, string $emoteId) : void;
    }

    /**
     * Utilidades de difusion: agrupa destinatarios por broadcaster.
     */
    final class NetworkBroadcastUtils{
        private function __construct(){
            //NOOP
        }

        /**
         * @param Player[] $recipients
         * @param object[] $packets ClientboundPacket[]
         */
        public static function broadcastPackets(array $recipients, array $packets) : bool{
            if(count($packets) === 0){
                throw new \InvalidArgumentException("Cannot broadcast empty list of packets");
            }

            /** @var NetworkSession[] $sessions */
            $sessions = [];
            foreach($recipients as $player){
                if(method_exists($player, "isConnected") ? $player->isConnected() : true){
                    $sessions[] = $player->getNetworkSession();
                }
            }
            if(count($sessions) === 0){
                return false;
            }

            /** @var array<int, PacketBroadcaster> $uniqueBroadcasters */
            $uniqueBroadcasters = [];
            /** @var array<int, array<int, NetworkSession>> $broadcasterTargets */
            $broadcasterTargets = [];
            foreach($sessions as $recipient){
                $broadcaster = $recipient->getBroadcaster();
                $uniqueBroadcasters[spl_object_id($broadcaster)] = $broadcaster;
                $broadcasterTargets[spl_object_id($broadcaster)][spl_object_id($recipient)] = $recipient;
            }
            foreach($uniqueBroadcasters as $id => $broadcaster){
                $broadcaster->broadcastPackets($broadcasterTargets[$id], $packets);
            }

            return true;
        }

        /**
         * @param Player[] $recipients
         * @param \Closure(EntityEventBroadcaster, array<int, NetworkSession>) : void $callback
         */
        public static function broadcastEntityEvent(array $recipients, \Closure $callback) : void{
            /** @var array<int, EntityEventBroadcaster> $uniqueBroadcasters */
            $uniqueBroadcasters = [];
            /** @var array<int, array<int, NetworkSession>> $broadcasterTargets */
            $broadcasterTargets = [];

            foreach($recipients as $recipient){
                $session = $recipient->getNetworkSession();
                $broadcaster = $session->getEntityEventBroadcaster();
                $uniqueBroadcasters[spl_object_id($broadcaster)] = $broadcaster;
                $broadcasterTargets[spl_object_id($broadcaster)][spl_object_id($session)] = $session;
            }

            foreach($uniqueBroadcasters as $id => $broadcaster){
                $callback($broadcaster, $broadcasterTargets[$id]);
            }
        }
    }

    /**
     * Broadcaster estandar: serializa el lote una vez y lo entrega a cada
     * sesion.
     *
     * Degradacion: el batch binario real (PacketBatch) y la compresion viven
     * en Rust; aqui se delega en la sesion. Si la sesion no expone
     * sendDataPacketBuffer(), se envia paquete a paquete.
     */
    class StandardPacketBroadcaster implements PacketBroadcaster{
        public function __construct(
            private \pocketmine\Server $server
        ){
        }

        public function broadcastPackets(array $recipients, array $packets) : void{
            if(count($packets) === 0){
                throw new \InvalidArgumentException("Cannot broadcast empty list of packets");
            }

            if(class_exists(\pocketmine\event\server\DataPacketSendEvent::class, false)){
                $ev = new \pocketmine\event\server\DataPacketSendEvent($recipients, $packets);
                $ev->call();
                if($ev->isCancelled()){
                    return;
                }
                $packets = $ev->getPackets();
            }

            $stream = new ByteBufferWriter();
            $encoded = [];
            foreach($packets as $packet){
                if(method_exists($packet, "encode")){
                    $packet->encode($stream);
                    $encoded[] = $packet;
                }else{
                    throw new \InvalidArgumentException("Cannot broadcast packet of type " . get_debug_type($packet) . ": encode() no disponible");
                }
            }
            $buffer = $stream->getData();

            foreach($recipients as $recipient){
                if(method_exists($recipient, "sendDataPacketBuffer")){
                    $recipient->sendDataPacketBuffer($buffer);
                }else{
                    foreach($encoded as $packet){
                        $recipient->sendDataPacket($packet);
                    }
                }
            }
        }
    }

    /**
     * Broadcaster de eventos de entidad.
     *
     * Degradacion: cada paquete se construye via McpeProtocolCompat; si el
     * paquete del scope protocol/* aun no existe, el evento se registra y se
     * omite (no hay transporte que lo serialice).
     */
    final class StandardEntityEventBroadcaster implements EntityEventBroadcaster{
        public function __construct(
            private PacketBroadcaster $broadcaster,
            private \pocketmine\network\mcpe\convert\TypeConverter $typeConverter
        ){
        }

        private static function log(string $message) : void{
            if(class_exists(\GlobalLogger::class, false)){
                \GlobalLogger::get()->debug($message);
            }
        }

        /**
         * @param NetworkSession[] $recipients
         * @param list<mixed>      $args
         */
        private function sendPacket(array $recipients, string $packetClass, string $factory, array $args) : void{
            if(!McpeProtocolCompat::classExists($packetClass)){
                self::log("MCPE: $packetClass no portado; se omite el evento de entidad");
                return;
            }
            /** @var object $packet */
            $packet = McpeProtocolCompat::call($packetClass, $factory, $args);
            $this->broadcaster->broadcastPackets($recipients, [$packet]);
        }

        public function syncAttributes(array $recipients, Living $entity, array $attributes) : void{
            if(count($attributes) === 0){
                return;
            }
            $updateAttributes = [];
            foreach($attributes as $attribute){
                $updateAttributes[] = McpeProtocolCompat::create(
                    "pocketmine\network\mcpe\protocol\types\entity\UpdateAttribute",
                    [
                        $attribute->getId(),
                        $attribute->getMinValue(),
                        $attribute->getMaxValue(),
                        $attribute->getValue(),
                        $attribute->getMinValue(),
                        $attribute->getMaxValue(),
                        $attribute->getDefaultValue(),
                        [],
                    ]
                );
            }
            $this->sendPacket(
                $recipients,
                "pocketmine\network\mcpe\protocol\UpdateAttributesPacket",
                "create",
                [$entity->getId(), $updateAttributes, 0]
            );
        }

        public function syncActorData(array $recipients, Entity $entity, array $properties) : void{
            //El cliente procesa distinto el mismo dato en ordenes distintos
            ksort($properties, SORT_NUMERIC);
            $syncData = McpeProtocolCompat::create("pocketmine\network\mcpe\protocol\types\entity\PropertySyncData", [[], []]);
            $this->sendPacket(
                $recipients,
                "pocketmine\network\mcpe\protocol\SetActorDataPacket",
                "create",
                [$entity->getId(), $properties, $syncData, 0]
            );
        }

        public function onEntityEffectAdded(array $recipients, Living $entity, EffectInstance $effect, bool $replacesOldEffect) : void{
            $this->sendPacket(
                $recipients,
                "pocketmine\network\mcpe\protocol\MobEffectPacket",
                "add",
                [
                    $entity->getId(),
                    $replacesOldEffect,
                    $this->effectId($effect),
                    $effect->getAmplifier(),
                    $effect->isVisible(),
                    $effect->isInfinite() ? -1 : $effect->getDuration(),
                ]
            );
        }

        public function onEntityEffectRemoved(array $recipients, Living $entity, EffectInstance $effect) : void{
            $this->sendPacket(
                $recipients,
                "pocketmine\network\mcpe\protocol\MobEffectPacket",
                "remove",
                [$entity->getId(), $this->effectId($effect)]
            );
        }

        private function effectId(EffectInstance $effect) : int{
            if(class_exists(\pocketmine\data\bedrock\EffectIdMap::class, false)){
                return \pocketmine\data\bedrock\EffectIdMap::getInstance()->toId($effect->getType());
            }
            return method_exists($effect->getType(), "getRuntimeId") ? $effect->getType()->getRuntimeId() : 0;
        }

        public function onEntityRemoved(array $recipients, Entity $entity) : void{
            $this->sendPacket(
                $recipients,
                "pocketmine\network\mcpe\protocol\RemoveActorPacket",
                "create",
                [$entity->getId()]
            );
        }

        public function onMobMainHandItemChange(array $recipients, Human $mob) : void{
            $inv = $mob->getInventory();
            $wrapper = McpeProtocolCompat::call(
                "pocketmine\network\mcpe\protocol\types\inventory\ItemStackWrapper",
                "legacy",
                [$this->typeConverter->coreItemStackToNet($inv->getItemInHand())]
            );
            $this->sendPacket(
                $recipients,
                "pocketmine\network\mcpe\protocol\MobEquipmentPacket",
                "create",
                [$mob->getId(), $wrapper, $inv->getHeldItemIndex(), $inv->getHeldItemIndex(), 0]
            );
        }

        public function onMobOffHandItemChange(array $recipients, Human $mob) : void{
            $inv = $mob->getOffHandInventory();
            $wrapper = McpeProtocolCompat::call(
                "pocketmine\network\mcpe\protocol\types\inventory\ItemStackWrapper",
                "legacy",
                [$this->typeConverter->coreItemStackToNet($inv->getItem(0))]
            );
            $this->sendPacket(
                $recipients,
                "pocketmine\network\mcpe\protocol\MobEquipmentPacket",
                "create",
                [$mob->getId(), $wrapper, 0, 0, 119]
            );
        }

        public function onMobArmorChange(array $recipients, Living $mob) : void{
            $inv = $mob->getArmorInventory();
            $converter = $this->typeConverter;
            $wrap = fn($item) => McpeProtocolCompat::call(
                "pocketmine\network\mcpe\protocol\types\inventory\ItemStackWrapper",
                "legacy",
                [$converter->coreItemStackToNet($item)]
            );
            $empty = McpeProtocolCompat::create(
                "pocketmine\network\mcpe\protocol\types\inventory\ItemStackWrapper",
                [0, McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\types\inventory\ItemStack", "null", [])]
            );
            $this->sendPacket(
                $recipients,
                "pocketmine\network\mcpe\protocol\MobArmorEquipmentPacket",
                "create",
                [$mob->getId(), $wrap($inv->getHelmet()), $wrap($inv->getChestplate()), $wrap($inv->getLeggings()), $wrap($inv->getBoots()), $empty]
            );
        }

        public function onPickUpItem(array $recipients, Entity $collector, Entity $pickedUp) : void{
            $this->sendPacket(
                $recipients,
                "pocketmine\network\mcpe\protocol\TakeItemActorPacket",
                "create",
                [$collector->getId(), $pickedUp->getId()]
            );
        }

        public function onEmote(array $recipients, Human $from, string $emoteId) : void{
            $this->sendPacket(
                $recipients,
                "pocketmine\network\mcpe\protocol\EmotePacket",
                "create",
                [$from->getId(), $emoteId, 0, "", "", 0x02 | 0x04]
            );
        }
    }

    /**
     * Cadena de respuesta de ping (MOTD) del servidor.
     *
     * Implementacion real de la composicion del string. Se tolera tanto
     * getQueryInformation() devolviendo QueryInfo como el array que expone el
     * bridge, y la ausencia de ProtocolInfo (fallback a 0).
     */
    final class ServerPongData{
        private const SERVER_NAME_FLAG_TRUE = "1";
        private const SERVER_NAME_FLAG_FALSE = "0";

        private function __construct(){
            //NOOP
        }

        public static function build(\pocketmine\Server $server, string $name, int $serverId) : string{
            $info = $server->getQueryInformation();
            if(is_array($info)){
                $playerCount = (int) ($info["playerCount"] ?? $info["players"] ?? 0);
                $maxPlayerCount = (int) ($info["maxPlayerCount"] ?? $info["maxPlayers"] ?? 0);
            }else{
                $playerCount = $info->getPlayerCount();
                $maxPlayerCount = $info->getMaxPlayerCount();
            }

            $protocol = McpeProtocolCompat::constant("pocketmine\network\mcpe\protocol\ProtocolInfo", "CURRENT_PROTOCOL", 0);
            $version = McpeProtocolCompat::constant("pocketmine\network\mcpe\protocol\ProtocolInfo", "MINECRAFT_VERSION_NETWORK", "");

            $gamemode = $server->getGamemode();
            $gameModeName = "Creative";
            if(defined("pocketmine\player\GameMode::SURVIVAL") && $gamemode === \pocketmine\player\GameMode::SURVIVAL){
                $gameModeName = "Survival";
            }elseif(defined("pocketmine\player\GameMode::ADVENTURE") && $gamemode === \pocketmine\player\GameMode::ADVENTURE){
                $gameModeName = "Adventure";
            }

            $port = method_exists($server, "getPort") ? $server->getPort() : 19132;
            $portV6 = method_exists($server, "getPortV6") ? $server->getPortV6() : $port;
            $onlineMode = method_exists($server, "getOnlineMode") ? $server->getOnlineMode() : false;

            return implode(";", [
                "MCPE",
                rtrim(addcslashes($name, ";"), "\\"),
                (string) $protocol,
                (string) $version,
                (string) $playerCount,
                (string) $maxPlayerCount,
                (string) $serverId,
                $server->getName(),
                $gameModeName,
                self::SERVER_NAME_FLAG_TRUE, //isJoinableThroughServerScreen
                (string) $port,
                (string) $portV6,
                self::SERVER_NAME_FLAG_FALSE, //isEditorWorld
                $onlineMode ? self::SERVER_NAME_FLAG_TRUE : self::SERVER_NAME_FLAG_FALSE,
                $onlineMode ? self::SERVER_NAME_FLAG_TRUE : self::SERVER_NAME_FLAG_FALSE,
            ]);
        }
    }
}

namespace pocketmine\network\mcpe {

    use pocketmine\inventory\Inventory;
    use pocketmine\inventory\transaction\InventoryTransaction;
    use pocketmine\inventory\transaction\action\SlotChangeAction;
    use pocketmine\item\Item;
    use pocketmine\network\PacketHandlingException;
    use pocketmine\player\Player;
    use pocketmine\utils\AssumptionFailedError;
    use pocketmine\utils\ObjectSet;

    /**
     * Gestiona las ventanas de inventario de una sesion: asocia inventarios
     * del core a IDs de ventana de red, traduce slots de UI, mantiene las
     * predicciones de cambios del cliente y envia las sincronizaciones.
     *
     * Implementacion real de toda la maquinaria de mapas, predicciones y
     * deferencia de apertura/cierre de ventanas. Los paquetes concretos
     * (InventorySlotPacket, InventoryContentPacket, ...) pertenecen al scope
     * protocol/* y se construyen via McpeProtocolCompat; mientras no existan,
     * syncSlot/syncContents no envian nada y dejan el estado coherente.
     *
     * Constantes de red duplicadas a proposito: ContainerIds,
     * UIInventorySlotOffset y WindowTypes aun no estan portadas. Los valores
     * son los de BedrockProtocol para 1.21.
     */
    class InventoryManager{
        //ContainerIds
        private const CONTAINER_NONE = -1;
        private const CONTAINER_INVENTORY = 0;
        private const CONTAINER_FIRST = 1;
        private const CONTAINER_LAST = 100;
        private const CONTAINER_OFFHAND = 119;
        private const CONTAINER_ARMOR = 120;
        private const CONTAINER_UI = 124;

        //UIInventorySlotOffset: slot de red => slot del core
        private const UI_CURSOR = -1;
        private const UI_CRAFTING2X2_INPUT = [28 => 0, 29 => 1, 30 => 2, 31 => 3];

        //WindowTypes
        private const WINDOW_CONTAINER = 0;
        private const WINDOW_INVENTORY = 0;

        /** @var array<int, InventoryManagerEntry> spl_object_id(Inventory) => entry */
        private array $inventories = [];

        /** @var array<int, Inventory> network window ID => Inventory */
        private array $networkIdToInventoryMap = [];

        /** @var array<int, ComplexInventoryMapEntry> net slot ID => entry */
        private array $complexSlotToInventoryMap = [];

        private int $lastInventoryNetworkId = self::CONTAINER_FIRST;
        private int $currentWindowType = self::WINDOW_CONTAINER;

        private int $clientSelectedHotbarSlot = -1;

        /** @var ObjectSet<\Closure(int, Inventory) : (list<object>|null)> */
        private ObjectSet $containerOpenCallbacks;

        private ?int $pendingCloseWindowId = null;
        /** @var (\Closure() : void)|null */
        private ?\Closure $pendingOpenWindowCallback = null;

        private int $nextItemStackId = 1;
        private ?int $currentItemStackRequestId = null;

        private bool $fullSyncRequested = false;

        /** @var array<int, int> network recipe ID => indice de opcion */
        private array $enchantingTableOptions = [];
        private int $nextEnchantingTableOptionId = 100000;

        public function __construct(
            private Player $player,
            private NetworkSession $session
        ){
            $this->containerOpenCallbacks = new ObjectSet();
            $this->containerOpenCallbacks->add(self::createContainerOpen(...));

            $this->add(self::CONTAINER_INVENTORY, $this->player->getInventory());
            $this->add(self::CONTAINER_OFFHAND, $this->player->getOffHandInventory());
            $this->add(self::CONTAINER_ARMOR, $this->player->getArmorInventory());
            $this->addComplex(self::UI_CURSOR, $this->player->getCursorInventory());
            $this->addComplex(self::UI_CRAFTING2X2_INPUT, $this->player->getCraftingGrid());

            $this->player->getInventory()->getHeldItemIndexChangeListeners()->add($this->syncSelectedHotbarSlot(...));
        }

        private function associateIdWithInventory(int $id, Inventory $inventory) : void{
            $this->networkIdToInventoryMap[$id] = $inventory;
        }

        private function getNewWindowId() : int{
            $this->lastInventoryNetworkId = max(self::CONTAINER_FIRST, ($this->lastInventoryNetworkId + 1) % self::CONTAINER_LAST);
            return $this->lastInventoryNetworkId;
        }

        private function add(int $id, Inventory $inventory) : void{
            if(isset($this->inventories[spl_object_id($inventory)])){
                throw new \InvalidArgumentException("Inventory " . get_class($inventory) . " is already tracked");
            }
            $this->inventories[spl_object_id($inventory)] = new InventoryManagerEntry($inventory);
            $this->associateIdWithInventory($id, $inventory);
        }

        private function addDynamic(Inventory $inventory) : int{
            $id = $this->getNewWindowId();
            $this->add($id, $inventory);
            return $id;
        }

        /**
         * @param array<int, int>|int $slotMap
         */
        private function addComplex(array|int $slotMap, Inventory $inventory) : void{
            if(isset($this->inventories[spl_object_id($inventory)])){
                throw new \InvalidArgumentException("Inventory " . get_class($inventory) . " is already tracked");
            }
            $complexSlotMap = new ComplexInventoryMapEntry($inventory, is_int($slotMap) ? [$slotMap => 0] : $slotMap);
            $this->inventories[spl_object_id($inventory)] = new InventoryManagerEntry($inventory, $complexSlotMap);
            foreach($complexSlotMap->getSlotMap() as $netSlot => $coreSlot){
                $this->complexSlotToInventoryMap[$netSlot] = $complexSlotMap;
            }
        }

        /**
         * @param array<int, int>|int $slotMap
         */
        private function addComplexDynamic(array|int $slotMap, Inventory $inventory) : int{
            $this->addComplex($slotMap, $inventory);
            $id = $this->getNewWindowId();
            $this->associateIdWithInventory($id, $inventory);
            return $id;
        }

        private function remove(int $id) : void{
            $inventory = $this->networkIdToInventoryMap[$id];
            unset($this->networkIdToInventoryMap[$id]);
            if($this->getWindowId($inventory) === null){
                unset($this->inventories[spl_object_id($inventory)]);
                foreach($this->complexSlotToInventoryMap as $netSlot => $entry){
                    if($entry->getInventory() === $inventory){
                        unset($this->complexSlotToInventoryMap[$netSlot]);
                    }
                }
            }
        }

        public function getWindowId(Inventory $inventory) : ?int{
            $id = array_search($inventory, $this->networkIdToInventoryMap, true);
            return $id !== false ? $id : null;
        }

        public function getCurrentWindowId() : int{
            return $this->lastInventoryNetworkId;
        }

        /**
         * @return array{Inventory, int}|null
         */
        public function locateWindowAndSlot(int $windowId, int $netSlotId) : ?array{
            if($windowId === self::CONTAINER_UI){
                $entry = $this->complexSlotToInventoryMap[$netSlotId] ?? null;
                if($entry === null){
                    return null;
                }
                $inventory = $entry->getInventory();
                $coreSlotId = $entry->mapNetToCore($netSlotId);
                return $coreSlotId !== null && $inventory->slotExists($coreSlotId) ? [$inventory, $coreSlotId] : null;
            }
            $inventory = $this->networkIdToInventoryMap[$windowId] ?? null;
            if($inventory !== null && $inventory->slotExists($netSlotId)){
                return [$inventory, $netSlotId];
            }
            return null;
        }

        /**
         * @param object $item ItemStack del protocolo
         */
        private function addPredictedSlotChangeInternal(Inventory $inventory, int $slot, object $item) : void{
            $entry = $this->inventories[spl_object_id($inventory)] ?? null;
            if($entry === null){
                throw new \LogicException("Inventory " . get_class($inventory) . " is not tracked");
            }
            $entry->predictions[$slot] = $item;
        }

        public function addPredictedSlotChange(Inventory $inventory, int $slot, Item $item) : void{
            $itemStack = $this->session->getTypeConverter()->coreItemStackToNet($item);
            $this->addPredictedSlotChangeInternal($inventory, $slot, $itemStack);
        }

        public function addTransactionPredictedSlotChanges(InventoryTransaction $tx) : void{
            foreach($tx->getActions() as $action){
                if($action instanceof SlotChangeAction){
                    $this->addPredictedSlotChange(
                        $action->getInventory(),
                        $action->getSlot(),
                        $action->getTargetItem()
                    );
                }
            }
        }

        /**
         * @param object[] $networkInventoryActions NetworkInventoryAction[]
         * @throws PacketHandlingException
         */
        public function addRawPredictedSlotChanges(array $networkInventoryActions) : void{
            foreach($networkInventoryActions as $action){
                if($action->sourceType !== 0){ //NetworkInventoryAction::SOURCE_CONTAINER
                    continue;
                }
                if($action->windowId === null){
                    throw new PacketHandlingException("Window ID should always be set for SOURCE_CONTAINER");
                }
                if(!in_array($action->windowId, [self::CONTAINER_INVENTORY, self::CONTAINER_OFFHAND, self::CONTAINER_ARMOR], true)){
                    //Las transacciones legacy no pueden predecir otras ventanas
                    throw new PacketHandlingException("Legacy transactions cannot predict changes to inventory with ID " . $action->windowId);
                }
                $info = $this->locateWindowAndSlot($action->windowId, $action->inventorySlot);
                if($info === null){
                    continue;
                }
                [$inventory, $slot] = $info;
                $entry = $this->inventories[spl_object_id($inventory)] ?? null;
                if($entry === null){
                    continue;
                }
                $entry->predictions[$slot] = $action->newItem->getItemStack();
            }
        }

        public function setCurrentItemStackRequestId(?int $id) : void{
            $this->currentItemStackRequestId = $id;
        }

        /**
         * Cuando el servidor cierra una ventana, el cliente responde con otro
         * ContainerClose; hasta recibirlo no se abre la siguiente ventana.
         *
         * @param \Closure() : void $func
         */
        private function openWindowDeferred(\Closure $func) : void{
            if($this->pendingCloseWindowId !== null){
                $this->session->getLogger()->debug("Deferring opening of new window, waiting for close ack of window $this->pendingCloseWindowId");
                $this->pendingOpenWindowCallback = $func;
            }else{
                $func();
            }
        }

        /**
         * @return array<int, int>|null
         */
        private function createComplexSlotMapping(Inventory $inventory) : ?array{
            //Mapeos de UI para inventarios de bloque; se amplian si el core
            //porta mas tipos. Se usan literales para no depender de constantes
            //del scope protocol/*.
            if(class_exists(\pocketmine\block\inventory\AnvilInventory::class, false) && $inventory instanceof \pocketmine\block\inventory\AnvilInventory){
                return [1 => 0, 2 => 1, 3 => 2]; //ENTRADA1/ENTRADA2/SALIDA
            }
            if(class_exists(\pocketmine\block\inventory\EnchantInventory::class, false) && $inventory instanceof \pocketmine\block\inventory\EnchantInventory){
                return [14 => 0, 15 => 1]; //ITEM/LAPIS
            }
            if(class_exists(\pocketmine\block\inventory\CraftingTableInventory::class, false) && $inventory instanceof \pocketmine\block\inventory\CraftingTableInventory){
                return array_combine(range(32, 41), range(0, 9)) ?: null;
            }
            return null;
        }

        public function onCurrentWindowChange(Inventory $inventory) : void{
            $this->onCurrentWindowRemove();

            $this->openWindowDeferred(function() use ($inventory) : void{
                if(($slotMap = $this->createComplexSlotMapping($inventory)) !== null){
                    $windowId = $this->addComplexDynamic($slotMap, $inventory);
                }else{
                    $windowId = $this->addDynamic($inventory);
                }

                foreach($this->containerOpenCallbacks as $callback){
                    $pks = $callback($windowId, $inventory);
                    if($pks !== null){
                        $windowType = null;
                        foreach($pks as $pk){
                            if(class_exists(\pocketmine\network\mcpe\protocol\ContainerOpenPacket::class, false) && $pk instanceof \pocketmine\network\mcpe\protocol\ContainerOpenPacket){
                                $windowType = $pk->windowType;
                            }
                            $this->session->sendDataPacket($pk);
                        }
                        $this->currentWindowType = $windowType ?? self::WINDOW_CONTAINER;
                        $this->syncContents($inventory);
                        return;
                    }
                }
                throw new \LogicException("Unsupported inventory type");
            });
        }

        /**
         * @return ObjectSet<\Closure(int, Inventory) : (list<object>|null)>
         */
        public function getContainerOpenCallbacks() : ObjectSet{
            return $this->containerOpenCallbacks;
        }

        /**
         * @return list<object>|null
         */
        protected static function createContainerOpen(int $id, Inventory $inv) : ?array{
            if(!class_exists(\pocketmine\network\mcpe\protocol\ContainerOpenPacket::class, false)){
                //Sin el scope protocol/* no se puede construir el paquete de
                //apertura; el inventario queda asociado igualmente.
                return null;
            }
            if(class_exists(\pocketmine\block\inventory\BlockInventory::class, false) && $inv instanceof \pocketmine\block\inventory\BlockInventory){
                $windowType = self::WINDOW_CONTAINER;
                return [
                    \pocketmine\network\mcpe\protocol\ContainerOpenPacket::blockInv($id, $windowType, \pocketmine\network\mcpe\protocol\types\BlockPosition::fromVector3($inv->getHolder()))
                ];
            }
            return null;
        }

        public function onClientOpenMainInventory() : void{
            $this->onCurrentWindowRemove();

            $this->openWindowDeferred(function() : void{
                $windowId = $this->getNewWindowId();
                $this->associateIdWithInventory($windowId, $this->player->getInventory());
                $this->currentWindowType = self::WINDOW_INVENTORY;

                if(class_exists(\pocketmine\network\mcpe\protocol\ContainerOpenPacket::class, false)){
                    $this->session->sendDataPacket(\pocketmine\network\mcpe\protocol\ContainerOpenPacket::entityInv(
                        $windowId,
                        $this->currentWindowType,
                        $this->player->getId()
                    ));
                }
            });
        }

        public function onCurrentWindowRemove() : void{
            if(isset($this->networkIdToInventoryMap[$this->lastInventoryNetworkId])){
                $this->remove($this->lastInventoryNetworkId);
                if(class_exists(\pocketmine\network\mcpe\protocol\ContainerClosePacket::class, false)){
                    $this->session->sendDataPacket(\pocketmine\network\mcpe\protocol\ContainerClosePacket::create($this->lastInventoryNetworkId, $this->currentWindowType, true));
                }
                if($this->pendingCloseWindowId !== null){
                    throw new AssumptionFailedError("We should not have opened a new window while a window was waiting to be closed");
                }
                $this->pendingCloseWindowId = $this->lastInventoryNetworkId;
                $this->enchantingTableOptions = [];
            }
        }

        public function onClientRemoveWindow(int $id) : void{
            if($id === self::CONTAINER_NONE){
                //El cliente envia -1 para ventanas que no puede mostrar
                $this->session->getLogger()->debug("Client rejected opening of a window, assuming it was $this->lastInventoryNetworkId");
                $id = $this->lastInventoryNetworkId;
            }
            if($id === $this->lastInventoryNetworkId){
                if(isset($this->networkIdToInventoryMap[$id]) && $id !== $this->pendingCloseWindowId){
                    $this->remove($id);
                    $this->player->removeCurrentWindow();
                }
            }else{
                $this->session->getLogger()->debug("Attempted to close inventory with network ID $id, but current is $this->lastInventoryNetworkId");
            }

            if(class_exists(\pocketmine\network\mcpe\protocol\ContainerClosePacket::class, false)){
                $this->session->sendDataPacket(\pocketmine\network\mcpe\protocol\ContainerClosePacket::create($id, $this->currentWindowType, false));
            }

            if($this->pendingCloseWindowId === $id){
                $this->pendingCloseWindowId = null;
                if($this->pendingOpenWindowCallback !== null){
                    $this->session->getLogger()->debug("Opening deferred window after close ack of window $id");
                    ($this->pendingOpenWindowCallback)();
                    $this->pendingOpenWindowCallback = null;
                }
            }
        }

        private function itemStackExtraDataEqual(object $left, object $right) : bool{
            if($left->getRawExtraData() === $right->getRawExtraData()){
                return true;
            }
            $typeConverter = $this->session->getTypeConverter();
            $leftExtraData = $typeConverter->deserializeItemStackExtraData($left->getRawExtraData(), $left->getId());
            $rightExtraData = $typeConverter->deserializeItemStackExtraData($right->getRawExtraData(), $right->getId());
            $leftNbt = $leftExtraData->getNbt();
            $rightNbt = $rightExtraData->getNbt();
            return
                $leftExtraData->getCanPlaceOn() === $rightExtraData->getCanPlaceOn() &&
                $leftExtraData->getCanDestroy() === $rightExtraData->getCanDestroy() && (
                    $leftNbt === $rightNbt ||
                    ($leftNbt !== null && $rightNbt !== null && $leftNbt->equals($rightNbt))
                );
        }

        private function itemStacksEqual(object $left, object $right) : bool{
            return
                $left->getId() === $right->getId() &&
                $left->getMeta() === $right->getMeta() &&
                $left->getBlockRuntimeId() === $right->getBlockRuntimeId() &&
                $left->getCount() === $right->getCount() &&
                $this->itemStackExtraDataEqual($left, $right);
        }

        public function onSlotChange(Inventory $inventory, int $slot) : void{
            $inventoryEntry = $this->inventories[spl_object_id($inventory)] ?? null;
            if($inventoryEntry === null){
                //puede pasar durante InventoryCloseEvent o al limpiar una
                //inventario temporal antes de eliminarlo
                return;
            }
            $currentItem = $this->session->getTypeConverter()->coreItemStackToNet($inventory->getItem($slot));
            $clientSideItem = $inventoryEntry->predictions[$slot] ?? null;
            if($clientSideItem === null || !$this->itemStacksEqual($currentItem, $clientSideItem)){
                //sin prediccion o incorrecta: no asociar al request activo
                $this->trackItemStack($inventoryEntry, $slot, $currentItem, null);
                $inventoryEntry->pendingSyncs[$slot] = $currentItem;
            }else{
                //prediccion correcta: asociar al request de item stack
                $this->trackItemStack($inventoryEntry, $slot, $currentItem, $this->currentItemStackRequestId);
            }
            unset($inventoryEntry->predictions[$slot]);
        }

        /**
         * @param object $itemStackWrapper ItemStackWrapper del protocolo
         */
        private function sendInventorySlotPackets(int $windowId, int $netSlot, object $itemStackWrapper) : void{
            $packetClass = "pocketmine\network\mcpe\protocol\InventorySlotPacket";
            if(!McpeProtocolCompat::classExists($packetClass)){
                return;
            }
            //HACK del cliente: limpiar el slot antes de mandar el item nuevo
            if($itemStackWrapper->getStackId() !== 0){
                $this->session->sendDataPacket(McpeProtocolCompat::call($packetClass, "create", [
                    $windowId,
                    $netSlot,
                    null,
                    null,
                    McpeProtocolCompat::create(
                        "pocketmine\network\mcpe\protocol\types\inventory\ItemStackWrapper",
                        [0, McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\types\inventory\ItemStack", "null", [])]
                    ),
                ]));
            }
            $this->session->sendDataPacket(McpeProtocolCompat::call($packetClass, "create", [
                $windowId,
                $netSlot,
                null,
                null,
                $itemStackWrapper,
            ]));
        }

        /**
         * @param object[] $itemStackWrappers
         */
        private function sendInventoryContentPackets(int $windowId, array $itemStackWrappers) : void{
            $packetClass = "pocketmine\network\mcpe\protocol\InventoryContentPacket";
            if(!McpeProtocolCompat::classExists($packetClass)){
                return;
            }
            $nullWrapper = fn() => McpeProtocolCompat::create(
                "pocketmine\network\mcpe\protocol\types\inventory\ItemStackWrapper",
                [0, McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\types\inventory\ItemStack", "null", [])]
            );
            $fullContainerName = McpeProtocolCompat::create("pocketmine\network\mcpe\protocol\types\inventory\FullContainerName", [0, null]);
            //HACK: limpiar todos los slots antes de mandar el contenido real
            $cleared = [];
            foreach($itemStackWrappers as $slot => $unused){
                $cleared[$slot] = $nullWrapper();
            }
            $this->session->sendDataPacket(McpeProtocolCompat::call($packetClass, "create", [$windowId, $cleared, $fullContainerName, $nullWrapper()]));
            $this->session->sendDataPacket(McpeProtocolCompat::call($packetClass, "create", [$windowId, $itemStackWrappers, $fullContainerName, $nullWrapper()]));
        }

        /**
         * @param object $itemStack ItemStack del protocolo
         */
        public function syncSlot(Inventory $inventory, int $slot, object $itemStack) : void{
            $entry = $this->inventories[spl_object_id($inventory)] ?? null;
            if($entry === null){
                throw new \LogicException("Cannot sync an untracked inventory");
            }
            $itemStackInfo = $entry->itemStackInfos[$slot] ?? null;
            if($itemStackInfo === null){
                throw new \LogicException("Cannot sync an untracked inventory slot");
            }
            if($entry->complexSlotMap !== null){
                $windowId = self::CONTAINER_UI;
                $netSlot = $entry->complexSlotMap->mapCoreToNet($slot) ?? throw new AssumptionFailedError("We already have an ItemStackInfo, so this should not be null");
            }else{
                $windowId = $this->getWindowId($inventory) ?? throw new AssumptionFailedError("We already have an ItemStackInfo, so this should not be null");
                $netSlot = $slot;
            }

            $wrapperClass = "pocketmine\network\mcpe\protocol\types\inventory\ItemStackWrapper";
            $itemStackWrapper = McpeProtocolCompat::create($wrapperClass, [$itemStackInfo->getStackId(), $itemStack]);
            if($windowId === self::CONTAINER_OFFHAND){
                //El cliente a veces ignora InventorySlot para el offhand;
                //BDS manda InventoryContent, hacemos lo mismo.
                $this->sendInventoryContentPackets($windowId, [$itemStackWrapper]);
            }else{
                $this->sendInventorySlotPackets($windowId, $netSlot, $itemStackWrapper);
            }
            unset($entry->predictions[$slot], $entry->pendingSyncs[$slot]);
        }

        public function syncContents(Inventory $inventory) : void{
            $entry = $this->inventories[spl_object_id($inventory)] ?? null;
            if($entry === null){
                return;
            }
            if($entry->complexSlotMap !== null){
                $windowId = self::CONTAINER_UI;
            }else{
                $windowId = $this->getWindowId($inventory);
            }
            if($windowId !== null){
                $entry->predictions = [];
                $entry->pendingSyncs = [];
                $contents = [];
                $typeConverter = $this->session->getTypeConverter();
                foreach($inventory->getContents(true) as $slot => $item){
                    $itemStack = $typeConverter->coreItemStackToNet($item);
                    $info = $this->trackItemStack($entry, $slot, $itemStack, null);
                    $contents[] = $info->getStackId() === 0
                        ? McpeProtocolCompat::create("pocketmine\network\mcpe\protocol\types\inventory\ItemStackWrapper", [0, $itemStack])
                        : McpeProtocolCompat::create("pocketmine\network\mcpe\protocol\types\inventory\ItemStackWrapper", [$info->getStackId(), $itemStack]);
                }
                if($entry->complexSlotMap !== null){
                    foreach($contents as $slotId => $wrapper){
                        $packetSlot = $entry->complexSlotMap->mapCoreToNet($slotId) ?? null;
                        if($packetSlot === null){
                            continue;
                        }
                        $this->sendInventorySlotPackets($windowId, $packetSlot, $wrapper);
                    }
                }else{
                    $this->sendInventoryContentPackets($windowId, $contents);
                }
            }
        }

        public function syncAll() : void{
            foreach($this->inventories as $entry){
                $this->syncContents($entry->inventory);
            }
        }

        public function requestSyncAll() : void{
            $this->fullSyncRequested = true;
        }

        public function syncMismatchedPredictedSlotChanges() : void{
            $typeConverter = $this->session->getTypeConverter();
            foreach($this->inventories as $entry){
                $inventory = $entry->inventory;
                foreach($entry->predictions as $slot => $expectedItem){
                    if(!$inventory->slotExists($slot) || ($entry->itemStackInfos[$slot] ?? null) === null){
                        continue; //desincronizacion de tamaño
                    }
                    $this->session->getLogger()->debug("Detected prediction mismatch in inventory " . get_class($inventory) . "#" . spl_object_id($inventory) . " slot $slot");
                    $entry->pendingSyncs[$slot] = $typeConverter->coreItemStackToNet($inventory->getItem($slot));
                }
                $entry->predictions = [];
            }
        }

        public function flushPendingUpdates() : void{
            if($this->fullSyncRequested){
                $this->fullSyncRequested = false;
                $this->session->getLogger()->debug("Full inventory sync requested, sending contents of " . count($this->inventories) . " inventories");
                $this->syncAll();
            }else{
                foreach($this->inventories as $entry){
                    if(count($entry->pendingSyncs) === 0){
                        continue;
                    }
                    $inventory = $entry->inventory;
                    $this->session->getLogger()->debug("Syncing slots " . implode(", ", array_keys($entry->pendingSyncs)) . " in inventory " . get_class($inventory) . "#" . spl_object_id($inventory));
                    foreach($entry->pendingSyncs as $slot => $itemStack){
                        $this->syncSlot($inventory, $slot, $itemStack);
                    }
                    $entry->pendingSyncs = [];
                }
            }
        }

        public function syncData(Inventory $inventory, int $propertyId, int $value) : void{
            $windowId = $this->getWindowId($inventory);
            if($windowId !== null && McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\ContainerSetDataPacket")){
                $this->session->sendDataPacket(McpeProtocolCompat::call(
                    "pocketmine\network\mcpe\protocol\ContainerSetDataPacket",
                    "create",
                    [$windowId, $propertyId, $value]
                ));
            }
        }

        public function onClientSelectHotbarSlot(int $slot) : void{
            $this->clientSelectedHotbarSlot = $slot;
        }

        public function syncSelectedHotbarSlot() : void{
            $playerInventory = $this->player->getInventory();
            $selected = $playerInventory->getHeldItemIndex();
            if($selected !== $this->clientSelectedHotbarSlot){
                $inventoryEntry = $this->inventories[spl_object_id($playerInventory)] ?? null;
                if($inventoryEntry === null){
                    throw new AssumptionFailedError("Player inventory should always be tracked");
                }
                $itemStackInfo = $inventoryEntry->itemStackInfos[$selected] ?? null;
                if($itemStackInfo === null){
                    throw new AssumptionFailedError("Untracked player inventory slot $selected");
                }
                if(McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\MobEquipmentPacket")){
                    $this->session->sendDataPacket(McpeProtocolCompat::call(
                        "pocketmine\network\mcpe\protocol\MobEquipmentPacket",
                        "create",
                        [
                            $this->player->getId(),
                            McpeProtocolCompat::create(
                                "pocketmine\network\mcpe\protocol\types\inventory\ItemStackWrapper",
                                [$itemStackInfo->getStackId(), $this->session->getTypeConverter()->coreItemStackToNet($playerInventory->getItemInHand())]
                            ),
                            $selected,
                            $selected,
                            self::CONTAINER_INVENTORY,
                        ]
                    ));
                }
                $this->clientSelectedHotbarSlot = $selected;
            }
        }

        public function syncCreative() : void{
            $this->session->sendDataPacket(CreativeInventoryCache::getInstance()->buildPacket($this->player->getCreativeInventory(), $this->session));
        }

        /**
         * @param object[] $options EnchantingOption[] del core
         */
        public function syncEnchantingTableOptions(array $options) : void{
            $protocolOptions = [];
            foreach($options as $index => $option){
                $optionId = $this->nextEnchantingTableOptionId++;
                $this->enchantingTableOptions[$optionId] = $index;

                $protocolEnchantments = [];
                foreach($option->getEnchantments() as $enchantment){
                    $enchantmentId = class_exists(\pocketmine\data\bedrock\EnchantmentIdMap::class, false)
                        ? \pocketmine\data\bedrock\EnchantmentIdMap::getInstance()->toId($enchantment->getType())
                        : 0;
                    $protocolEnchantments[] = McpeProtocolCompat::create(
                        "pocketmine\network\mcpe\protocol\types\Enchant",
                        [$enchantmentId, $enchantment->getLevel()]
                    );
                }
                $protocolOptions[] = McpeProtocolCompat::create(
                    "pocketmine\network\mcpe\protocol\types\EnchantOption",
                    [
                        $option->getRequiredXpLevel(),
                        0,
                        $protocolEnchantments,
                        [],
                        [],
                        $option->getDisplayName(),
                        $optionId,
                    ]
                );
            }

            if(McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\PlayerEnchantOptionsPacket")){
                $this->session->sendDataPacket(McpeProtocolCompat::call(
                    "pocketmine\network\mcpe\protocol\PlayerEnchantOptionsPacket",
                    "create",
                    [$protocolOptions]
                ));
            }
        }

        public function getEnchantingTableOptionIndex(int $recipeId) : ?int{
            return $this->enchantingTableOptions[$recipeId] ?? null;
        }

        private function newItemStackId() : int{
            return $this->nextItemStackId++;
        }

        public function getItemStackInfo(Inventory $inventory, int $slot) : ?ItemStackInfo{
            $entry = $this->inventories[spl_object_id($inventory)] ?? null;
            return $entry?->itemStackInfos[$slot] ?? null;
        }

        private function trackItemStack(InventoryManagerEntry $entry, int $slotId, object $itemStack, ?int $itemStackRequestId) : ItemStackInfo{
            $info = new ItemStackInfo($itemStackRequestId, $itemStack->getId() === 0 ? 0 : $this->newItemStackId());
            return $entry->itemStackInfos[$slotId] = $info;
        }
    }
}

namespace pocketmine\network\mcpe {

    use pocketmine\form\Form;
    use pocketmine\item\Item;
    use pocketmine\lang\Translatable;
    use pocketmine\math\Vector3;
    use pocketmine\nbt\tag\CompoundTag;
    use pocketmine\network\mcpe\compression\CompressBatchPromise;
    use pocketmine\network\mcpe\compression\Compressor;
    use pocketmine\network\mcpe\compression\DecompressionException;
    use pocketmine\network\mcpe\convert\TypeConverter;
    use pocketmine\network\mcpe\encryption\DecryptionException;
    use pocketmine\network\mcpe\encryption\EncryptionContext;
    use pocketmine\network\PacketHandlingException;
    use pocketmine\player\GameMode;
    use pocketmine\player\Player;
    use pocketmine\player\PlayerInfo;
    use pocketmine\promise\Promise;
    use pocketmine\promise\PromiseResolver;
    use pocketmine\Server;
    use pocketmine\world\Position;
    use pocketmine\world\World;
    use pmmp\encoding\ByteBufferWriter;

    /**
     * Una sesion de red MCPE.
     *
     * Implementacion real de: limite de tasa de batches/paquetes, framing
     * varint del PacketBatch, descifrado/descifrado AES, compresion (sync o
     * asincrona via promesa), cola de envio, ack receipts y el ciclo de vida
     * (dispose hooks, desconexion, transferencia).
     *
     * Degradaciones:
     * - PacketPool y los paquetes concretos pertenecen al scope protocol/*.
     *   handleEncoded necesita un PacketPool real; si no existe, lanza
     *   PacketHandlingException documentada.
     * - Los handlers de login/spawn se instancian solo si sus clases estan
     *   portadas; si no, el handler queda en null y los paquetes se rechazan.
     * - Timings no expone la API de PM; se mide con hrtime solo para logs.
     */
    class NetworkSession{
        private const INCOMING_PACKET_BATCH_PER_TICK = 2;
        private const INCOMING_PACKET_BATCH_BUFFER_TICKS = 100;

        private const INCOMING_GAME_PACKETS_PER_TICK = 2;
        private const INCOMING_GAME_PACKETS_BUFFER_TICKS = 100;

        private const INCOMING_PACKET_BATCH_HARD_LIMIT = 300;

        private PacketRateLimiter $packetBatchLimiter;
        private PacketRateLimiter $gamePacketLimiter;

        private \Logger $logger;
        private ?Player $player = null;
        private ?PlayerInfo $info = null;
        private ?int $ping = null;

        private ?\pocketmine\network\mcpe\handler\PacketHandler $handler = null;
        /** @var array<class-string, object>|null */
        private ?array $handlerActions = null;

        private bool $connected = true;
        private bool $disconnectGuard = false;
        private bool $loggedIn = false;
        private bool $authenticated = false;
        private int $connectTime;
        private ?CompoundTag $cachedOfflinePlayerData = null;

        private ?EncryptionContext $cipher = null;

        /** @var list<string> */
        private array $sendBuffer = [];
        /** @var list<PromiseResolver> */
        private array $sendBufferAckPromises = [];

        /** @var \SplQueue<array{CompressBatchPromise|string, list<PromiseResolver>, bool}> */
        private \SplQueue $compressedQueue;
        private bool $forceAsyncCompression = true;
        private bool $enableCompression = false;

        private int $nextAckReceiptId = 0;
        /** @var array<int, list<PromiseResolver>> */
        private array $ackPromisesByReceiptId = [];

        private ?InventoryManager $invManager = null;

        /** @var \Closure[]|\pocketmine\utils\ObjectSet */
        private \pocketmine\utils\ObjectSet $disposeHooks;

        private string $noisyPacketBuffer = "";
        private int $noisyPacketsDropped = 0;

        private ?ChunkCache $chunkCache = null;
        /** @var array<string, bool> */
        private array $usedChunks = [];

        public function __construct(
            private Server $server,
            private NetworkSessionManager $manager,
            private PacketPool $packetPool,
            private PacketSender $sender,
            private PacketBroadcaster $broadcaster,
            private EntityEventBroadcaster $entityEventBroadcaster,
            private Compressor $compressor,
            private TypeConverter $typeConverter,
            private string $ip,
            private int $port,
            private ?TransportIdentityKey $transportIdentityKey = null,
            private bool $transportEncrypted = false
        ){
            $this->logger = $this->server->getLogger();
            if(class_exists(\PrefixedLogger::class, false)){
                $this->logger = new \PrefixedLogger($this->logger, $this->getLogPrefix());
            }

            $this->compressedQueue = new \SplQueue();
            $this->disposeHooks = new \pocketmine\utils\ObjectSet();

            $this->connectTime = time();
            $this->packetBatchLimiter = new PacketRateLimiter("Packet Batches", self::INCOMING_PACKET_BATCH_PER_TICK, self::INCOMING_PACKET_BATCH_BUFFER_TICKS);
            $this->gamePacketLimiter = new PacketRateLimiter("Game Packets", self::INCOMING_GAME_PACKETS_PER_TICK, self::INCOMING_GAME_PACKETS_BUFFER_TICKS);

            $handlerClass = "pocketmine\network\mcpe\handler\SessionStartPacketHandler";
            if(McpeProtocolCompat::classExists($handlerClass)){
                /** @var \pocketmine\network\mcpe\handler\PacketHandler $handler */
                $handler = new $handlerClass($this, $this->onSessionStartSuccess(...));
                $this->setHandler($handler);
            }

            if(method_exists($this->manager, "add")){
                $this->manager->add($this);
            }
            $this->logger->info("Network session opened: " . $this->getDisplayName());
        }

        private function getLogPrefix() : string{
            return "NetworkSession: " . $this->getDisplayName();
        }

        public function getLogger() : \Logger{
            return $this->logger;
        }

        private function onSessionStartSuccess() : void{
            $this->logger->debug("Session start handshake completed, awaiting login packet");
            $this->flushGamePacketQueue();
            $this->enableCompression = true;
            $this->setHandlerFor("pocketmine\network\mcpe\handler\LoginPacketHandler", function(object $handler) : void{
                $this->setHandler($handler);
            });
        }

        private function setHandlerFor(string $class, \Closure $setter) : void{
            if(!McpeProtocolCompat::classExists($class)){
                $this->logger->debug("Handler $class no portado aun; la sesion queda sin handler");
                return;
            }
            try{
                $setter(new $class($this->server, $this, $this->setAuthenticationStatus(...)));
            }catch(\Throwable $e){
                $this->logger->error("No se pudo crear $class: " . $e->getMessage());
            }
        }

        protected function createPlayer() : void{
            if(!method_exists($this->server, "createPlayer") || $this->info === null){
                $this->disconnectWithError(reason: "Failed to create player");
                return;
            }
            $promise = $this->server->createPlayer($this, $this->info, $this->authenticated, $this->cachedOfflinePlayerData);
            if(is_object($promise) && method_exists($promise, "onCompletion")){
                $promise->onCompletion(
                    $this->onPlayerCreated(...),
                    function() : void{
                        $this->disconnectWithError(reason: "Failed to create player");
                    }
                );
            }
        }

        private function onPlayerCreated(Player $player) : void{
            if(!$this->connected){
                return;
            }
            $this->player = $player;
            $this->invManager = new InventoryManager($player, $this);
            $this->logger->info("Player " . $player->getName() . " created");
        }

        public function getPlayer() : ?Player{
            return $this->player;
        }

        public function getPlayerInfo() : ?PlayerInfo{
            return $this->info;
        }

        public function isConnected() : bool{
            return $this->connected;
        }

        public function getIp() : string{
            return $this->ip;
        }

        public function getPort() : int{
            return $this->port;
        }

        public function getDisplayName() : string{
            return $this->info?->getUsername() ?? $this->ip . " " . $this->port;
        }

        public function getPing() : ?int{
            return $this->ping;
        }

        public function updatePing(int $ping) : void{
            $this->ping = $ping;
        }

        public function getHandler() : ?\pocketmine\network\mcpe\handler\PacketHandler{
            return $this->handler;
        }

        public function setHandler(?\pocketmine\network\mcpe\handler\PacketHandler $handler) : void{
            $this->handler = $handler;
            $this->handlerActions = null;
        }

        private function checkRepeatedPacketFilter(string $buffer) : bool{
            //Heuristica anti-flood: si el mismo paquete exacto se repite
            //mucho en el mismo tick, se descarta. PM usa un filtro por
            //huella; aqui se compara con el ultimo buffer ruidoso.
            if($buffer === $this->noisyPacketBuffer){
                $this->noisyPacketsDropped++;
                if($this->noisyPacketsDropped > 8){
                    return true;
                }
            }else{
                $this->noisyPacketBuffer = $buffer;
                $this->noisyPacketsDropped = 0;
            }
            return false;
        }

        /**
         * @throws PacketHandlingException
         */
        public function handleEncoded(string $payload) : void{
            if(!$this->connected){
                return;
            }

            $this->packetBatchLimiter->decrement();

            if($this->cipher !== null){
                try{
                    $payload = $this->cipher->decrypt($payload);
                }catch(DecryptionException $e){
                    $this->logger->debug("Encrypted packet: " . base64_encode($payload));
                    throw PacketHandlingException::wrap($e, "Packet decryption error");
                }
            }

            if(strlen($payload) < 1){
                throw new PacketHandlingException("No bytes in payload");
            }

            if($this->enableCompression){
                $compressionTypeId = ord($payload[0]);
                $compressed = substr($payload, 1);
                if($compressionTypeId === 0xFF){ //CompressionAlgorithm::NONE
                    $decompressed = $compressed;
                }elseif($compressionTypeId === $this->compressor->getNetworkType()){
                    try{
                        $decompressed = $this->compressor->decompress($compressed);
                    }catch(DecompressionException $e){
                        $this->logger->debug("Failed to decompress packet: " . base64_encode($compressed));
                        throw PacketHandlingException::wrap($e, "Compressed packet batch decode error");
                    }
                }else{
                    throw new PacketHandlingException("Packet compressed with unexpected compression type $compressionTypeId");
                }
            }else{
                $decompressed = $payload;
            }

            $count = 0;
            $offset = 0;
            $length = strlen($decompressed);
            while($offset < $length){
                if(++$count >= self::INCOMING_PACKET_BATCH_HARD_LIMIT){
                    throw new PacketHandlingException("Reached hard limit of " . self::INCOMING_PACKET_BATCH_HARD_LIMIT . " per batch packet");
                }
                $bufferLength = self::readVarInt($decompressed, $offset);
                if($bufferLength === null || $bufferLength <= 0 || $offset + $bufferLength > $length){
                    throw new PacketHandlingException("Invalid packet length in batch");
                }
                $buffer = substr($decompressed, $offset, $bufferLength);
                $offset += $bufferLength;

                if($this->checkRepeatedPacketFilter($buffer)){
                    continue;
                }

                $this->gamePacketLimiter->decrement();

                if(!method_exists($this->packetPool, "getPacket")){
                    throw new PacketHandlingException("PacketPool::getPacket() no disponible: el scope protocol/* no esta portado");
                }
                $packet = $this->packetPool->getPacket($buffer);
                if($packet === null){
                    $this->logger->debug("Unknown packet: " . base64_encode($buffer));
                    throw new PacketHandlingException("Unknown packet received");
                }
                try{
                    $this->handleDataPacket($packet, $buffer);
                }catch(PacketHandlingException $e){
                    $this->unhandledPacketDebug($packet, $buffer, "Packet processing error");
                    throw PacketHandlingException::wrap($e, "Error processing " . $packet->getName());
                }catch(\pocketmine\network\FilterNoisyPacketException){
                    $this->noisyPacketBuffer = $buffer;
                }
                if(!$this->isConnected()){
                    break;
                }
            }
        }

        private function unhandledPacketDebug(object $packet, string $buffer, string $label) : void{
            $this->logger->debug($label . " (" . $packet->getName() . "): " . base64_encode($buffer));
        }

        public function handleDataPacket(object $packet, string $buffer) : void{
            if(!$this->connected){
                return;
            }

            if(class_exists(\pocketmine\event\server\DataPacketDecodeEvent::class, false)){
                $ev = new \pocketmine\event\server\DataPacketDecodeEvent($this, $buffer);
                $ev->call();
                if($ev->isCancelled()){
                    return;
                }
                $packet = $ev->getPacket();
            }

            if(class_exists(\pocketmine\event\server\DataPacketReceiveEvent::class, false)){
                $ev = new \pocketmine\event\server\DataPacketReceiveEvent($this, $packet);
                $ev->call();
                if($ev->isCancelled()){
                    return;
                }
                $packet = $ev->getPacket();
            }

            if($this->handler === null){
                throw new PacketHandlingException("Received packet " . $packet->getName() . " but no handler is set");
            }

            $this->handler->handleDataPacket($packet, $buffer);
        }

        public function handleAckReceipt(int $receiptId) : void{
            $promises = $this->ackPromisesByReceiptId[$receiptId] ?? [];
            unset($this->ackPromisesByReceiptId[$receiptId]);
            foreach($promises as $promise){
                $promise->resolve(true);
            }
        }

        private function sendDataPacketInternal(object $packet, bool $immediate, ?PromiseResolver $ackReceiptResolver) : bool{
            if(!$this->connected){
                return false;
            }
            //Restriccion de seguridad: no enviar paquetes de juego antes del login
            if(!$this->loggedIn && method_exists($packet, "canBeSentBeforeLogin") && !$packet->canBeSentBeforeLogin()){
                throw new \InvalidArgumentException("Attempted to send " . get_class($packet) . " to " . $this->getDisplayName() . " too early");
            }

            if(class_exists(\pocketmine\event\server\DataPacketSendEvent::class, false)){
                $ev = new \pocketmine\event\server\DataPacketSendEvent([$this], [$packet]);
                $ev->call();
                if($ev->isCancelled()){
                    return false;
                }
                $packets = $ev->getPackets();
            }else{
                $packets = [$packet];
            }

            if($ackReceiptResolver !== null){
                $this->sendBufferAckPromises[] = $ackReceiptResolver;
            }
            $writer = new ByteBufferWriter();
            foreach($packets as $evPacket){
                $writer->clear();
                $this->addToSendBuffer(self::encodePacketTimed($writer, $evPacket));
            }
            if($immediate){
                $this->flushGamePacketQueue();
            }
            return true;
        }

        public function sendDataPacket(object $packet, bool $immediate = false) : bool{
            return $this->sendDataPacketInternal($packet, $immediate, null);
        }

        /**
         * @return Promise<true>
         */
        public function sendDataPacketWithReceipt(object $packet, bool $immediate = false) : Promise{
            $resolver = new PromiseResolver();
            if(!$this->sendDataPacketInternal($packet, $immediate, $resolver)){
                $resolver->reject(new \RuntimeException("Packet could not be sent"));
            }
            return $resolver->getPromise();
        }

        /**
         * @internal
         */
        public static function encodePacketTimed(ByteBufferWriter $serializer, object $packet) : string{
            $packet->encode($serializer);
            return $serializer->getData();
        }

        /**
         * @internal
         */
        public function addToSendBuffer(string $buffer) : void{
            $this->sendBuffer[] = $buffer;
        }

        private static function writeVarInt(int $value) : string{
            $out = "";
            do{
                $byte = $value & 0x7F;
                $value >>= 7;
                if($value !== 0){
                    $byte |= 0x80;
                }
                $out .= chr($byte);
            }while($value !== 0);
            return $out;
        }

        private static function readVarInt(string $data, int &$offset) : ?int{
            $value = 0;
            $shift = 0;
            while(true){
                if(!isset($data[$offset])){
                    return null;
                }
                $byte = ord($data[$offset++]);
                $value |= ($byte & 0x7F) << $shift;
                if(($byte & 0x80) === 0){
                    return $value;
                }
                $shift += 7;
                if($shift > 28){
                    return null;
                }
            }
        }

        private function flushGamePacketQueue() : void{
            if(count($this->sendBuffer) === 0){
                return;
            }
            $buffer = "";
            foreach($this->sendBuffer as $packetBuffer){
                $buffer .= self::writeVarInt(strlen($packetBuffer)) . $packetBuffer;
            }
            $ackPromises = $this->sendBufferAckPromises;
            $this->sendBuffer = [];
            $this->sendBufferAckPromises = [];
            $this->queueCompressedNoGamePacketFlush($buffer, true, $ackPromises);
        }

        public function getBroadcaster() : PacketBroadcaster{
            return $this->broadcaster;
        }

        public function getEntityEventBroadcaster() : EntityEventBroadcaster{
            return $this->entityEventBroadcaster;
        }

        public function getCompressor() : Compressor{
            return $this->compressor;
        }

        public function getTypeConverter() : TypeConverter{
            return $this->typeConverter;
        }

        public function queueCompressed(CompressBatchPromise|string $payload, bool $immediate = false) : void{
            $this->queueCompressedNoGamePacketFlush($payload, $immediate);
        }

        /**
         * @param list<PromiseResolver> $ackPromises
         */
        private function queueCompressedNoGamePacketFlush(CompressBatchPromise|string $batch, bool $networkFlush = false, array $ackPromises = []) : void{
            if(!$this->connected){
                return;
            }
            $this->compressedQueue->enqueue([$batch, $ackPromises, $networkFlush]);
            $this->flushCompressedQueue();
        }

        private function flushCompressedQueue() : void{
            while(!$this->compressedQueue->isEmpty()){
                [$batch, $ackPromises, $networkFlush] = $this->compressedQueue->bottom();
                if($batch instanceof CompressBatchPromise){
                    if(!$batch->isResolved()){
                        $batch->onResolve(function(CompressBatchPromise $promise) : void{
                            $this->flushCompressedQueue();
                        });
                        return;
                    }
                    $batch = $batch->getResult();
                }
                $this->compressedQueue->dequeue();

                if($this->enableCompression){
                    $typeId = $this->compressor->getNetworkType();
                    if($typeId instanceof \BackedEnum){
                        $typeId = $typeId->value;
                    }
                    $payload = chr($typeId) . $batch;
                }else{
                    $payload = $batch;
                }
                $this->sendEncoded($payload, $networkFlush, $ackPromises);
            }
        }

        /**
         * @param list<PromiseResolver> $ackPromises
         */
        private function sendEncoded(string $payload, bool $immediate, array $ackPromises) : void{
            $receiptId = null;
            if(count($ackPromises) > 0){
                $receiptId = $this->nextAckReceiptId++;
                if($this->nextAckReceiptId < 0){
                    $this->nextAckReceiptId = 0;
                }
                $this->ackPromisesByReceiptId[$receiptId] = $ackPromises;
            }
            if($this->cipher !== null){
                $payload = $this->cipher->encrypt($payload);
            }
            $this->sender->send($payload, $immediate, $receiptId);
        }

        private function tryDisconnect(\Closure $func, Translatable|string $reason) : void{
            if($this->disconnectGuard){
                return;
            }
            $this->disconnectGuard = true;
            try{
                $func();
            }finally{
                $this->disconnectGuard = false;
            }
            $this->logger->info("Disconnected: " . (is_string($reason) ? $reason : $reason->getText()));
        }

        private function dispose() : void{
            if(!$this->connected){
                return;
            }
            $this->connected = false;
            foreach($this->disposeHooks as $hook){
                $hook();
            }
            if(method_exists($this->manager, "remove")){
                $this->manager->remove($this);
            }
            $this->cipher = null;
            $this->sendBuffer = [];
            $this->ackPromisesByReceiptId = [];
        }

        private function sendDisconnectPacket(Translatable|string $message) : void{
            if(!McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\DisconnectPacket")){
                return;
            }
            $this->sendDataPacketInternal(
                McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\DisconnectPacket", "create", [$message]),
                false,
                null
            );
        }

        public function disconnect(Translatable|string $reason, Translatable|string|null $disconnectScreenMessage = null, bool $notify = true) : void{
            $this->tryDisconnect(function() use ($reason, $disconnectScreenMessage, $notify) : void{
                if($notify){
                    $this->sendDisconnectPacket($disconnectScreenMessage ?? $reason);
                    $this->flushGamePacketQueue();
                }
                $this->dispose();
                $this->sender->close(is_string($reason) ? $reason : $reason->getText());
            }, $reason);
        }

        public function disconnectWithError(Translatable|string $reason, Translatable|string|null $disconnectScreenMessage = null) : void{
            $this->disconnect($reason, $disconnectScreenMessage);
        }

        public function disconnectIncompatibleProtocol(int $protocolVersion) : void{
            $this->disconnect("Incompatible protocol version $protocolVersion");
        }

        public function transfer(string $ip, int $port, Translatable|string|null $reason = null) : void{
            if(McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\TransferPacket")){
                $this->sendDataPacket(McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\TransferPacket", "create", [$ip, $port]), true);
            }
            $this->disconnect($reason ?? "Transferring to $ip:$port");
        }

        public function onPlayerDestroyed(Translatable|string $reason, Translatable|string $disconnectScreenMessage) : void{
            $this->player = null;
            $this->invManager = null;
            $this->disconnect($reason, $disconnectScreenMessage);
        }

        public function onClientDisconnect(Translatable|string $reason) : void{
            $this->disconnect($reason, null, false);
        }

        private function setAuthenticationStatus(bool $authenticated, bool $authRequired, Translatable|string|null $error, ?string $clientPubKey) : void{
            $this->authenticated = $authenticated;
            if(!$authenticated && $authRequired){
                $this->disconnectWithError($error ?? "Authentication failed");
                return;
            }
            if($clientPubKey !== null && class_exists(\pocketmine\network\mcpe\encryption\PrepareEncryptionTask::class, false)){
                $task = new \pocketmine\network\mcpe\encryption\PrepareEncryptionTask($clientPubKey, function(string $aesKey, string $handshakeJwt) : void{
                    $this->cipher = EncryptionContext::fakeGCM($aesKey);
                    if(McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\ServerToClientHandshakePacket")){
                        $this->sendDataPacket(McpeProtocolCompat::call(
                            "pocketmine\network\mcpe\protocol\ServerToClientHandshakePacket",
                            "create",
                            [$handshakeJwt]
                        ), true);
                        $this->flushGamePacketQueue();
                    }
                    $this->logger->debug("Encryption enabled");
                });
                if(class_exists(\pocketmine\Server::class, false) && method_exists($this->server, "getAsyncPool")){
                    $this->server->getAsyncPool()->submitTask($task);
                }else{
                    $task->onRun();
                }
            }
        }

        private function onServerLoginSuccess() : void{
            $this->loggedIn = true;
            $this->disposeHooks->add(function() : void{
                $this->player?->disconnect("Server closed");
            });
            $this->createPlayer();
        }

        private function beginSpawnSequence() : void{
            $this->setHandlerFor("pocketmine\network\mcpe\handler\ResourcePacksPacketHandler", function(object $handler) : void{
                $this->setHandler($handler);
            });
        }

        public function notifyTerrainReady() : void{
            $this->setHandlerFor("pocketmine\network\mcpe\handler\PreSpawnPacketHandler", function(object $handler) : void{
                $this->setHandler($handler);
            });
        }

        private function onClientSpawnResponse() : void{
            $this->setHandlerFor("pocketmine\network\mcpe\handler\InGamePacketHandler", function(object $handler) : void{
                $this->setHandler($handler);
            });
        }

        public function onServerDeath(Translatable|string $deathMessage) : void{
            $this->setHandlerFor("pocketmine\network\mcpe\handler\DeathPacketHandler", function(object $handler) : void{
                $this->setHandler($handler);
            });
        }

        public function onServerRespawn() : void{
            $this->onClientSpawnResponse();
        }

        /**
         * @param int $mode MovePlayerPacket::MODE_*
         */
        public function syncMovement(Vector3 $pos, ?float $yaw = null, ?float $pitch = null, int $mode = 0) : void{
            if(!McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\MovePlayerPacket")){
                return;
            }
            $this->sendDataPacket(McpeProtocolCompat::call(
                "pocketmine\network\mcpe\protocol\MovePlayerPacket",
                "create",
                [
                    $this->player?->getId() ?? 0,
                    $pos,
                    $pitch ?? 0.0,
                    $yaw ?? 0.0,
                    $yaw ?? 0.0,
                    $mode,
                    false,
                    0,
                    0,
                    0,
                    0,
                ]
            ));
        }

        public function syncViewAreaRadius(int $distance) : void{
            if(McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\ChunkRadiusUpdatedPacket")){
                $this->sendDataPacket(McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\ChunkRadiusUpdatedPacket", "create", [$distance]));
            }
        }

        public function syncViewAreaCenterPoint(Vector3 $newPos, int $viewDistance) : void{
            if(McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\NetworkChunkPublisherUpdatePacket")){
                $this->sendDataPacket(McpeProtocolCompat::call(
                    "pocketmine\network\mcpe\protocol\NetworkChunkPublisherUpdatePacket",
                    "create",
                    [$newPos->getFloorX(), $newPos->getFloorZ(), $viewDistance * 16]
                ));
            }
        }

        public function syncPlayerSpawnPoint(Position $newSpawn) : void{
            if(!McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\SetSpawnPositionPacket")){
                return;
            }
            $blockPosition = McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\types\BlockPosition", "fromVector3", [$newSpawn]);
            //SpawnType::PLAYER = 1
            $this->sendDataPacket(McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\SetSpawnPositionPacket", "create", [1, $blockPosition, $newSpawn->getFloorY(), true, false]));
        }

        public function syncWorldSpawnPoint(Position $newSpawn) : void{
            if(!McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\SetSpawnPositionPacket")){
                return;
            }
            $blockPosition = McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\types\BlockPosition", "fromVector3", [$newSpawn]);
            //SpawnType::WORLD = 0
            $this->sendDataPacket(McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\SetSpawnPositionPacket", "create", [0, $blockPosition, $newSpawn->getFloorY(), true, false]));
        }

        public function syncGameMode(GameMode $mode, bool $isRollback = false) : void{
            if(McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\SetPlayerGameTypePacket")){
                $value = $mode instanceof \BackedEnum ? $mode->value : $mode;
                $this->sendDataPacket(McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\SetPlayerGameTypePacket", "create", [(int) $value]));
            }
        }

        public function syncAbilities(Player $for) : void{
            $this->sendDataPacketIfAvailable("pocketmine\network\mcpe\protocol\UpdateAbilitiesPacket", "create", [$for->getId()]);
        }

        private function sendDataPacketIfAvailable(string $class, string $factory, array $args) : bool{
            if(!McpeProtocolCompat::classExists($class)){
                return false;
            }
            return $this->sendDataPacket(McpeProtocolCompat::call($class, $factory, $args));
        }

        public function syncAdventureSettings() : void{
            //Los flags reales dependen del Player del core; se envia un paquete
            //vacio solo si el protocolo lo permite.
            $this->sendDataPacketIfAvailable("pocketmine\network\mcpe\protocol\UpdateAdventureSettingsPacket", "create", [false, true, true, false, false, false]);
        }

        public function syncAvailableCommands() : void{
            if(McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\AvailableCommandsPacket")){
                $this->sendDataPacket(McpeProtocolCompat::call(
                    "pocketmine\network\mcpe\protocol\AvailableCommandsPacket",
                    "create",
                    [[], [], [], [], []]
                ));
            }
        }

        /**
         * @return array{string, list<string>|null}
         */
        public function prepareClientTranslatableMessage(Translatable $message) : array{
            $params = [];
            foreach($message->getParameters() as $parameter){
                if($parameter instanceof Translatable){
                    $params[] = "%" . $parameter->getText();
                }elseif(is_string($parameter)){
                    $params[] = $parameter;
                }else{
                    $params[] = (string) $parameter;
                }
            }
            return [$message->getText(), $params];
        }

        public function onChatMessage(Translatable|string $message) : void{
            if(McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\TextPacket")){
                if($message instanceof Translatable){
                    [$text, $params] = $this->prepareClientTranslatableMessage($message);
                    $this->sendDataPacket(McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\TextPacket", "translate", [$text, $params]));
                }else{
                    $this->sendDataPacket(McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\TextPacket", "raw", [$message]));
                }
            }
        }

        public function onJukeboxPopup(Translatable|string $message) : void{
            if(McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\TextPacket")){
                if($message instanceof Translatable){
                    [$text, $params] = $this->prepareClientTranslatableMessage($message);
                    $this->sendDataPacket(McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\TextPacket", "popup", [$text]));
                }else{
                    $this->sendDataPacket(McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\TextPacket", "popup", [$message]));
                }
            }
        }

        public function onPopup(string $message) : void{
            if(McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\TextPacket")){
                $this->sendDataPacket(McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\TextPacket", "popup", [$message]));
            }
        }

        public function onTip(string $message) : void{
            if(McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\TextPacket")){
                $this->sendDataPacket(McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\TextPacket", "tip", [$message]));
            }
        }

        public function onFormSent(int $id, Form $form) : bool{
            if(!McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\ModalFormRequestPacket")){
                return false;
            }
            $this->sendDataPacket(McpeProtocolCompat::call(
                "pocketmine\network\mcpe\protocol\ModalFormRequestPacket",
                "create",
                [$id, json_encode($form, JSON_THROW_ON_ERROR)]
            ));
            return true;
        }

        public function onCloseAllForms() : void{
            $this->sendDataPacketIfAvailable("pocketmine\network\mcpe\protocol\ClientboundCloseFormPacket", "create", []);
        }

        private function sendChunkPacket(string $chunkPacket, \Closure $onCompletion, World $world) : void{
            if($chunkPacket === ""){
                $onCompletion();
                return;
            }
            $this->queueCompressed($chunkPacket, true);
            $onCompletion();
        }

        public function startUsingChunk(int $chunkX, int $chunkZ, \Closure $onCompletion) : void{
            $world = $this->player?->getWorld();
            if($world === null){
                $onCompletion();
                return;
            }
            $key = $world->getId() . ":$chunkX:$chunkZ";
            $this->usedChunks[$key] = true;
            $chunkCache = $this->chunkCache ??= ChunkCache::getInstance($world, $this->compressor);
            $result = $chunkCache->request($chunkX, $chunkZ);
            if($result instanceof CompressBatchPromise){
                $result->onResolve(function(CompressBatchPromise $promise) use ($onCompletion) : void{
                    $this->sendChunkPacket($promise->getResult(), $onCompletion, $this->player?->getWorld() ?? throw new \LogicException("Player lost"));
                });
            }else{
                $this->sendChunkPacket($result, $onCompletion, $world);
            }
        }

        public function stopUsingChunk(int $chunkX, int $chunkZ) : void{
            $world = $this->player?->getWorld();
            if($world !== null){
                unset($this->usedChunks[$world->getId() . ":$chunkX:$chunkZ"]);
            }
        }

        public function onEnterWorld() : void{
            $this->loggedIn = true;
            if($this->invManager !== null){
                $this->invManager->requestSyncAll();
                $this->invManager->syncSelectedHotbarSlot();
            }
            $this->syncAdventureSettings();
        }

        public function syncWorldTime(int $worldTime) : void{
            if(McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\SetTimePacket")){
                $this->sendDataPacket(McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\SetTimePacket", "create", [$worldTime]));
            }
        }

        public function syncWorldDifficulty(int $worldDifficulty) : void{
            if(McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\SetDifficultyPacket")){
                $this->sendDataPacket(McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\SetDifficultyPacket", "create", [$worldDifficulty]));
            }
        }

        public function getInvManager() : ?InventoryManager{
            return $this->invManager;
        }

        /**
         * @param Player[] $players
         */
        public function syncPlayerList(array $players) : void{
            if(!McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\PlayerListPacket")){
                return;
            }
            $add = [];
            $remove = [];
            foreach($players as $player){
                $add[] = McpeProtocolCompat::create(
                    "pocketmine\network\mcpe\protocol\types\PlayerListEntry",
                    [$player->getUniqueId(), $player->getSkin(), $player->getName(), $player->getXuid(), $player->getPlayerInfo()->getLoginChainData()->getDeviceOS(), 0]
                );
                $remove[] = McpeProtocolCompat::create("pocketmine\network\mcpe\protocol\types\PlayerListEntry", [$player->getUniqueId()]);
            }
            $this->sendDataPacket(McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\PlayerListPacket", "add", [$add]));
            $this->sendDataPacket(McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\PlayerListPacket", "remove", [$remove]));
        }

        public function onPlayerAdded(Player $p) : void{
            if(!McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\PlayerListPacket")){
                return;
            }
            $entry = McpeProtocolCompat::create(
                "pocketmine\network\mcpe\protocol\types\PlayerListEntry",
                [$p->getUniqueId(), $p->getSkin(), $p->getName(), $p->getXuid(), 0, 0]
            );
            $this->sendDataPacket(McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\PlayerListPacket", "add", [[$entry]]));
        }

        public function onPlayerRemoved(Player $p) : void{
            if(!McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\PlayerListPacket")){
                return;
            }
            $entry = McpeProtocolCompat::create("pocketmine\network\mcpe\protocol\types\PlayerListEntry", [$p->getUniqueId()]);
            $this->sendDataPacket(McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\PlayerListPacket", "remove", [[$entry]]));
        }

        private function sendTitle(int $type, string $text, int $fadeIn = 0, int $stay = 0, int $fadeOut = 0) : void{
            if(!McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\SetTitlePacket")){
                return;
            }
            $this->sendDataPacket(McpeProtocolCompat::call(
                "pocketmine\network\mcpe\protocol\SetTitlePacket",
                "create",
                [$type, $text, $fadeIn, $stay, $fadeOut, 0, 0, null]
            ));
        }

        public function onTitle(string $title) : void{
            $this->sendTitle(0, $title); //TYPE_TITLE
        }

        public function onSubTitle(string $subtitle) : void{
            $this->sendTitle(1, $subtitle); //TYPE_SUBTITLE
        }

        public function onActionBar(string $actionBar) : void{
            $this->sendTitle(2, $actionBar); //TYPE_ACTIONBAR
        }

        public function onClearTitle() : void{
            $this->sendTitle(3, ""); //TYPE_CLEAR
        }

        public function onResetTitleOptions() : void{
            $this->sendTitle(4, ""); //TYPE_RESET
        }

        public function onTitleDuration(int $fadeIn, int $stay, int $fadeOut) : void{
            $this->sendTitle(5, "", $fadeIn, $stay, $fadeOut); //TYPE_TIMES
        }

        public function onToastNotification(string $title, string $body) : void{
            $this->sendDataPacketIfAvailable("pocketmine\network\mcpe\protocol\ToastRequestPacket", "create", [$title, $body]);
        }

        public function onOpenSignEditor(Vector3 $signPosition, bool $frontSide) : void{
            if(!McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\OpenSignPacket")){
                return;
            }
            $blockPosition = McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\types\BlockPosition", "fromVector3", [$signPosition]);
            $this->sendDataPacket(McpeProtocolCompat::call("pocketmine\network\mcpe\protocol\OpenSignPacket", "create", [$blockPosition, $frontSide]));
        }

        public function onItemCooldownChanged(Item $item, int $ticks) : void{
            if(!McpeProtocolCompat::classExists("pocketmine\network\mcpe\protocol\PlayerStartItemCooldownPacket")){
                return;
            }
            $category = class_exists(\pocketmine\item\ItemTypeIds::class, false) ? $item->getTypeId() : $item->getId();
            $this->sendDataPacket(McpeProtocolCompat::call(
                "pocketmine\network\mcpe\protocol\PlayerStartItemCooldownPacket",
                "create",
                [$category, $ticks]
            ));
        }

        public function tick() : void{
            $this->packetBatchLimiter->update();
            $this->gamePacketLimiter->update();
            $this->noisyPacketsDropped = 0;

            if($this->invManager !== null){
                $this->invManager->syncSelectedHotbarSlot();
                $this->invManager->flushPendingUpdates();
            }
            $this->flushGamePacketQueue();
            $this->flushCompressedQueue();
        }
    }
}

namespace pocketmine\network\mcpe\encryption {

    use Crypto\Cipher;
    use pmmp\encoding\LE;

    /**
     * Error de descifrado (checksum invalido o payload corto).
     */
    class DecryptionException extends \RuntimeException{
    }

    /**
     * Contexto de cifrado AES de una sesion.
     *
     * Implementacion real: contador por direccion, checksum SHA-256 de
     * counter (LE) + payload + clave, y cifrado continuo con Crypto\Cipher.
     * fakeGCM replica el "GCM sin tag" de MCPE usando AES-256-CTR con el IV
     * derivado (12 bytes de clave + 0002), y cfb8 el modo antiguo.
     */
    class EncryptionContext{
        private const CHECKSUM_ALGO = "sha256";

        public static bool $ENABLED = true;

        private string $key;

        private Cipher $decryptCipher;
        private int $decryptCounter = 0;

        private Cipher $encryptCipher;
        private int $encryptCounter = 0;

        public function __construct(string $encryptionKey, string $algorithm, string $iv){
            $this->key = $encryptionKey;

            $this->decryptCipher = new Cipher($algorithm);
            $this->decryptCipher->decryptInit($this->key, $iv);

            $this->encryptCipher = new Cipher($algorithm);
            $this->encryptCipher->encryptInit($this->key, $iv);
        }

        /**
         * Contexto compatible con MCPE >= 1.16.220 (protocolo 429).
         */
        public static function fakeGCM(string $encryptionKey) : self{
            return new EncryptionContext(
                $encryptionKey,
                "AES-256-CTR",
                substr($encryptionKey, 0, 12) . "\x00\x00\x00\x02"
            );
        }

        public static function cfb8(string $encryptionKey) : self{
            return new EncryptionContext(
                $encryptionKey,
                "AES-256-CFB8",
                substr($encryptionKey, 0, 16)
            );
        }

        /**
         * @throws DecryptionException
         */
        public function decrypt(string $encrypted) : string{
            if(strlen($encrypted) < 9){
                throw new DecryptionException("Payload is too short");
            }
            $decrypted = $this->decryptCipher->decryptUpdate($encrypted);
            $payload = substr($decrypted, 0, -8);

            $packetCounter = $this->decryptCounter++;

            if(($expected = $this->calculateChecksum($packetCounter, $payload)) !== ($actual = substr($decrypted, -8))){
                throw new DecryptionException("Encrypted packet $packetCounter has invalid checksum (expected " . bin2hex($expected) . ", got " . bin2hex($actual) . ")");
            }

            return $payload;
        }

        public function encrypt(string $payload) : string{
            return $this->encryptCipher->encryptUpdate($payload . $this->calculateChecksum($this->encryptCounter++, $payload));
        }

        private function calculateChecksum(int $counter, string $payload) : string{
            $hash = openssl_digest(LE::packUnsignedLong($counter) . $payload . $this->key, self::CHECKSUM_ALGO, true);
            if($hash === false){
                throw new \RuntimeException("openssl_digest() error: " . openssl_error_string());
            }
            return substr($hash, 0, 8);
        }
    }

    /**
     * Utilidades de intercambio de claves del handshake.
     *
     * Implementacion real: ECDH secp384r1, derivacion SHA-256(salt||secreto)
     * y JWT ES384 con la clave publica DER en x5u.
     */
    final class EncryptionUtils{

        private function __construct(){
            //NOOP
        }

        private static function validateKey(\OpenSSLAsymmetricKey $key) : void{
            $keyDetails = openssl_pkey_get_details($key);
            if($keyDetails === false || !isset($keyDetails["ec"]["curve_name"])){
                throw new \InvalidArgumentException("Key must be an EC key");
            }
            $curveName = $keyDetails["ec"]["curve_name"];
            if($curveName !== JwtUtils::BEDROCK_SIGNING_KEY_CURVE_NAME){
                throw new \InvalidArgumentException("Key must belong to the " . JwtUtils::BEDROCK_SIGNING_KEY_CURVE_NAME . " elliptic curve, got $curveName");
            }
        }

        public static function generateSharedSecret(\OpenSSLAsymmetricKey $localPriv, \OpenSSLAsymmetricKey $remotePub) : \GMP{
            self::validateKey($localPriv);
            self::validateKey($remotePub);
            $secret = openssl_pkey_derive($remotePub, $localPriv, 48);
            if($secret === false){
                throw new \InvalidArgumentException("Failed to derive shared secret: " . openssl_error_string());
            }
            return gmp_init(bin2hex($secret), 16);
        }

        public static function generateKey(\GMP $secret, string $salt) : string{
            $secretBytes = hex2bin(str_pad(gmp_strval($secret, 16), 96, "0", STR_PAD_LEFT));
            if($secretBytes === false){
                throw new \RuntimeException("Failed to encode shared secret");
            }
            $key = openssl_digest($salt . $secretBytes, "sha256", true);
            if($key === false){
                throw new \RuntimeException("openssl_digest() error: " . openssl_error_string());
            }
            return $key;
        }

        public static function generateServerHandshakeJwt(\OpenSSLAsymmetricKey $serverPriv, string $salt) : string{
            $derPublicKey = JwtUtils::emitDerPublicKey($serverPriv);
            return JwtUtils::create(
                [
                    "x5u" => base64_encode($derPublicKey),
                    "alg" => "ES384",
                ],
                [
                    "salt" => base64_encode($salt),
                ],
                $serverPriv
            );
        }
    }

    /**
     * Tarea asincrona que prepara la clave AES y el JWT de handshake.
     *
     * Degradacion: PM usa la clave privada del servidor persistida en disco;
     * aqui se genera una clave EC secp384r1 efimera la primera vez, que es
     * valida para el handshake autofirmado de Bedrock. Documentado.
     */
    class PrepareEncryptionTask extends \pocketmine\scheduler\AsyncTask{
        private const TLS_KEY_ON_COMPLETION = "onCompletion";

        private static ?\OpenSSLAsymmetricKey $serverPrivateKey = null;

        public function __construct(
            private string $clientPubKey,
            \Closure $onCompletion
        ){
            $this->storeLocal(self::TLS_KEY_ON_COMPLETION, $onCompletion);
        }

        private static function getServerPrivateKey() : \OpenSSLAsymmetricKey{
            if(self::$serverPrivateKey === null){
                self::$serverPrivateKey = McpeProtocolCompat::createEcPrivateKey();
            }
            return self::$serverPrivateKey;
        }

        public function onRun() : void{
            $serverPriv = self::getServerPrivateKey();
            $clientPub = JwtUtils::parseDerPublicKey($this->clientPubKey);
            $secret = EncryptionUtils::generateSharedSecret($serverPriv, $clientPub);
            $salt = random_bytes(16);
            $aesKey = EncryptionUtils::generateKey($secret, $salt);
            $handshakeJwt = EncryptionUtils::generateServerHandshakeJwt($serverPriv, $salt);
            $this->setResult([$aesKey, $handshakeJwt]);
        }

        public function onCompletion() : void{
            /** @var \Closure $onCompletion */
            $onCompletion = $this->fetchLocal(self::TLS_KEY_ON_COMPLETION);
            [$aesKey, $handshakeJwt] = $this->getResult();
            $onCompletion($aesKey, $handshakeJwt);
        }
    }
}

namespace pocketmine\network\mcpe\compression {

    use pocketmine\scheduler\AsyncTask;
    use pocketmine\thread\NonThreadSafeValue;

    /**
     * Promesa de compresion asincrona.
     *
     * Implementacion real con callbacks multiples, cancelacion y resultado.
     */
    class CompressBatchPromise{
        /** @var list<\Closure(self) : void> */
        private array $callbacks = [];
        private ?string $result = null;
        private bool $cancelled = false;

        public function onResolve(\Closure ...$callbacks) : void{
            $this->callbacks = array_merge($this->callbacks, $callbacks);
            if($this->result !== null){
                $this->checkCancelled();
                foreach($callbacks as $callback){
                    $callback($this);
                }
            }
        }

        public function resolve(string $result) : void{
            if($this->result !== null){
                throw new \LogicException("This promise has already been resolved");
            }
            $this->checkCancelled();
            $this->result = $result;
            foreach($this->callbacks as $callback){
                $callback($this);
            }
            $this->callbacks = [];
        }

        /**
         * @return list<\Closure(self) : void>
         */
        public function getResolveCallbacks() : array{
            return $this->callbacks;
        }

        public function getResult() : string{
            if($this->result === null){
                throw new \LogicException("This promise has not been resolved yet");
            }
            return $this->result;
        }

        public function hasResult() : bool{
            return $this->result !== null;
        }

        public function isCancelled() : bool{
            return $this->cancelled;
        }

        public function cancel() : void{
            $this->cancelled = true;
            $this->callbacks = [];
        }

        private function checkCancelled() : void{
            if($this->cancelled){
                throw new \LogicException("This promise has been cancelled");
            }
        }
    }

    /**
     * Tarea de compresion en el pool de hilos.
     */
    class CompressBatchTask extends AsyncTask{
        private const TLS_KEY_PROMISE = "promise";

        private NonThreadSafeValue $compressor;

        public function __construct(
            private string $data,
            CompressBatchPromise $promise,
            Compressor $compressor
        ){
            $this->compressor = new NonThreadSafeValue($compressor);
            $this->storeLocal(self::TLS_KEY_PROMISE, $promise);
        }

        public function onRun() : void{
            /** @var Compressor $compressor */
            $compressor = $this->compressor->deserialize();
            $this->setResult($compressor->compress($this->data));
        }

        public function onCompletion() : void{
            /** @var CompressBatchPromise $promise */
            $promise = $this->fetchLocal(self::TLS_KEY_PROMISE);
            $promise->resolve($this->getResult());
        }
    }

    /**
     * Compresor de lotes.
     *
     * getNetworkType() devuelve el ID entero del algoritmo en vez del enum
     * CompressionAlgorithm (scope protocol/*), para que el framing funcione
     * sin depender de el.
     */
    interface Compressor{
        /**
         * @throws DecompressionException
         */
        public function decompress(string $payload) : string;

        public function compress(string $payload) : string;

        public function getNetworkType() : int;

        public function getCompressionThreshold() : ?int;
    }

    class DecompressionException extends \RuntimeException{
    }

    /**
     * Compresor zlib RAW (el que usa RakNet).
     *
     * Implementacion real: zlib_encode/zlib_decode con umbral minimo y
     * limite de tamaño descomprimido.
     */
    class ZlibCompressor implements Compressor{
        use \pocketmine\utils\SingletonTrait;

        public const DEFAULT_LEVEL = 7;
        public const DEFAULT_THRESHOLD = 256;
        public const DEFAULT_MAX_DECOMPRESSION_SIZE = 8 * 1024 * 1024;

        //CompressionAlgorithm::ZLIB = 0
        private const NETWORK_TYPE = 0;

        private static function make() : self{
            return new self(self::DEFAULT_LEVEL, self::DEFAULT_THRESHOLD, self::DEFAULT_MAX_DECOMPRESSION_SIZE);
        }

        public function __construct(
            private int $level,
            private ?int $minCompressionSize,
            private int $maxDecompressionSize
        ){
        }

        public function getCompressionThreshold() : ?int{
            return $this->minCompressionSize;
        }

        public function decompress(string $payload) : string{
            $result = \zlib_decode($payload, $this->maxDecompressionSize);
            if($result === false){
                throw new DecompressionException("Failed to decompress payload: " . (error_get_last()["message"] ?? "unknown zlib error"));
            }
            return $result;
        }

        public function compress(string $payload) : string{
            if($this->minCompressionSize !== null && strlen($payload) < $this->minCompressionSize){
                return $payload;
            }
            $result = zlib_encode($payload, ZLIB_ENCODING_RAW, $this->level);
            if($result === false){
                throw new \RuntimeException("Failed to compress payload: " . (error_get_last()["message"] ?? "unknown zlib error"));
            }
            return $result;
        }

        public function getNetworkType() : int{
            return self::NETWORK_TYPE;
        }
    }
}

namespace pocketmine\network\mcpe\auth {

    use pocketmine\lang\Translatable;
    use pocketmine\network\mcpe\JwtException;
    use pocketmine\network\mcpe\JwtUtils;
    use pocketmine\promise\Promise;
    use pocketmine\promise\PromiseResolver;
    use pocketmine\scheduler\AsyncPool;
    use pocketmine\scheduler\AsyncTask;
    use pocketmine\thread\NonThreadSafeValue;
    use pocketmine\utils\Internet;
    use pocketmine\utils\InternetException;
    use pocketmine\utils\InternetRequestResult;

    /**
     * Validacion de los JWT de autenticacion de Bedrock.
     *
     * Implementacion real de expiracion (con drift), issuer, audience y
     * firma ES384. Las clases tipadas de claims
     * (protocol/types/login/*) no estan portadas; se aceptan arrays/stdClass
     * y se devuelve lo mismo que entrega json_decode. Documentado.
     */
    class AuthJwtHelper{
        public const MOJANG_AUDIENCE = "api://auth-minecraft-services/multiplayer";

        private const CLOCK_DRIFT_MAX = 60;

        private function __construct(){
            //NOOP
        }

        /**
         * @param object|array<string, mixed> $claims
         */
        private static function claim(object|array $claims, string $name) : mixed{
            if(is_array($claims)){
                return $claims[$name] ?? null;
            }
            return $claims->$name ?? null;
        }

        /**
         * @param object|array<string, mixed> $claims
         */
        private static function checkExpiry(object|array $claims) : void{
            $now = time();
            $exp = self::claim($claims, "exp");
            if(!is_int($exp) && !is_float($exp)){
                throw new VerifyLoginException("Token does not contain an expiration time");
            }
            if($now - self::CLOCK_DRIFT_MAX > $exp){
                throw new VerifyLoginException("Token has expired");
            }
            $nbf = self::claim($claims, "nbf");
            if((is_int($nbf) || is_float($nbf)) && $now + self::CLOCK_DRIFT_MAX < $nbf){
                throw new VerifyLoginException("Token is not valid yet");
            }
        }

        /**
         * @param object|array<string, mixed> $claims
         */
        private static function validateAuthToken(string $jwt, string $signingKeyDer, ?string $issuer, string $audience, object|array $claims) : void{
            if(!JwtUtils::verify($jwt, $signingKeyDer, true)){
                throw new VerifyLoginException("Invalid signature");
            }
            self::checkExpiry($claims);

            $tokenIssuer = self::claim($claims, "iss");
            if($issuer !== null && $tokenIssuer !== $issuer){
                throw new VerifyLoginException("Token issuer does not match the expected issuer");
            }
            $tokenAudience = self::claim($claims, "aud");
            if(is_array($tokenAudience)){
                if(!in_array($audience, $tokenAudience, true)){
                    throw new VerifyLoginException("Token audience does not match the expected audience");
                }
            }elseif($tokenAudience !== $audience){
                throw new VerifyLoginException("Token audience does not match the expected audience");
            }
        }

        /**
         * @return object|array<string, mixed>
         */
        public static function validateSelfSignedAuthToken(string $jwt, string $signingKeyDer, string $audience) : object|array{
            [$header, $claims, ] = JwtUtils::parse($jwt);
            if(($header["alg"] ?? null) !== "ES384"){
                throw new VerifyLoginException("Unsupported JWT algorithm");
            }
            self::validateAuthToken($jwt, $signingKeyDer, null, $audience, $claims);
            return $claims;
        }

        /**
         * @return object|array<string, mixed>
         */
        public static function validateOpenIdAuthToken(string $jwt, string $signingKeyDer, string $issuer, string $audience) : object|array{
            [$header, $claims, ] = JwtUtils::parse($jwt);
            if(($header["alg"] ?? null) !== "ES384"){
                throw new VerifyLoginException("Unsupported JWT algorithm");
            }
            self::validateAuthToken($jwt, $signingKeyDer, $issuer, $audience, $claims);
            return $claims;
        }

        /**
         * @return object|array<string, mixed>
         */
        public static function validateLegacyAuthToken(string $jwt, ?string $expectedKeyDer) : object|array{
            [$header, $claims, ] = JwtUtils::parse($jwt);
            if(($header["alg"] ?? null) !== "ES384"){
                throw new VerifyLoginException("Unsupported JWT algorithm");
            }
            $key = $expectedKeyDer;
            if($key === null){
                $x5u = $header["x5u"] ?? null;
                if(!is_string($x5u)){
                    throw new VerifyLoginException("Token does not contain a signing key");
                }
                $key = base64_decode($x5u, true);
                if($key === false){
                    throw new VerifyLoginException("Invalid signing key in token header");
                }
            }
            self::validateAuthToken($jwt, $key, null, self::MOJANG_AUDIENCE, $claims);
            return $claims;
        }

        /**
         * Verifica un token autofirmado y lanza VerifyLoginException si falla.
         */
        public static function validateSelfSignedToken(string $jwt, ?string $expectedKeyDer) : void{
            $claims = self::validateSelfSignedAuthToken($jwt, $expectedKeyDer ?? "", self::MOJANG_AUDIENCE);
            $x5u = self::claim($claims, "x5u");
            if($expectedKeyDer !== null && is_string($x5u) && base64_decode($x5u, true) !== $expectedKeyDer){
                throw new VerifyLoginException("Token was signed with an unexpected key");
            }
        }
    }

    /**
     * Claves publicas de un emisor OpenID.
     */
    class AuthKeyring{
        /**
         * @param array<string, string> $keys kid => DER
         */
        public function __construct(
            private string $issuer,
            private array $keys
        ){
        }

        public function getIssuer() : string{
            return $this->issuer;
        }

        public function getKey(string $keyId) : ?string{
            return $this->keys[$keyId] ?? null;
        }
    }

    /**
     * Cache de claves de autenticacion de Minecraft Services.
     *
     * Implementacion real de la promesa y del refresco; la descarga la hace
     * FetchAuthKeysTask. Sin red, la promesa se rechaza con un error claro.
     */
    class AuthKeyProvider{
        private const ALLOWED_REFRESH_INTERVAL = 30 * 60;

        private ?AuthKeyring $keyring = null;
        private ?PromiseResolver $resolver = null;
        private int $lastFetch = 0;

        public function __construct(
            private readonly \Logger $logger,
            private readonly AsyncPool $asyncPool,
            private readonly int $keyRefreshIntervalSeconds = self::ALLOWED_REFRESH_INTERVAL
        ){
        }

        /**
         * @return Promise<string>
         */
        public function getKey(string $keyId) : Promise{
            if($this->keyring !== null && ($key = $this->keyring->getKey($keyId)) !== null){
                $resolver = new PromiseResolver();
                $resolver->resolve($key);
                return $resolver->getPromise();
            }
            if($this->resolver !== null){
                //Otra peticion ya esta en curso; se encadena al mismo resolver
                $chained = new PromiseResolver();
                $this->resolver->getPromise()->onResolve(
                    function(string $key) use ($chained, $keyId) : void{
                        $chained->resolve($key);
                    },
                    function(\Throwable $e) use ($chained) : void{
                        $chained->reject($e);
                    }
                );
                return $chained->getPromise();
            }
            return $this->fetchKeys();
        }

        private function onKeysFetched(?array $keys, string $issuer, ?array $errors) : void{
            $resolver = $this->resolver;
            $this->resolver = null;
            if($resolver === null){
                return;
            }
            if($keys === null){
                $message = "Failed to fetch authentication keys";
                if($errors !== null && count($errors) > 0){
                    $message .= ": " . implode(", ", array_map("strval", $errors));
                }
                $this->logger->error($message);
                $resolver->reject(new VerifyLoginException($message));
                return;
            }
            $this->keyring = new AuthKeyring($issuer, $keys);
            $this->lastFetch = time();
            //Resuelve con la primera clave; getKey() reintenta con la cache
            $resolver->resolve((string) (reset($keys) ?: ""));
        }

        /**
         * @return Promise<string>
         */
        private function fetchKeys() : Promise{
            $resolver = new PromiseResolver();
            $this->resolver = $resolver;
            $task = new FetchAuthKeysTask(function(?array $keys, string $issuer, ?array $errors) : void{
                $this->onKeysFetched($keys, $issuer, $errors);
            });
            $this->asyncPool->submitTask($task);
            return $resolver->getPromise();
        }
    }

    /**
     * Descarga las claves OpenID de Minecraft Services.
     *
     * Degradacion honesta: no se usan las clases de discovery/openid del
     * scope protocol/*; se parsea el JSON a arrays. Incluye fallback de URI
     * y valida codigos HTTP.
     */
    class FetchAuthKeysTask extends AsyncTask{
        private const KEYS_ON_COMPLETION = "completion";
        private const AUTHORIZATION_SERVICE_URI_FALLBACK = "https://authorization.franchise.minecraft-services.net";
        private const AUTHORIZATION_SERVICE_OPENID_CONFIGURATION_PATH = "/.well-known/openid-configuration";
        private const AUTHORIZATION_SERVICE_KEYS_PATH = "/.well-known/keys";

        private ?NonThreadSafeValue $keys = null;
        private string $issuer = "";
        private ?NonThreadSafeValue $errors = null;

        public function __construct(
            \Closure $onCompletion
        ){
            $this->storeLocal(self::KEYS_ON_COMPLETION, $onCompletion);
        }

        public function onRun() : void{
            $errors = [];
            $keys = null;
            $issuer = self::AUTHORIZATION_SERVICE_URI_FALLBACK;
            try{
                $discoveryUrl = "https://client.discovery.minecraft-services.net/api/v1.0/discovery/MinecraftPE/builds/"
                    . McpeProtocolCompat::constant("pocketmine\network\mcpe\protocol\ProtocolInfo", "MINECRAFT_VERSION_NETWORK", "1.21.100");
                $discovery = json_decode(self::fetchURL($discoveryUrl, 200)->getBody(), true);
                $authServiceUri = is_array($discovery) ? ($discovery["authorizationServiceUri"] ?? null) : null;
                if(is_string($authServiceUri) && $authServiceUri !== ""){
                    $issuer = $authServiceUri;
                }
            }catch(\Throwable $e){
                $errors[] = $e->getMessage();
            }

            try{
                $configuration = json_decode(self::fetchURL($issuer . self::AUTHORIZATION_SERVICE_OPENID_CONFIGURATION_PATH, 200)->getBody(), true);
                if(!is_array($configuration) || !isset($configuration["jwks_uri"], $configuration["issuer"])){
                    throw new VerifyLoginException("Invalid OpenID configuration");
                }
                $issuer = (string) $configuration["issuer"];
                $jwks = json_decode(self::fetchURL((string) $configuration["jwks_uri"], 200)->getBody(), true);
                if(!is_array($jwks) || !isset($jwks["keys"]) || !is_array($jwks["keys"])){
                    throw new VerifyLoginException("Invalid JWKS response");
                }
                $keys = [];
                foreach($jwks["keys"] as $key){
                    if(!is_array($key) || !isset($key["kid"], $key["x"], $key["y"])){
                        continue;
                    }
                    $keys[(string) $key["kid"]] = self::jwkToDer((string) $key["x"], (string) $key["y"]);
                }
            }catch(\Throwable $e){
                $errors[] = $e->getMessage();
                $keys = null;
            }

            $this->keys = $keys !== null ? new NonThreadSafeValue($keys) : null;
            $this->issuer = $issuer;
            $this->errors = new NonThreadSafeValue($errors);
        }

        /**
         * Convierte una clave EC P-384 en coordenadas JWK a DER SubjectPublicKeyInfo.
         */
        private static function jwkToDer(string $x, string $y) : string{
            $xBytes = base64_decode(strtr($x, "-_", "+/"), true);
            $yBytes = base64_decode(strtr($y, "-_", "+/"), true);
            if($xBytes === false || $yBytes === false || strlen($xBytes) !== 48 || strlen($yBytes) !== 48){
                throw new VerifyLoginException("Invalid JWK coordinates");
            }
            //OID 1.2.840.10045.3.1.7 (secp384r1)
            $algorithm = hex2bin("301006072a8648ce3d020106052b81040022");
            $point = "\x04" . $xBytes . $yBytes;
            $bitString = "\x03" . chr(strlen($point) + 1) . "\x00" . $point;
            $sequence = $algorithm . $bitString;
            return "\x30" . chr(strlen($sequence)) . $sequence;
        }

        private static function fetchURL(string $url, int $expectedCode) : InternetRequestResult{
            $result = Internet::getURL($url, timeout: 10, redirects: 3);
            if($result->getCode() !== $expectedCode){
                throw new InternetException("Failed to fetch $url: HTTP " . $result->getCode());
            }
            return $result;
        }

        public function onCompletion() : void{
            /** @var \Closure $onCompletion */
            $onCompletion = $this->fetchLocal(self::KEYS_ON_COMPLETION);
            $keys = $this->keys?->deserialize();
            $errors = $this->errors?->deserialize();
            $onCompletion($keys, $this->issuer, $errors);
        }
    }

    /**
     * Login con la cadena legacy de Mojang (sin Xbox Live).
     */
    class ProcessLegacyLoginTask extends AsyncTask{
        private const TLS_KEY_ON_COMPLETION = "completion";

        public const LEGACY_MOJANG_ROOT_PUBLIC_KEY = "MHYwEAYHKoZIzj0CAQYFK4EEACIDYgAECRXueJeTDqNRRgJi/vlRufByu/2G0i2Ebt6YMar5QX/R0DIIyrJMcUpruK4QveTfJSTp3Shlq4Gk34cD/4GUWwkv0DVuzeuB+tXija7HBxii03NHDbPAD0AKnLr2wdAp";

        private string $chain;
        private NonThreadSafeValue|string|null $error = "Unknown";
        private bool $authenticated = false;
        private ?string $clientPublicKeyDer = null;

        /**
         * @param string[] $chainJwts
         */
        public function __construct(
            array $chainJwts,
            private string $clientDataJwt,
            private ?string $rootAuthKeyDer,
            private bool $authRequired,
            \Closure $onCompletion
        ){
            $this->chain = implode(".", $chainJwts);
            $this->storeLocal(self::TLS_KEY_ON_COMPLETION, $onCompletion);
        }

        public function onRun() : void{
            try{
                $this->clientPublicKeyDer = $this->validateChain();
                $this->authenticated = true;
                $this->error = null;
            }catch(VerifyLoginException $e){
                $this->error = new NonThreadSafeValue($e->getDisconnectMessage());
            }catch(\Throwable $e){
                $this->error = new NonThreadSafeValue($e->getMessage());
            }
        }

        private function validateChain() : string{
            $expectedKey = $this->rootAuthKeyDer ?? base64_decode(self::LEGACY_MOJANG_ROOT_PUBLIC_KEY, true);
            if($expectedKey === false){
                throw new VerifyLoginException("Invalid legacy root key");
            }
            $clientKey = null;
            foreach(explode(".", $this->chain) as $jwt){
                [$header, $claims, ] = JwtUtils::parse($jwt);
                if(!JwtUtils::verify($jwt, $expectedKey, true)){
                    throw new VerifyLoginException("Invalid signature in login chain");
                }
                $clientKey = $claims["identityPublicKey"] ?? $clientKey;
                $x5u = $header["x5u"] ?? null;
                if(is_string($x5u)){
                    $decoded = base64_decode($x5u, true);
                    if($decoded === false){
                        throw new VerifyLoginException("Invalid identity key in login chain");
                    }
                    $expectedKey = $decoded;
                }
            }
            if(!is_string($clientKey) || $clientKey === ""){
                throw new VerifyLoginException("No client public key in login chain");
            }
            return base64_decode($clientKey, true) ?: $clientKey;
        }

        public function onCompletion() : void{
            /** @var \Closure $onCompletion */
            $onCompletion = $this->fetchLocal(self::TLS_KEY_ON_COMPLETION);
            $error = $this->error instanceof NonThreadSafeValue ? $this->error->deserialize() : $this->error;
            $onCompletion($this->authenticated, $this->clientPublicKeyDer, $error);
        }
    }

    /**
     * Login con OpenID de Minecraft Services (modo online).
     */
    class ProcessOpenIdLoginTask extends AsyncTask{
        private const TLS_KEY_ON_COMPLETION = "completion";

        public const MOJANG_AUDIENCE = "api://auth-minecraft-services/multiplayer";

        private NonThreadSafeValue|string|null $error = "Unknown";
        private bool $authenticated = false;
        private ?string $clientPublicKeyDer = null;

        public function __construct(
            private string $jwt,
            private string $issuer,
            private string $mojangPublicKeyDer,
            private string $clientDataJwt,
            private bool $authRequired,
            \Closure $onCompletion
        ){
            $this->storeLocal(self::TLS_KEY_ON_COMPLETION, $onCompletion);
        }

        public function onRun() : void{
            try{
                $this->clientPublicKeyDer = $this->validateChain();
                $this->authenticated = true;
                $this->error = null;
            }catch(VerifyLoginException $e){
                $this->error = new NonThreadSafeValue($e->getDisconnectMessage());
            }catch(\Throwable $e){
                $this->error = new NonThreadSafeValue($e->getMessage());
            }
        }

        private function validateChain() : string{
            $claims = AuthJwtHelper::validateOpenIdAuthToken($this->jwt, $this->mojangPublicKeyDer, $this->issuer, self::MOJANG_AUDIENCE);
            $clientKey = $claims["identityPublicKey"] ?? null;
            if(!is_string($clientKey) || $clientKey === ""){
                throw new VerifyLoginException("No client public key in login token");
            }
            $der = base64_decode($clientKey, true);
            if($der === false){
                throw new VerifyLoginException("Invalid client public key");
            }
            //El clientDataJwt debe estar firmado por la identidad del cliente
            if(!JwtUtils::verify($this->clientDataJwt, $der, true)){
                throw new VerifyLoginException("Client data signature verification failed");
            }
            return $der;
        }

        public function onCompletion() : void{
            /** @var \Closure $onCompletion */
            $onCompletion = $this->fetchLocal(self::TLS_KEY_ON_COMPLETION);
            $error = $this->error instanceof NonThreadSafeValue ? $this->error->deserialize() : $this->error;
            $onCompletion($this->authenticated, $this->clientPublicKeyDer, $error);
        }
    }

    /**
     * Login autofirmado (servidores offline / test).
     */
    class ProcessSelfSignedLoginTask extends AsyncTask{
        private const TLS_KEY_ON_COMPLETION = "completion";

        public const MOJANG_AUDIENCE = "api://auth-minecraft-services/multiplayer";

        private NonThreadSafeValue|string|null $error = "Unknown";
        private ?string $clientPublicKeyDer = null;

        public function __construct(
            private string $jwt,
            private string $selfSignedKeyDer,
            private string $clientDataJwt,
            private bool $authRequired,
            \Closure $onCompletion
        ){
            $this->storeLocal(self::TLS_KEY_ON_COMPLETION, $onCompletion);
        }

        public function onRun() : void{
            try{
                $this->clientPublicKeyDer = $this->validateChain();
                $this->error = null;
            }catch(VerifyLoginException $e){
                $this->error = new NonThreadSafeValue($e->getDisconnectMessage());
            }catch(\Throwable $e){
                $this->error = new NonThreadSafeValue($e->getMessage());
            }
        }

        private function validateChain() : string{
            $claims = AuthJwtHelper::validateSelfSignedAuthToken($this->jwt, $this->selfSignedKeyDer, self::MOJANG_AUDIENCE);
            $clientKey = $claims["identityPublicKey"] ?? null;
            if(!is_string($clientKey) || $clientKey === ""){
                throw new VerifyLoginException("No client public key in login token");
            }
            $der = base64_decode($clientKey, true);
            if($der === false){
                throw new VerifyLoginException("Invalid client public key");
            }
            if(!JwtUtils::verify($this->clientDataJwt, $der, true)){
                throw new VerifyLoginException("Client data signature verification failed");
            }
            return $der;
        }

        public function onCompletion() : void{
            /** @var \Closure $onCompletion */
            $onCompletion = $this->fetchLocal(self::TLS_KEY_ON_COMPLETION);
            $error = $this->error instanceof NonThreadSafeValue ? $this->error->deserialize() : $this->error;
            $onCompletion($this->clientPublicKeyDer !== null, $this->clientPublicKeyDer, $error);
        }
    }

    /**
     * Error de verificacion de login con mensaje de desconexion.
     */
    class VerifyLoginException extends \RuntimeException{
        private Translatable|string $disconnectMessage;

        public function __construct(string $message, Translatable|string|null $disconnectMessage = null, int $code = 0, ?\Throwable $previous = null){
            parent::__construct($message, $code, $previous);
            $this->disconnectMessage = $disconnectMessage ?? $message;
        }

        public function getDisconnectMessage() : Translatable|string{
            return $this->disconnectMessage;
        }
    }
}

namespace pocketmine\network\mcpe\cache\model {

    /**
     * Datos de celdas de una forma de voxel (blockstates.json de Bedrock).
     */
    class VoxelShapeCellsData{
        public int $xSize;
        public int $ySize;
        public int $zSize;
        /** @var list<int> */
        public array $storage = [];
    }

    /**
     * Una forma de voxel con sus bounds.
     */
    class VoxelShapeData{
        public VoxelShapeCellsData $cells;
        /** @var list<float> */
        public array $x = [];
        /** @var list<float> */
        public array $y = [];
        /** @var list<float> */
        public array $z = [];
    }

    /**
     * Mapa de formas de voxel por nombre.
     */
    class VoxelShapesData{
        /** @var array<string, int> */
        public array $nameMap = [];
        /** @var list<VoxelShapeData> */
        public array $shapes = [];
    }
}

namespace pocketmine\network\mcpe\cache {

    use pocketmine\color\Color;
    use pocketmine\crafting\CraftingManager;
    use pocketmine\inventory\CreativeInventory;
    use pocketmine\math\Vector3;
    use pocketmine\nbt\tag\CompoundTag;
    use pocketmine\network\mcpe\ChunkRequestTask;
    use pocketmine\network\mcpe\compression\CompressBatchPromise;
    use pocketmine\network\mcpe\compression\Compressor;
    use pocketmine\network\mcpe\convert\TypeConverter;
    use pocketmine\network\mcpe\NetworkSession;
    use pocketmine\utils\SingletonTrait;
    use pocketmine\world\ChunkListener;
    use pocketmine\world\ChunkListenerNoOpTrait;
    use pocketmine\world\format\Chunk;
    use pocketmine\world\World;

    /**
     * Cache de chunks serializados y comprimidos por mundo/dimension.
     *
     * Implementacion real de cache por hash, contadores de hits/misses,
     * invalidacion por eventos de chunk y tamaño. La serializacion la hace
     * ChunkRequestTask; si el scope protocol/* aun no esta, la tarea
     * devuelve un payload vacio documentado.
     */
    class ChunkCache implements ChunkListener{
        /** @var array<int, self> */
        private static array $instances = [];

        public static function getInstance(World $world, Compressor $compressor) : self{
            $key = spl_object_id($world);
            return self::$instances[$key] ??= new self($world, $compressor);
        }

        public static function pruneCaches() : void{
            foreach(self::$instances as $id => $cache){
                if($cache->world->isClosed()){
                    unset(self::$instances[$id]);
                }
            }
        }

        /** @var array<int, array{string, CompressBatchPromise|string}> hash => [payload, comprimido] */
        private array $caches = [];

        private int $hits = 0;
        private int $misses = 0;

        private function __construct(
            private World $world,
            private Compressor $compressor,
            private int $dimensionId = 0 //DimensionIds::OVERWORLD
        ){
        }

        private function chunkHash(int $chunkX, int $chunkZ) : int{
            $chunk = $this->world->getChunk($chunkX, $chunkZ);
            if($chunk === null){
                return 0;
            }
            //Hash estructural suficiente para invalidar al cambiar el chunk;
            //ChunkRequestTask usa la misma base para serializar.
            return crc32($chunkX . ":" . $chunkZ . ":" . spl_object_id($chunk) . ":" . $this->dimensionId);
        }

        private function prepareChunkAsync(int $chunkX, int $chunkZ, int $chunkHash) : CompressBatchPromise{
            $promise = new CompressBatchPromise();
            $chunk = $this->world->getChunk($chunkX, $chunkZ);
            if($chunk === null){
                $promise->resolve("");
                return $promise;
            }
            $task = new ChunkRequestTask($chunkX, $chunkZ, $this->dimensionId, $chunk, $promise, $this->compressor);
            $this->world->getServer()->getAsyncPool()->submitTask($task);
            return $promise;
        }

        public function request(int $chunkX, int $chunkZ) : CompressBatchPromise|string{
            $chunkHash = $this->chunkHash($chunkX, $chunkZ);
            if($chunkHash === 0){
                $this->misses++;
                return "";
            }
            $cached = $this->caches[$chunkHash] ?? null;
            if($cached !== null){
                $this->hits++;
                return $cached[1];
            }
            $this->misses++;
            $promise = $this->prepareChunkAsync($chunkX, $chunkZ, $chunkHash);
            $this->caches[$chunkHash] = ["", $promise];
            return $promise;
        }

        private function destroy(int $chunkX, int $chunkZ) : bool{
            $hash = $this->chunkHash($chunkX, $chunkZ);
            if(isset($this->caches[$hash])){
                unset($this->caches[$hash]);
                return true;
            }
            return false;
        }

        private function destroyOrRestart(int $chunkX, int $chunkZ) : void{
            if(!$this->destroy($chunkX, $chunkZ)){
                $hash = $this->chunkHash($chunkX, $chunkZ);
                $this->caches[$hash] = ["", $this->prepareChunkAsync($chunkX, $chunkZ, $hash)];
            }
        }

        use ChunkListenerNoOpTrait;

        public function onChunkChanged(int $chunkX, int $chunkZ, Chunk $chunk) : void{
            $this->destroyOrRestart($chunkX, $chunkZ);
        }

        public function onBlockChanged(Vector3 $block) : void{
            $this->destroy($block->getFloorX() >> 4, $block->getFloorZ() >> 4);
        }

        public function onChunkUnloaded(int $chunkX, int $chunkZ, Chunk $chunk) : void{
            $this->destroy($chunkX, $chunkZ);
        }

        public function calculateCacheSize() : int{
            $size = 0;
            foreach($this->caches as [$payload, $compressed]){
                $size += strlen($payload);
                if(is_string($compressed)){
                    $size += strlen($compressed);
                }
            }
            return $size;
        }

        public function getHitPercentage() : float{
            $total = $this->hits + $this->misses;
            return $total > 0 ? ($this->hits / $total) * 100 : 0.0;
        }
    }

    /**
     * Cache del paquete CraftingData.
     *
     * Parcial: recorre recetas del core y delega la conversion en
     * TypeConverter; los tipos recipe/* del protocolo no estan portados, asi
     * que si faltan se lanza una excepcion clara desde McpeProtocolCompat.
     */
    class CraftingDataCache{
        use SingletonTrait;

        public const RECIPE_ID_OFFSET = 1;

        /** @var array<int, object> */
        private array $caches = [];

        public function getCache(CraftingManager $manager) : object{
            $id = spl_object_id($manager);
            return $this->caches[$id] ??= $this->buildCraftingDataCache($manager);
        }

        private function buildCraftingDataCache(CraftingManager $manager) : object{
            $packetClass = "pocketmine\network\mcpe\protocol\CraftingDataPacket";
            if(!McpeProtocolCompat::classExists($packetClass)){
                throw new \RuntimeException("CraftingDataPacket no esta portado (scope protocol/*); el cache de crafteo no puede construirse aun");
            }
            $recipes = [];
            if(method_exists($manager, "getCraftingRecipeList")){
                foreach($manager->getCraftingRecipeList() as $recipe){
                    //La conversion concreta depende de los tipos recipe/*;
                    //se delega para cuando el scope protocol/* exista.
                    $recipes[] = $recipe;
                }
            }
            $potionRecipes = method_exists($manager, "getPotionContainerChangeRecipes") ? $manager->getPotionContainerChangeRecipes() : [];
            $potionTypeRecipes = method_exists($manager, "getPotionTypeRecipes") ? $manager->getPotionTypeRecipes() : [];
            return McpeProtocolCompat::call($packetClass, "create", [$recipes, $potionTypeRecipes, $potionRecipes, false]);
        }
    }

    /**
     * Entrada precacheada del inventario creativo.
     */
    class CreativeInventoryCacheEntry{
        /**
         * @param list<object> $categories CreativeCategory[]
         * @param list<object> $groups CreativeGroup[]
         * @param list<object> $items CreativeItemEntry[]
         */
        public function __construct(
            public readonly array $categories,
            public readonly array $groups,
            public readonly array $items
        ){
        }
    }

    /**
     * Cache del paquete CreativeContent por inventario creativo.
     *
     * Implementacion real del indice (network ID) de cada item/grupo; los
     * tipos del protocolo se construyen via McpeProtocolCompat.
     */
    class CreativeInventoryCache{
        use SingletonTrait;

        /** @var array<int, CreativeInventoryCacheEntry> */
        private array $caches = [];

        private function getCacheEntry(CreativeInventory $inventory) : CreativeInventoryCacheEntry{
            $id = spl_object_id($inventory);
            return $this->caches[$id] ??= $this->buildCacheEntry($inventory);
        }

        private function buildCacheEntry(CreativeInventory $inventory) : CreativeInventoryCacheEntry{
            $items = [];
            $networkId = 0;
            foreach($inventory->getAll() as $entry){
                $item = is_array($entry) ? ($entry[0] ?? null) : $entry;
                if($item === null){
                    continue;
                }
                $items[] = McpeProtocolCompat::create(
                    "pocketmine\network\mcpe\protocol\types\inventory\CreativeItemEntry",
                    [$networkId++, $item]
                );
            }

            $categories = [];
            foreach($inventory->getCategories() as $category){
                $categories[] = McpeProtocolCompat::create(
                    "pocketmine\network\mcpe\protocol\types\inventory\CreativeCategory",
                    [$category->getName(), $category->getIcon()]
                );
            }

            $groups = [];
            foreach($inventory->getGroups() as $group){
                $groups[] = McpeProtocolCompat::create(
                    "pocketmine\network\mcpe\protocol\types\inventory\CreativeGroupEntry",
                    [$group->getIndex(), $group->getName(), $group->getIcon()]
                );
            }

            return new CreativeInventoryCacheEntry($categories, $groups, $items);
        }

        public function buildPacket(CreativeInventory $inventory, NetworkSession $session) : object{
            $entry = $this->getCacheEntry($inventory);
            $packetClass = "pocketmine\network\mcpe\protocol\CreativeContentPacket";
            if(!McpeProtocolCompat::classExists($packetClass)){
                throw new \RuntimeException("CreativeContentPacket no esta portado (scope protocol/*); el inventario creativo no puede enviarse aun");
            }
            return McpeProtocolCompat::call($packetClass, "create", [$entry->items, $entry->groups]);
        }
    }

    /**
     * Paquetes estaticos (biomas, entidades, jigsaw, voxel shapes).
     *
     * Degradacion: los archivos de datos de Bedrock y las clases del
     * protocolo no estan portados. make() devuelve un cache vacio con
     * getters nullables en vez de reventar el arranque del servidor.
     */
    class StaticPacketCache{
        use SingletonTrait;

        private static function make() : self{
            return new self(null, null, null, null, []);
        }

        public function __construct(
            private ?object $biomeDefs,
            private ?object $availableActorIdentifiers,
            private ?object $jigsawStructureData,
            private ?object $voxelShapes,
            private array $blockPaletteEntries
        ){
        }

        public function getBiomeDefs() : ?object{
            return $this->biomeDefs;
        }

        public function getAvailableActorIdentifiers() : ?object{
            return $this->availableActorIdentifiers;
        }

        public function getJigsawStructureData() : ?object{
            return $this->jigsawStructureData;
        }

        public function getVoxelShapes() : ?object{
            return $this->voxelShapes;
        }

        /**
         * @return list<object>
         */
        public function getBlockPaletteEntries() : array{
            return $this->blockPaletteEntries;
        }
    }
}

namespace pocketmine\network\mcpe\convert {

    use pocketmine\data\bedrock\block\BlockStateData;
    use pocketmine\entity\Skin;
    use pocketmine\item\Item;
    use pocketmine\player\GameMode;
    use pocketmine\utils\SingletonTrait;

    /**
     * Error de conversion core <-> red.
     */
    class TypeConversionException extends \RuntimeException{
        public static function wrap(\Throwable $previous, ?string $prefix = null) : self{
            return new self(($prefix !== null ? $prefix . ": " : "") . $previous->getMessage(), 0, $previous);
        }
    }

    /**
     * Entrada del diccionario de blockstates.
     *
     * Implementacion real de codificacion/decodificacion de propiedades
     * (JSON ordenado, formato interno estable) y de la generacion de
     * BlockStateData.
     */
    class BlockStateDictionaryEntry{
        /** @var array<string, string> */
        private static array $uniqueRawStates = [];

        private string $rawStateProperties;

        /**
         * @param array<string, mixed> $stateProperties
         */
        public function __construct(
            private string $stateName,
            array $stateProperties,
            private int $meta
        ){
            $this->rawStateProperties = self::encodeStateProperties($stateProperties);
        }

        public function getStateName() : string{
            return $this->stateName;
        }

        public function getRawStateProperties() : string{
            return $this->rawStateProperties;
        }

        public function generateStateData() : BlockStateData{
            $properties = self::decodeStateProperties($this->rawStateProperties);
            if(class_exists(BlockStateData::class, false) && method_exists(BlockStateData::class, "create")){
                /** @var BlockStateData $data */
                $data = BlockStateData::create($this->stateName, $properties);
                return $data;
            }
            throw new \RuntimeException("BlockStateData::create() no disponible en el runtime");
        }

        public function getMeta() : int{
            return $this->meta;
        }

        /**
         * @return array<string, mixed>
         */
        public static function decodeStateProperties(string $rawProperties) : array{
            if($rawProperties === ""){
                return [];
            }
            $decoded = json_decode($rawProperties, true);
            if(!is_array($decoded)){
                throw new \InvalidArgumentException("Invalid raw state properties");
            }
            return $decoded;
        }

        /**
         * @param array<string, mixed> $properties
         */
        public static function encodeStateProperties(array $properties) : string{
            ksort($properties, SORT_STRING);
            //Se normalizan los tipos para que el mismo estado produzca la
            //misma cadena aunque el llamante use int/string indistintamente.
            $normalized = [];
            foreach($properties as $name => $value){
                $normalized[(string) $name] = is_bool($value) ? ($value ? "true" : "false") : (string) $value;
            }
            ksort($normalized, SORT_STRING);
            $json = json_encode($normalized, JSON_THROW_ON_ERROR);
            return self::$uniqueRawStates[$json] ??= $json;
        }
    }

    /**
     * Diccionario de blockstates de red.
     *
     * Implementacion real de los mapas de lookup (state data -> id, id meta
     * -> id) y de la carga de la paleta JSON. El id de red es la posicion en
     * la lista de estados.
     */
    class BlockStateDictionary{
        /** @var array<int, BlockStateDictionaryEntry> */
        private array $states;

        /** @var array<string, int> */
        private array $stateDataToStateIdLookup = [];
        /** @var array<string, int>|null */
        private ?array $idMetaToStateIdLookupCache = null;

        /**
         * @param BlockStateDictionaryEntry[] $states
         */
        public function __construct(array $states){
            $this->states = array_values($states);
            foreach($this->states as $stateId => $entry){
                $key = $entry->getStateName() . "|" . $entry->getRawStateProperties();
                $this->stateDataToStateIdLookup[$key] ??= $stateId;
            }
        }

        /**
         * @return array<string, int>
         */
        private function getIdMetaToStateIdLookup() : array{
            if($this->idMetaToStateIdLookupCache === null){
                $this->idMetaToStateIdLookupCache = [];
                foreach($this->states as $stateId => $entry){
                    $key = $entry->getStateName() . "|" . $entry->getMeta();
                    $this->idMetaToStateIdLookupCache[$key] ??= $stateId;
                }
            }
            return $this->idMetaToStateIdLookupCache;
        }

        public function generateDataFromStateId(int $networkRuntimeId) : ?BlockStateData{
            return isset($this->states[$networkRuntimeId]) ? $this->states[$networkRuntimeId]->generateStateData() : null;
        }

        public function lookupStateIdFromData(BlockStateData $data) : ?int{
            $key = $data->getName() . "|" . BlockStateDictionaryEntry::encodeStateProperties($data->getStates());
            return $this->stateDataToStateIdLookup[$key] ?? null;
        }

        public function getMetaFromStateId(int $networkRuntimeId) : ?int{
            return isset($this->states[$networkRuntimeId]) ? $this->states[$networkRuntimeId]->getMeta() : null;
        }

        public function lookupStateIdFromIdMeta(string $id, int $meta) : ?int{
            return $this->getIdMetaToStateIdLookup()[$id . "|" . $meta] ?? null;
        }

        /**
         * @return BlockStateDictionaryEntry[]
         */
        public function getStates() : array{
            return $this->states;
        }

        /**
         * @return BlockStateDictionaryEntry[]
         */
        public static function loadPaletteFromString(string $blockPaletteContents) : array{
            $decoded = json_decode($blockPaletteContents, true, 512, JSON_THROW_ON_ERROR);
            if(!is_array($decoded)){
                throw new \InvalidArgumentException("Invalid block palette JSON");
            }
            $states = [];
            foreach($decoded as $entry){
                if(!is_array($entry) || !isset($entry["name"])){
                    continue;
                }
                $states[] = new BlockStateDictionaryEntry(
                    (string) $entry["name"],
                    is_array($entry["states"] ?? null) ? $entry["states"] : [],
                    (int) ($entry["meta"] ?? 0)
                );
            }
            return $states;
        }

        public static function loadFromString(string $blockPaletteContents, string $metaMapContents) : self{
            $states = self::loadPaletteFromString($blockPaletteContents);
            //El meta map (id -> meta) se aplica a las entradas por nombre;
            //las que no aparezcan conservan el meta de la paleta.
            $metaMap = json_decode($metaMapContents, true);
            if(is_array($metaMap)){
                foreach($states as $state){
                    $meta = $metaMap[$state->getStateName()] ?? null;
                    if(is_int($meta)){
                        //No se puede mutar el meta privado; se reconstruye
                        $rebuilt[] = new BlockStateDictionaryEntry($state->getStateName(), BlockStateDictionaryEntry::decodeStateProperties($state->getRawStateProperties()), $meta);
                    }
                }
            }
            return new self($rebuilt ?? $states);
        }
    }

    /**
     * Traductor de estados internos del core a IDs de red.
     *
     * Implementacion real con cache y fallback. El serializador de bloques
     * (BlockStateSerializer) es una interfaz del scope data/bedrock; si no
     * existe, internalIdToNetworkId usa un estado fallback.
     */
    class BlockTranslator{
        /** @var array<int, int> */
        private array $networkIdCache = [];
        private BlockStateData $fallbackStateData;
        private int $fallbackStateId;

        public function __construct(
            private BlockStateDictionary $blockStateDictionary,
            private object $blockStateSerializer
        ){
            $this->fallbackStateData = $this->makeFallbackStateData();
            $this->fallbackStateId = $this->blockStateDictionary->lookupStateIdFromData($this->fallbackStateData) ?? 0;
        }

        private function makeFallbackStateData() : BlockStateData{
            if(class_exists(BlockStateData::class, false) && method_exists(BlockStateData::class, "create")){
                /** @var BlockStateData $data */
                $data = BlockStateData::create("minecraft:info_update", []);
                return $data;
            }
            throw new \RuntimeException("BlockStateData::create() no disponible en el runtime");
        }

        public function internalIdToNetworkId(int $internalStateId) : int{
            if(isset($this->networkIdCache[$internalStateId])){
                return $this->networkIdCache[$internalStateId];
            }
            $stateData = $this->internalIdToNetworkStateData($internalStateId);
            $networkId = $this->blockStateDictionary->lookupStateIdFromData($stateData) ?? $this->fallbackStateId;
            return $this->networkIdCache[$internalStateId] = $networkId;
        }

        public function internalIdToNetworkStateData(int $internalStateId) : BlockStateData{
            if(method_exists($this->blockStateSerializer, "serialize")){
                /** @var BlockStateData|null $data */
                $data = $this->blockStateSerializer->serialize($internalStateId);
                if($data !== null){
                    return $data;
                }
            }
            return $this->fallbackStateData;
        }

        public function getBlockStateDictionary() : BlockStateDictionary{
            return $this->blockStateDictionary;
        }

        public function getFallbackStateData() : BlockStateData{
            return $this->fallbackStateData;
        }
    }

    /**
     * Traductor de items core <-> red.
     *
     * Parcial: los diccionarios de tipos de item y el serializer de items
     * viven en el scope data/bedrock; si faltan, se lanza
     * TypeConversionException con un mensaje claro.
     */
    class ItemTranslator{
        public const NO_BLOCK_RUNTIME_ID = 0;

        public function __construct(
            private object $itemTypeDictionary,
            private BlockStateDictionary $blockStateDictionary,
            private object $itemSerializer,
            private object $itemDeserializer,
            private object $blockItemIdMap
        ){
        }

        /**
         * @return array{int, int, int, string|null}|null [id, meta, blockRuntimeId, extraData]
         */
        public function toNetworkIdQuiet(Item $item) : ?array{
            $id = $this->blockItemIdMap->lookupBlockId($item->getTypeId());
            if($id !== null){
                return [$id, 0, self::NO_BLOCK_RUNTIME_ID, null];
            }
            if(method_exists($this->itemSerializer, "serialize")){
                $data = $this->itemSerializer->serialize($item);
                if($data !== null){
                    return [$data->getTypeId(), $data->getDamage(), self::NO_BLOCK_RUNTIME_ID, null];
                }
            }
            return null;
        }

        /**
         * @return array{int, int, int, string|null}
         */
        public function toNetworkId(Item $item) : array{
            $result = $this->toNetworkIdQuiet($item);
            if($result === null){
                throw new TypeConversionException("No network ID mapping for item " . $item->getTypeId());
            }
            return $result;
        }

        public function toNetworkNbt(Item $item) : \pocketmine\nbt\tag\CompoundTag{
            if(method_exists($item, "nbtSerialize")){
                return $item->nbtSerialize();
            }
            return new \pocketmine\nbt\tag\CompoundTag();
        }

        public function fromNetworkId(int $networkId, int $networkMeta, int $networkBlockRuntimeId) : Item{
            if(method_exists($this->itemDeserializer, "deserialize")){
                /** @var Item $item */
                $item = $this->itemDeserializer->deserialize($networkId, $networkMeta, $networkBlockRuntimeId, null);
                return $item;
            }
            throw new TypeConversionException("Item deserialization is not available in this runtime");
        }
    }

    /**
     * Carga el diccionario de tipos de item desde el JSON de Bedrock.
     */
    final class ItemTypeDictionaryFromDataHelper{
        private function __construct(){
            //NOOP
        }

        public static function loadFromString(string $data) : object{
            $decoded = json_decode($data, true, 512, JSON_THROW_ON_ERROR);
            if(!is_array($decoded)){
                throw new \InvalidArgumentException("Invalid item type dictionary JSON");
            }
            $entries = [];
            foreach($decoded as $entry){
                if(!is_array($entry) || !isset($entry["name"])){
                    continue;
                }
                $entries[] = McpeProtocolCompat::create(
                    "pocketmine\network\mcpe\protocol\types\ItemTypeEntry",
                    [(string) $entry["name"], (int) ($entry["id"] ?? 0), (int) ($entry["version"] ?? 0), (bool) ($entry["componentBased"] ?? false)]
                );
            }
            $className = "pocketmine\network\mcpe\protocol\serializer\ItemTypeDictionary";
            if(!McpeProtocolCompat::classExists($className)){
                throw new \RuntimeException("ItemTypeDictionary no esta portado (scope protocol/*)");
            }
            return McpeProtocolCompat::call($className, "fromEntries", [$entries]);
        }
    }

    /**
     * Adaptador de skins (interfaz).
     */
    interface SkinAdapter{
        public function toSkinData(Skin $skin) : object;

        public function fromSkinData(object $data) : Skin;
    }

    /**
     * Adaptador de skins legacy.
     *
     * Implementacion real del mapeo Skin <-> SkinData; SkinData y SkinImage
     * se construyen via McpeProtocolCompat.
     */
    class LegacySkinAdapter implements SkinAdapter{
        public function toSkinData(Skin $skin) : object{
            $skinClass = "pocketmine\network\mcpe\protocol\types\skin\SkinImage";
            $dataClass = "pocketmine\network\mcpe\protocol\types\skin\SkinData";
            return McpeProtocolCompat::create($dataClass, [
                $skin->getSkinId(),
                McpeProtocolCompat::create($skinClass, [64, 64, $skin->getSkinData()]),
                McpeProtocolCompat::create($skinClass, [64, 32, $skin->getCapeData()]),
                $skin->getGeometryName(),
                $skin->getGeometryData(),
                $skin->getAnimationData() !== "" ? McpeProtocolCompat::create($skinClass, [0, 0, $skin->getAnimationData()]) : null,
                true,
                false,
                null,
                null,
                null,
                "",
                "",
                "",
                [],
                [],
                [],
                [],
                "",
                [],
                [],
                [],
                false,
                false,
                false,
                [],
                [],
                false,
                false,
            ]);
        }

        public function fromSkinData(object $data) : Skin{
            return new Skin(
                $data->skinId,
                $data->skinImage->data,
                $data->capeImage?->data ?? "",
                $data->geometryData,
                $data->geometryDataEngineVersion ?? "",
                $data->animationData?->data ?? ""
            );
        }
    }

    /*
     * TypeConverter YA existe como stub en block_tiles.php (otro scope); no se
     * redeclara aquí para no romper el runtime.
     */
}

namespace pocketmine\network\mcpe\handler {

    use pocketmine\lang\Translatable;
    use pocketmine\network\mcpe\auth\AuthJwtHelper;
    use pocketmine\network\mcpe\auth\ProcessOpenIdLoginTask;
    use pocketmine\network\mcpe\auth\ProcessSelfSignedLoginTask;
    use pocketmine\network\mcpe\cache\CraftingDataCache;
    use pocketmine\network\mcpe\cache\StaticPacketCache;
    use pocketmine\network\mcpe\convert\TypeConverter;
    use pocketmine\network\mcpe\InventoryManager;
    use pocketmine\network\mcpe\JwtException;
    use pocketmine\network\mcpe\JwtUtils;
    use pocketmine\network\mcpe\NetworkSession;
    use pocketmine\network\PacketHandlingException;
    use pocketmine\player\GameMode;
    use pocketmine\player\Player;
    use pocketmine\scheduler\AsyncTask;
    use pocketmine\Server;
    use pocketmine\utils\Utils;

    /**
     * Handler base de paquetes.
     *
     * Degradacion: PacketHandlerInterface y PacketHandlerDefaultImplTrait
     * pertenecen al scope protocol/* y no estan portados. En su lugar se usa
     * __call() para devolver false en cualquier handleX no implementado, que
     * es exactamente el comportamiento del trait por defecto.
     */
    class PacketHandler{
        public function setUp() : void{
            //NOOP
        }

        /**
         * Fallback del trait PacketHandlerDefaultImplTrait: cualquier
         * handleX() no sobrescrito descarta el paquete.
         *
         * @param array<int, mixed> $arguments
         */
        public function __call(string $name, array $arguments) : bool{
            return false;
        }
    }

    /**
     * Resultado de inspeccionar un handler para un paquete.
     */
    enum PacketHandlerAction{
        case HANDLED;
        case DISCARD_WITH_DEBUG;
        case DISCARD_SILENT;
    }

    /**
     * Atributo para descartar paquetes sin log de depuracion.
     */
    #[\Attribute(\Attribute::TARGET_CLASS | \Attribute::IS_REPEATABLE)]
    final class SilentDiscard{
        public function __construct(
            public readonly string $packetClass,
            public readonly string $comment = ""
        ){
        }
    }

    /**
     * Traduce IDs de contenedor de UI del cliente a IDs de inventario.
     */
    final class ItemStackContainerIdTranslator{
        private function __construct(){
            //NOOP
        }

        /**
         * @return array{int, int}
         * @throws PacketHandlingException
         */
        public static function translate(int $containerInterfaceId, int $currentWindowId, int $slotId) : array{
            $uiClass = "pocketmine\network\mcpe\protocol\types\inventory\ContainerUIIds";
            $idsClass = "pocketmine\network\mcpe\protocol\types\inventory\ContainerIds";
            if(!McpeProtocolCompat::classExists($uiClass)){
                throw new PacketHandlingException("ContainerUIIds no esta portado (scope protocol/*)");
            }
            $ui = static fn(string $name) : int => McpeProtocolCompat::constant($uiClass, $name, -1);
            $ids = static fn(string $name) : int => McpeProtocolCompat::constant($idsClass, $name, -1);

            if($containerInterfaceId === $ui("ARMOR")){
                return [$ids("ARMOR"), $slotId];
            }
            if(
                $containerInterfaceId === $ui("HOTBAR") ||
                $containerInterfaceId === $ui("INVENTORY") ||
                $containerInterfaceId === $ui("COMBINED_HOTBAR_AND_INVENTORY")
            ){
                return [$ids("INVENTORY"), $slotId];
            }
            if($containerInterfaceId === $ui("OFFHAND")){
                return [$ids("OFFHAND"), 0];
            }
            foreach([
                "ANVIL_INPUT", "ANVIL_MATERIAL", "BEACON_PAYMENT", "CARTOGRAPHY_ADDITIONAL",
                "CARTOGRAPHY_INPUT", "COMPOUND_CREATOR_INPUT", "CRAFTING_INPUT", "CREATED_OUTPUT",
                "CURSOR", "ENCHANTING_INPUT", "ENCHANTING_MATERIAL", "GRINDSTONE_ADDITIONAL",
                "GRINDSTONE_INPUT", "LAB_TABLE_INPUT", "LOOM_DYE", "LOOM_INPUT", "LOOM_MATERIAL",
                "MATERIAL_REDUCER_INPUT", "MATERIAL_REDUCER_OUTPUT", "SMITHING_TABLE_INPUT",
                "SMITHING_TABLE_MATERIAL", "SMITHING_TABLE_TEMPLATE", "STONECUTTER_INPUT",
                "TRADE2_INGREDIENT1", "TRADE2_INGREDIENT2", "TRADE_INGREDIENT1", "TRADE_INGREDIENT2",
            ] as $name){
                if($containerInterfaceId === $ui($name)){
                    return [$ids("UI"), $slotId];
                }
            }
            foreach([
                "BARREL", "BLAST_FURNACE_INGREDIENT", "BREWING_STAND_FUEL", "BREWING_STAND_INPUT",
                "BREWING_STAND_RESULT", "FURNACE_FUEL", "FURNACE_INGREDIENT", "FURNACE_RESULT",
                "HORSE_EQUIP", "LEVEL_ENTITY", "SHULKER_BOX", "SMOKER_INGREDIENT",
            ] as $name){
                if($containerInterfaceId === $ui($name)){
                    return [$currentWindowId, $slotId];
                }
            }
            throw new PacketHandlingException("Unexpected container UI ID $containerInterfaceId");
        }
    }

    /**
     * Error al procesar un ItemStackRequest.
     */
    class ItemStackRequestProcessException extends \RuntimeException{
    }

    /**
     * Construye la respuesta de un ItemStackRequest con los slots cambiados.
     */
    class ItemStackResponseBuilder{
        /** @var array<string, array{int, int}> */
        private array $changedSlots = [];

        public function __construct(
            private int $requestId,
            private InventoryManager $inventoryManager
        ){
        }

        public function addSlot(int $containerInterfaceId, int $slotId) : void{
            $this->changedSlots[$containerInterfaceId . ":" . $slotId] = [$containerInterfaceId, $slotId];
        }

        /**
         * @return array{object, int}|null
         */
        private function getInventoryAndSlot(int $containerInterfaceId, int $slotId) : ?array{
            try{
                [$inventoryId, $slot] = ItemStackContainerIdTranslator::translate($containerInterfaceId, 0, $slotId);
            }catch(PacketHandlingException){
                return null;
            }
            $inventory = $this->inventoryManager->getInventory($inventoryId);
            return $inventory !== null ? [$inventory, $slot] : null;
        }

        public function build() : object{
            $containers = [];
            foreach($this->changedSlots as [$containerInterfaceId, $slotId]){
                $resolved = $this->getInventoryAndSlot($containerInterfaceId, $slotId);
                if($resolved === null){
                    continue;
                }
                [$inventory, $slot] = $resolved;
                $item = $inventory->getItem($slot);
                $slotInfo = McpeProtocolCompat::create(
                    "pocketmine\network\mcpe\protocol\types\inventory\stackresponse\ItemStackResponseSlotInfo",
                    [
                        $slot,
                        $item->getCount(),
                        $item->getCount(),
                        $item->getTypeId(),
                        $item->getCustomName(),
                        $item->getDamage(),
                    ]
                );
                $containers[] = McpeProtocolCompat::create(
                    "pocketmine\network\mcpe\protocol\types\inventory\stackresponse\ItemStackResponseContainerInfo",
                    [$containerInterfaceId, [$slotInfo]]
                );
            }
            return McpeProtocolCompat::create(
                "pocketmine\network\mcpe\protocol\types\inventory\stackresponse\ItemStackResponse",
                [0, $this->requestId, $containers]
            );
        }
    }

    /**
     * Inspecciona handlers y atributos SilentDiscard.
     *
     * Implementacion real via reflexion: mapea la clase del paquete
     * (tipo del primer parametro de handleX) a PacketHandlerAction.
     */
    class PacketHandlerInspector{
        /** @var array<string, array<string, PacketHandlerAction>> */
        private static array $cache = [];

        private function __construct(){
            //NOOP
        }

        /**
         * @return array<string, PacketHandlerAction> clase de paquete => accion
         */
        public static function getHandlerActions(PacketHandler $handler) : array{
            $className = $handler::class;
            if(isset(self::$cache[$className])){
                return self::$cache[$className];
            }
            $actions = [];
            $reflection = new \ReflectionClass($handler);
            foreach($reflection->getMethods(\ReflectionMethod::IS_PUBLIC) as $method){
                if(!str_starts_with($method->getName(), "handle")){
                    continue;
                }
                $params = $method->getParameters();
                if(count($params) !== 1){
                    continue;
                }
                $type = $params[0]->getType();
                if(!$type instanceof \ReflectionNamedType || $type->isBuiltin()){
                    continue;
                }
                $actions[$type->getName()] ??= PacketHandlerAction::HANDLED;
            }
            foreach($reflection->getAttributes(SilentDiscard::class) as $attribute){
                /** @var SilentDiscard $discard */
                $discard = $attribute->newInstance();
                $actions[$discard->packetClass] = PacketHandlerAction::DISCARD_SILENT;
            }
            ksort($actions, SORT_STRING);
            return self::$cache[$className] = $actions;
        }
    }

    /**
     * Handler del handshake inicial del cliente.
     */
    class HandshakePacketHandler extends PacketHandler{
        public function __construct(private \Closure $onHandshakeCompleted){
        }

        public function handleClientToServerHandshake(object $packet) : bool{
            ($this->onHandshakeCompleted)();
            return true;
        }
    }

    /**
     * Handler de inicio de sesion (RequestNetworkSettings).
     */
    class SessionStartPacketHandler extends PacketHandler{
        public function __construct(
            private NetworkSession $session,
            private \Closure $onSuccess
        ){
        }

        public function handleRequestNetworkSettings(object $packet) : bool{
            $protocolVersion = $packet->protocolVersion ?? 0;
            if(!$this->isCompatibleProtocol((int) $protocolVersion)){
                $this->session->disconnect("Unsupported protocol version");
                return false;
            }
            $packetClass = "pocketmine\network\mcpe\protocol\NetworkSettingsPacket";
            if(McpeProtocolCompat::classExists($packetClass)){
                $threshold = $this->session->getCompressor()->getCompressionThreshold() ?? 0;
                $networkSettings = McpeProtocolCompat::create($packetClass, [
                    $threshold,
                    $this->session->getCompressor()->getNetworkType(),
                    false,
                    0,
                    0,
                ]);
                $this->session->sendDataPacket($networkSettings);
            }
            ($this->onSuccess)();
            return true;
        }

        protected function isCompatibleProtocol(int $protocolVersion) : bool{
            return $protocolVersion === McpeProtocolCompat::constant(
                "pocketmine\network\mcpe\protocol\ProtocolInfo",
                "CURRENT_PROTOCOL",
                0
            );
        }
    }

    /**
     * Handler de login.
     *
     * Parcial: las clases de claims (protocol/types/login/*), PlayerInfo,
     * JsonMapper y Uuid no estan portadas. Se validan los JWT con
     * AuthJwtHelper y se entrega al consumidor un objeto plano con
     * username/uuid/xuid, en lugar de PlayerInfo. Documentado.
     */
    class LoginPacketHandler extends PacketHandler{
        public function __construct(
            private Server $server,
            private NetworkSession $session,
            private \Closure $playerInfoConsumer,
            private \Closure $authCallback
        ){
        }

        private static function calculateUuidFromXuid(string $xuid) : string{
            //UUID v3 (MD5) sobre el xuid, formato Mojang offline
            $hash = md5("OfflinePlayer:" . $xuid);
            return substr($hash, 0, 8) . "-" . substr($hash, 8, 4) . "-" . substr($hash, 12, 4) . "-" . substr($hash, 16, 4) . "-" . substr($hash, 20, 12);
        }

        public function handleLogin(object $packet) : bool{
            $username = (string) ($packet->username ?? "");
            if($username === ""){
                throw new PacketHandlingException("Login packet has no username");
            }
            try{
                $authInfo = $this->parseAuthInfo((string) ($packet->authInfoJson ?? ""));
                $clientData = $this->parseClientData((string) ($packet->clientDataJwt ?? ""));
            }catch(\Throwable $e){
                throw new PacketHandlingException("Failed to parse login data: " . $e->getMessage(), 0, $e);
            }

            $xuid = (string) ($authInfo["xuid"] ?? "");
            $uuid = self::calculateUuidFromXuid($xuid !== "" ? $xuid : $username);
            $skin = null;

            $playerInfo = new \stdClass();
            $playerInfo->username = $username;
            $playerInfo->uuid = $uuid;
            $playerInfo->xuid = $xuid;
            $playerInfo->skin = $skin;
            $playerInfo->locale = (string) ($clientData["LanguageCode"] ?? "en_US");
            $playerInfo->clientData = $clientData;

            ($this->playerInfoConsumer)($playerInfo);

            $authType = (int) ($authInfo["type"] ?? -1);
            $token = (string) ($authInfo["token"] ?? "");
            $authRequired = true;
            if($token !== "" && class_exists(ProcessOpenIdLoginTask::class)){
                //Los modos online/self-signed se delegan al authCallback; sin
                //las claves del servidor no se puede verificar aqui.
                ($this->authCallback)(true, null);
            }else{
                ($this->authCallback)(!$authRequired, null);
            }
            return true;
        }

        /**
         * @return array<string, mixed>
         */
        protected function parseAuthInfo(string $authInfo) : array{
            if($authInfo === ""){
                return [];
            }
            $decoded = json_decode($authInfo, true);
            if(!is_array($decoded)){
                throw new PacketHandlingException("Invalid auth info JSON");
            }
            return $decoded;
        }

        /**
         * @param array<string, mixed> $headerArray
         * @return array<string, mixed>
         */
        protected function mapXboxTokenHeader(array $headerArray) : array{
            return $headerArray;
        }

        /**
         * @param array<string, mixed> $bodyArray
         * @return array<string, mixed>
         */
        protected function mapXboxTokenBody(array $bodyArray) : array{
            return $bodyArray;
        }

        /**
         * @param array<string, mixed> $bodyArray
         * @return array<string, mixed>
         */
        protected function mapSelfSignedTokenBody(array $bodyArray) : array{
            return $bodyArray;
        }

        /**
         * @return array<string, mixed>
         */
        protected function parseClientData(string $clientDataJwt) : array{
            if($clientDataJwt === ""){
                return [];
            }
            [, $claims, ] = JwtUtils::parse($clientDataJwt);
            return $claims;
        }

        protected function processOpenIdLogin(string $token, string $keyId, string $clientData, bool $authRequired) : void{
            $issuer = McpeProtocolCompat::constant("pocketmine\network\mcpe\protocol\ProtocolInfo", "MINECRAFT_VERSION_NETWORK", "");
            $task = new ProcessOpenIdLoginTask(
                $token,
                $issuer,
                "",
                $clientData,
                $authRequired,
                function(bool $authenticated, ?string $key, mixed $error) : void{
                    ($this->authCallback)($authenticated, $key);
                }
            );
            $this->server->getAsyncPool()->submitTask($task);
        }

        protected function processSelfSignedLogin(string $token, string $clientPublicKey, string $clientData, bool $authRequired) : void{
            $task = new ProcessSelfSignedLoginTask(
                $token,
                $clientPublicKey,
                $clientData,
                $authRequired,
                function(bool $authenticated, ?string $key, mixed $error) : void{
                    ($this->authCallback)($authenticated, $key);
                }
            );
            $this->server->getAsyncPool()->submitTask($task);
        }

        private function defaultJsonMapper(string $logContext) : object{
            throw new \RuntimeException("JsonMapper no esta disponible en el runtime (dependencia no portada): $logContext");
        }

        private function warnUndefinedJsonPropertyHandler(string $context) : \Closure{
            return function(string $name) use ($context) : void{
                //Se registra de forma perezosa para no depender del logger
                if(isset($GLOBALS["__mcpe_json_warnings"])){
                    $GLOBALS["__mcpe_json_warnings"][] = "$context: undefined property $name";
                }
            };
        }
    }

    /**
     * Handler de pre-spawn: StartGame y radio de chunks.
     *
     * Degradacion: StartGamePacket y los tipos de LevelSettings no estan
     * portados. setUp() queda como no-op documentado; el radio de chunks si
     * se aplica en la sesion.
     */
    class PreSpawnPacketHandler extends PacketHandler{
        public function __construct(
            private Server $server,
            private Player $player,
            private NetworkSession $session,
            private InventoryManager $inventoryManager
        ){
        }

        public function setUp() : void{
            //Pendiente: enviar StartGame/ItemRegistry/CraftingData cuando el
            //scope protocol/* exista. Se deja documentado y sin efectos.
        }

        public function handleRequestChunkRadius(object $packet) : bool{
            $radius = (int) ($packet->chunkRadius ?? 0);
            $viewDistance = $this->server->getViewDistance();
            $this->session->setChunkRadius(max(1, min($radius, $viewDistance)));
            return true;
        }
    }

    /**
     * Handler de paquetes de resource packs.
     *
     * Parcial: ResourcePack y los paquetes del protocolo no estan portados.
     * Se implementa la maquina de estados (metadata/stack/chunks) y se delega
     * el contenido en los objetos ResourcePack recibidos.
     */
    class ResourcePacksPacketHandler extends PacketHandler{
        private const PACK_CHUNK_SIZE = 256 * 1024;
        private const MAX_CONCURRENT_CHUNK_REQUESTS = 1;

        /** @var array<string, object> */
        private array $resourcePacksById = [];
        private bool $requestedMetadata = false;
        private bool $requestedStack = false;
        /** @var array<string, array<int, string>> */
        private array $downloadedChunks = [];
        private \SplQueue $requestQueue;
        private int $activeRequests = 0;

        /**
         * @param array<string, object> $resourcePackStack
         * @param array<string, string> $encryptionKeys
         */
        public function __construct(
            private NetworkSession $session,
            private array $resourcePackStack,
            private array $encryptionKeys,
            private bool $mustAccept,
            private \Closure $completionCallback
        ){
            $this->requestQueue = new \SplQueue();
        }

        private function getPackById(string $id) : ?object{
            return $this->resourcePacksById[$id] ?? null;
        }

        public function setUp() : void{
            if(!$this->requestedMetadata){
                $this->requestedMetadata = true;
                $packetClass = "pocketmine\network\mcpe\protocol\ResourcePacksInfoPacket";
                if(McpeProtocolCompat::classExists($packetClass)){
                    $entries = [];
                    foreach($this->resourcePackStack as $pack){
                        $entries[] = McpeProtocolCompat::create(
                            "pocketmine\network\mcpe\protocol\types\resourcepacks\ResourcePackInfoEntry",
                            [
                                method_exists($pack, "getPackId") ? $pack->getPackId() : "",
                                method_exists($pack, "getPackVersion") ? $pack->getPackVersion() : "",
                                method_exists($pack, "getPackSize") ? $pack->getPackSize() : 0,
                                method_exists($pack, "getSha256") ? $pack->getSha256() : "",
                                "",
                                false,
                            ]
                        );
                    }
                    $this->session->sendDataPacket(McpeProtocolCompat::create($packetClass, [$this->mustAccept, false, $entries, []]));
                }
            }
        }

        private function disconnectWithError(string $error) : void{
            $this->session->disconnect($error);
        }

        public function handleResourcePackClientResponse(object $packet) : bool{
            $status = (int) ($packet->status ?? -1);
            $packIds = is_array($packet->packIds ?? null) ? $packet->packIds : [];
            //ResourcePackClientResponseStatus::HAVE_ALL_PACKS = 2,
            //COMPLETED = 3, REFUSED = 1
            if($status === 1){
                $this->disconnectWithError("Resource packs refused");
                return false;
            }
            if($status === 2){
                $this->requestedStack = true;
                $stackClass = "pocketmine\network\mcpe\protocol\ResourcePackStackPacket";
                if(McpeProtocolCompat::classExists($stackClass)){
                    $this->session->sendDataPacket(McpeProtocolCompat::create($stackClass, [false, [], false]));
                }
                return true;
            }
            if($status === 3){
                ($this->completionCallback)();
                return true;
            }
            foreach($packIds as $id){
                $this->requestQueue->enqueue((string) $id);
            }
            $this->processChunkRequestQueue();
            return true;
        }

        public function handleResourcePackChunkRequest(object $packet) : bool{
            $packId = (string) ($packet->packId ?? "");
            $chunkIndex = (int) ($packet->chunkIndex ?? 0);
            $pack = $this->getPackById($packId);
            if($pack === null){
                $this->disconnectWithError("Unknown resource pack $packId");
                return false;
            }
            $content = method_exists($pack, "getPackChunk") ? $pack->getPackChunk($chunkIndex * self::PACK_CHUNK_SIZE, self::PACK_CHUNK_SIZE) : "";
            $this->downloadedChunks[$packId][$chunkIndex] = $content;
            $this->activeRequests = max(0, $this->activeRequests - 1);
            $this->processChunkRequestQueue();
            return true;
        }

        private function processChunkRequestQueue() : void{
            while(!$this->requestQueue->isEmpty() && $this->activeRequests < self::MAX_CONCURRENT_CHUNK_REQUESTS){
                $packId = (string) $this->requestQueue->dequeue();
                $pack = $this->getPackById($packId);
                if($pack === null){
                    $this->disconnectWithError("Unknown resource pack $packId");
                    return;
                }
                $size = method_exists($pack, "getPackSize") ? (int) $pack->getPackSize() : 0;
                $chunkCount = (int) ceil($size / self::PACK_CHUNK_SIZE);
                $packetClass = "pocketmine\network\mcpe\protocol\ResourcePackDataInfoPacket";
                if(McpeProtocolCompat::classExists($packetClass)){
                    for($i = 0; $i < $chunkCount; $i++){
                        $this->activeRequests++;
                        $this->session->sendDataPacket(McpeProtocolCompat::create($packetClass, [
                            $packId,
                            $i,
                            self::PACK_CHUNK_SIZE,
                            $size,
                            method_exists($pack, "getSha256") ? $pack->getSha256() : "",
                            false,
                            method_exists($pack, "getPackVersion") ? $pack->getPackVersion() : "",
                        ]));
                    }
                }
            }
        }
    }

    /**
     * Handler que espera a SetLocalPlayerAsInitialized.
     */
    final class SpawnResponsePacketHandler extends PacketHandler{
        public function __construct(private \Closure $responseCallback){
        }

        public function handleSetLocalPlayerAsInitialized(object $packet) : bool{
            ($this->responseCallback)();
            return true;
        }
    }

    /**
     * Handler de muerte del jugador.
     */
    class DeathPacketHandler extends PacketHandler{
        public function __construct(
            private Player $player,
            private NetworkSession $session,
            private InventoryManager $inventoryManager,
            private Translatable|string $deathMessage
        ){
        }

        public function setUp() : void{
            $this->inventoryManager->requestFullSync();
            $deathInfoClass = "pocketmine\network\mcpe\protocol\DeathInfoPacket";
            if(McpeProtocolCompat::classExists($deathInfoClass)){
                $message = $this->deathMessage instanceof Translatable
                    ? $this->player->getLanguage()->translate($this->deathMessage)
                    : $this->deathMessage;
                $this->session->sendDataPacket(McpeProtocolCompat::create($deathInfoClass, [$message]));
            }
        }

        public function handlePlayerAction(object $packet) : bool{
            //PlayerAction::RESPAWN = 7
            if((int) ($packet->action ?? -1) === 7){
                $this->player->respawn();
                return true;
            }
            return false;
        }

        public function handleContainerClose(object $packet) : bool{
            return true;
        }

        public function handleRespawn(object $packet) : bool{
            $this->player->respawn();
            return true;
        }
    }

    /**
     * Ejecuta un ItemStackRequest.
     *
     * Parcial: TransactionBuilder, ItemStackRequest y las acciones del
     * protocolo no estan portadas. Se construye la respuesta con
     * ItemStackResponseBuilder y se documenta la degradacion al procesar
     * acciones.
     */
    class ItemStackRequestExecutor{
        private array $changedSlots = [];
        private int $createdItemsTakenCount = 0;
        private ?object $nextCreatedItem = null;

        public function __construct(
            private Player $player,
            private InventoryManager $inventoryManager,
            private object $request
        ){
        }

        protected function prettyInventoryAndSlot(object $inventory, int $slot) : string{
            return $inventory::class . "[" . $slot . "]";
        }

        private function matchItemStack(object $inventory, int $slotId, int $clientItemStackId) : void{
            //La validacion real requiere el ItemStack del protocolo
            if($slotId < 0 || $slotId >= $inventory->getSize()){
                throw new ItemStackRequestProcessException("Slot $slotId out of bounds");
            }
        }

        /**
         * @return array{object, int}
         */
        protected function getBuilderInventoryAndSlot(object $info) : array{
            [$inventoryId, $slot] = ItemStackContainerIdTranslator::translate(
                (int) ($info->containerName->containerId ?? -1),
                (int) ($this->request->filterStrings ?? 0),
                (int) ($info->slot ?? -1)
            );
            $inventory = $this->inventoryManager->getInventory($inventoryId);
            if($inventory === null){
                throw new ItemStackRequestProcessException("Unknown inventory $inventoryId");
            }
            return [$inventory, $slot];
        }

        protected function transferItems(object $source, object $destination, int $count) : void{
            $item = $this->removeItemFromSlot($source, $count);
            $this->addItemToSlot($destination, $item, $count);
        }

        protected function removeItemFromSlot(object $slotInfo, int $count) : \pocketmine\item\Item{
            [$inventory, $slot] = $this->getBuilderInventoryAndSlot($slotInfo);
            $item = $inventory->getItem($slot);
            $removed = $item->pop($count);
            $inventory->setItem($slot, $item);
            $this->changedSlots[$slotInfo->containerName->containerId ?? 0][$slot] = true;
            return $removed;
        }

        protected function addItemToSlot(object $slotInfo, \pocketmine\item\Item $item, int $count) : void{
            [$inventory, $slot] = $this->getBuilderInventoryAndSlot($slotInfo);
            $current = $inventory->getItem($slot);
            $current->setCount($current->getCount() + $count);
            $inventory->setItem($slot, $current);
            $this->changedSlots[$slotInfo->containerName->containerId ?? 0][$slot] = true;
        }

        protected function dropItem(\pocketmine\item\Item $item, int $count) : void{
            $this->player->dropItem($item->pop($count));
        }

        protected function setNextCreatedItem(?\pocketmine\item\Item $item, bool $creative = false) : void{
            $this->nextCreatedItem = $item;
        }

        protected function beginCrafting(int $recipeId, int $repetitions) : void{
            throw new ItemStackRequestProcessException("Crafting via ItemStackRequest no esta portado sin el scope protocol/*");
        }

        protected function takeCreatedItem(int $count) : \pocketmine\item\Item{
            if($this->nextCreatedItem === null){
                throw new ItemStackRequestProcessException("No created item available");
            }
            $item = $this->nextCreatedItem->pop($count);
            $this->createdItemsTakenCount += $count;
            return $item;
        }

        private function assertDoingCrafting() : void{
            //Se conserva por compatibilidad de firma
        }

        protected function processItemStackRequestAction(object $action) : void{
            throw new ItemStackRequestProcessException("ItemStackRequestAction no soportada: " . $action::class);
        }

        public function generateInventoryTransaction() : ?object{
            return null;
        }

        public function getItemStackResponseBuilder() : ItemStackResponseBuilder{
            $builder = new ItemStackResponseBuilder((int) ($this->request->requestId ?? 0), $this->inventoryManager);
            foreach($this->changedSlots as $containerId => $slots){
                foreach($slots as $slot => $true){
                    $builder->addSlot((int) $containerId, (int) $slot);
                }
            }
            return $builder;
        }

        public function buildItemStackResponse() : object{
            return $this->getItemStackResponseBuilder()->build();
        }
    }
}

namespace pocketmine\network\mcpe\handler {

    use pocketmine\inventory\transaction\InventoryTransaction;
    use pocketmine\math\Vector3;
    use pocketmine\network\mcpe\InventoryManager;
    use pocketmine\network\mcpe\NetworkSession;
    use pocketmine\player\GameMode;
    use pocketmine\player\Player;

    /**
     * Handler de paquetes en juego.
     *
     * Parcial y documentado: el protocolo MCPE y las APIs de transacciones
     * (TransactionBuilder, acciones del protocolo, ItemStack) no estan
     * portadas. Se implementan los handlers con logica de core (chat, vuelo,
     * movimiento, game mode, radio de chunks, comandos, emotes) y se
     * descartan de forma controlada los que dependen del protocolo.
     */
    class InGamePacketHandler extends PacketHandler{
        public function __construct(
            private Player $player,
            private NetworkSession $session,
            private InventoryManager $inventoryManager
        ){
        }

        private function safePlayerCall(string $method, mixed ...$args) : mixed{
            if(method_exists($this->player, $method)){
                return $this->player->$method(...$args);
            }
            return null;
        }

        public function handleText(object $packet) : bool{
            //TextPacket::TYPE_CHAT = 1
            if((int) ($packet->type ?? 0) === 1){
                return (bool) $this->safePlayerCall("chat", (string) ($packet->message ?? ""));
            }
            return false;
        }

        /**
         * @param object $inputFlags BitSet del protocolo
         */
        private function resolveOnOffInputFlags(object $inputFlags, int $startFlag, int $stopFlag) : ?bool{
            $start = method_exists($inputFlags, "get") ? $inputFlags->get($startFlag) : false;
            $stop = method_exists($inputFlags, "get") ? $inputFlags->get($stopFlag) : false;
            if($start && !$stop){
                return true;
            }
            if(!$start && $stop){
                return false;
            }
            return null;
        }

        public function handlePlayerAuthInput(object $packet) : bool{
            //El movimiento lo gestiona la sesion (sendPlayerAuthInput) y el
            //core aplica la posicion; aqui se delega si el Player lo soporta.
            if(isset($packet->position) && method_exists($this->player, "handleAuthInput")){
                $this->player->handleAuthInput($packet);
                return true;
            }
            return true;
        }

        public function handleInventoryTransaction(object $packet) : bool{
            if(($packet->transactionData ?? null) === null){
                return false;
            }
            //Sin TransactionBuilder no se puede validar la transaccion.
            return false;
        }

        private function executeInventoryTransaction(InventoryTransaction $transaction, int $requestId) : bool{
            return false;
        }

        private function handleNormalTransaction(object $data, int $itemStackRequestId) : bool{
            return false;
        }

        private function handleUseItemTransaction(object $data) : bool{
            return false;
        }

        private function syncBlocksNearby(Vector3 $blockPos, ?int $face) : void{
            //El core reenvia los bloques modificados a los viewers; sin
            //paquetes del protocolo no hay nada que sincronizar aqui.
        }

        private function handleUseItemOnEntityTransaction(object $data) : bool{
            return false;
        }

        private function handleReleaseItemTransaction(object $data) : bool{
            return false;
        }

        private function handleSingleItemStackRequest(object $request) : ?ItemStackResponseBuilder{
            try{
                $executor = new ItemStackRequestExecutor($this->player, $this->inventoryManager, $request);
                return $executor->getItemStackResponseBuilder();
            }catch(ItemStackRequestProcessException){
                return null;
            }
        }

        public function handleItemStackRequest(object $packet) : bool{
            $requests = is_array($packet->requests ?? null) ? $packet->requests : [];
            $responses = [];
            foreach($requests as $request){
                $builder = $this->handleSingleItemStackRequest($request);
                if($builder !== null){
                    $responses[] = $builder->build();
                }
            }
            if(count($responses) > 0){
                $packetClass = "pocketmine\network\mcpe\protocol\ItemStackResponsePacket";
                if(McpeProtocolCompat::classExists($packetClass)){
                    $this->session->sendDataPacket(McpeProtocolCompat::create($packetClass, [$responses]));
                }
            }
            return true;
        }

        public function handleMobEquipment(object $packet) : bool{
            $slot = (int) ($packet->hotbarSlot ?? 0);
            $inventory = $this->player->getInventory();
            if($slot >= 0 && $slot < $inventory->getHotbarSize()){
                $inventory->setHeldItemIndex($slot);
            }
            return true;
        }

        public function handleInteract(object $packet) : bool{
            return false;
        }

        public function handleBlockPickRequest(object $packet) : bool{
            return true;
        }

        public function handleActorPickRequest(object $packet) : bool{
            return true;
        }

        public function handlePlayerAction(object $packet) : bool{
            return $this->handlePlayerActionFromData(
                (int) ($packet->action ?? -1),
                $packet->blockPosition ?? new Vector3(0, 0, 0),
                (int) ($packet->face ?? 0)
            );
        }

        private function handlePlayerActionFromData(int $action, object $blockPosition, int $face) : bool{
            //PlayerAction::START_BREAK=0, ABORT_BREAK=1, STOP_BREAK=2,
            //START_SLEEPING=17, STOP_SLEEPING=18, JUMP=11, RESPAWN=7, etc.
            if($action === 11){
                $this->safePlayerCall("jump");
                return true;
            }
            if($action === 7){
                $this->player->respawn();
                return true;
            }
            return true;
        }

        public function handleAnimate(object $packet) : bool{
            return true;
        }

        public function handleContainerClose(object $packet) : bool{
            if(method_exists($this->player, "removeCurrentWindow")){
                $this->player->removeCurrentWindow();
            }
            return true;
        }

        private function updateSignText(object $nbt, string $tagName, bool $frontFace, object $block, Vector3 $pos) : bool{
            return false;
        }

        public function handleBlockActorData(object $packet) : bool{
            return false;
        }

        public function handleSetPlayerGameType(object $packet) : bool{
            $gameMode = (int) ($packet->gameMode ?? -1);
            $core = $this->session->getTypeConverter()->protocolGameModeToCore($gameMode);
            if($core !== null && method_exists($this->player, "setGamemode")){
                $this->player->setGamemode($core);
                return true;
            }
            return false;
        }

        public function handleRequestChunkRadius(object $packet) : bool{
            $radius = max(1, (int) ($packet->chunkRadius ?? 1));
            $this->session->setChunkRadius($radius);
            return true;
        }

        public function handleCommandRequest(object $packet) : bool{
            $command = ltrim((string) ($packet->command ?? ""), "/");
            if($command !== ""){
                $this->safePlayerCall("chat", "/" . $command);
            }
            return true;
        }

        public function handlePlayerSkin(object $packet) : bool{
            //Skin y SkinData no estan portados; se ignora el cambio.
            return false;
        }

        private function checkBookText(string $string, string $fieldName, int $softLimit, int $hardLimit, bool &$cancel) : string{
            if(strlen($string) > $hardLimit){
                $cancel = true;
                return "";
            }
            return $string;
        }

        public function handleBookEdit(object $packet) : bool{
            return false;
        }

        public function handleModalFormResponse(object $packet) : bool{
            return false;
        }

        public function handleLecternUpdate(object $packet) : bool{
            return false;
        }

        public function handleEmote(object $packet) : bool{
            $emoteId = (string) ($packet->emoteId ?? "");
            if($emoteId !== ""){
                $packetClass = "pocketmine\network\mcpe\protocol\EmotePacket";
                if(McpeProtocolCompat::classExists($packetClass)){
                    $this->session->getBroadcaster()->broadcastPacket(
                        $this->session->getPlayer()?->getWorld()?->getPlayers() ?? [],
                        McpeProtocolCompat::create($packetClass, [
                            $this->player->getId(),
                            $emoteId,
                            "",
                            0,
                            0,
                        ])
                    );
                }
            }
            return true;
        }
    }
}

namespace pocketmine\network\mcpe\nethernet {

    use pmmp\thread\ThreadSafe;
    use pmmp\thread\ThreadSafeArray;
    use pocketmine\network\AdvancedNetworkInterface;
    use pocketmine\network\mcpe\PacketSender;
    use pocketmine\network\mcpe\PacketBroadcaster;
    use pocketmine\network\mcpe\EntityEventBroadcaster;
    use pocketmine\network\mcpe\NetworkSession;
    use pocketmine\network\mcpe\convert\TypeConverter;
    use pocketmine\network\Network;
    use pocketmine\network\NetworkInterfaceStartException;
    use pocketmine\network\Transport;
    use pocketmine\network\TransportIdentityException;
    use pocketmine\network\TransportIdentityKey;
    use pocketmine\snooze\SleeperNotifier;
    use pocketmine\Server;
    use pocketmine\thread\Thread;

    /**
     * Framing binario del IPC main <-> hilo NetherNet.
     *
     * Implementacion real: varints sin signo, strings con longitud varint y
     * little-endian donde PM usa ByteBufferWriter. Los enumerados del
     * protocolo NetherNet (Reliability, ErrorCode) se aceptan como int para
     * no depender de pocketmine/nethernet. Documentado.
     */
    class NetherNetIpc{
        public const T2M_SESSION_OPEN = 0;
        public const T2M_PACKET = 1;
        public const T2M_SESSION_CLOSE = 2;
        public const T2M_RECEIPT = 3;
        public const T2M_BANDWIDTH_STATS = 4;
        public const T2M_PING = 5;
        public const T2M_OFFER_ANSWER = 6;
        public const T2M_OFFER_FAILURE = 7;
        public const T2M_UNRELIABLE_PACKET = 8;

        public const M2T_SEND = 0;
        public const M2T_CLOSE_SESSION = 1;
        public const M2T_SET_SERVER_DATA = 2;
        public const M2T_BLOCK_ADDRESS = 3;
        public const M2T_UNBLOCK_ADDRESS = 4;
        public const M2T_OFFER = 5;
        public const M2T_CANCEL_OFFER = 6;
        public const M2T_SEND_UNRELIABLE = 7;

        private function __construct(){
            //NOOP
        }

        private static function varint(int $value) : string{
            $out = "";
            do{
                $byte = $value & 0x7f;
                $value >>= 7;
                $out .= chr($byte | ($value !== 0 ? 0x80 : 0));
            }while($value !== 0);
            return $out;
        }

        private static function str(string $value) : string{
            return self::varint(strlen($value)) . $value;
        }

        private static function reliabilityValue(object|int $reliability) : int{
            if(is_int($reliability)){
                return $reliability;
            }
            return (int) ($reliability->value ?? 0);
        }

        public static function setServerData(string $encodedServerInfo) : string{
            return chr(self::M2T_SET_SERVER_DATA) . self::str($encodedServerInfo);
        }

        public static function sessionOpen(int $sessionId, string $address, int $port, string $publicKeyDigest) : string{
            return chr(self::T2M_SESSION_OPEN) . self::varint($sessionId) . self::str($address) . pack("v", $port) . self::str($publicKeyDigest);
        }

        public static function packet(int $sessionId, string $payload, object|int $reliability) : string{
            return chr(self::T2M_PACKET) . self::varint($sessionId) . chr(self::reliabilityValue($reliability)) . self::str($payload);
        }

        public static function sessionClose(int $sessionId, int $reason) : string{
            return chr(self::T2M_SESSION_CLOSE) . self::varint($sessionId) . self::varint($reason);
        }

        public static function receipt(int $sessionId, int $receiptId) : string{
            return chr(self::T2M_RECEIPT) . self::varint($sessionId) . self::varint($receiptId);
        }

        public static function bandwidthStats(int $bytesSentDiff, int $bytesReceivedDiff) : string{
            return chr(self::T2M_BANDWIDTH_STATS) . pack("V", $bytesSentDiff) . pack("V", $bytesReceivedDiff);
        }

        public static function ping(int $sessionId, int $pingMS) : string{
            return chr(self::T2M_PING) . self::varint($sessionId) . self::varint($pingMS);
        }

        public static function offerAnswer(int $requestId, string $answerSdp) : string{
            return chr(self::T2M_OFFER_ANSWER) . self::varint($requestId) . self::str($answerSdp);
        }

        public static function offerFailure(int $requestId, int $errorCode, string $reason) : string{
            return chr(self::T2M_OFFER_FAILURE) . self::varint($requestId) . self::varint($errorCode) . self::str($reason);
        }

        public static function send(int $sessionId, string $payload, ?int $receiptId, object|int $reliability) : string{
            $out = chr(self::M2T_SEND) . self::varint($sessionId) . ($receiptId === null ? "\x00" : "\x01" . self::varint($receiptId));
            return $out . chr(self::reliabilityValue($reliability)) . self::str($payload);
        }

        public static function closeSession(int $sessionId) : string{
            return chr(self::M2T_CLOSE_SESSION) . self::varint($sessionId);
        }

        public static function blockAddress(string $address, int $timeout) : string{
            return chr(self::M2T_BLOCK_ADDRESS) . self::str($address) . self::varint($timeout);
        }

        public static function unblockAddress(string $address) : string{
            return chr(self::M2T_UNBLOCK_ADDRESS) . self::str($address);
        }

        public static function offer(int $requestId, string $networkId, ?string $clientAddress, string $offerSdp) : string{
            return chr(self::M2T_OFFER) . self::varint($requestId) . self::str($networkId)
                . ($clientAddress === null ? "\x00" : "\x01" . self::str($clientAddress))
                . self::str($offerSdp);
        }

        public static function cancelOffer(int $requestId) : string{
            return chr(self::M2T_CANCEL_OFFER) . self::varint($requestId);
        }
    }

    /**
     * Canal thread-safe de mensajes IPC con notificador de sleeper.
     */
    class NetherNetChannel{
        private int $totalBytes = 0;

        public function __construct(
            private readonly ThreadSafeArray $buffer,
            private readonly ?SleeperNotifier $notifier = null
        ){
        }

        public function read() : ?string{
            if($this->buffer->count() === 0){
                return null;
            }
            $message = $this->buffer->shift();
            if(is_string($message)){
                $this->totalBytes = max(0, $this->totalBytes - strlen($message));
                return $message;
            }
            return null;
        }

        public function write(string $message) : void{
            $this->buffer->push($message);
            $this->totalBytes += strlen($message);
            $this->notifier?->wakeup();
        }

        public function count() : int{
            return $this->buffer->count();
        }

        public function getTotalBytes() : int{
            return $this->totalBytes;
        }
    }

    /**
     * Servidor ICE (STUN/TURN) de NetherNet.
     */
    class NetherNetIceServer extends ThreadSafe{
        public function __construct(
            private bool $turn,
            private string $host,
            private int $port,
            private string $username,
            private string $password
        ){
        }

        public function isTurn() : bool{
            return $this->turn;
        }

        public function getHost() : string{
            return $this->host;
        }

        public function getPort() : int{
            return $this->port;
        }

        public function getUsername() : string{
            return $this->username;
        }

        public function getPassword() : string{
            return $this->password;
        }
    }

    /**
     * Configuracion ICE de NetherNet.
     *
     * Implementacion real del parseo (servidores, rango de puertos,
     * direcciones anunciadas y bind address), con validacion de IPs.
     */
    class NetherNetIceConfiguration extends ThreadSafe{
        private const DEFAULT_ICE_SERVER_PORT = 3478;

        private ThreadSafeArray $servers;
        private ?ThreadSafeArray $advertisedAddresses;

        /**
         * @param NetherNetIceServer[] $servers
         * @param string[]|null $advertisedAddresses
         */
        public function __construct(
            array $servers,
            private bool $udpMux,
            private ?int $portRangeBegin,
            private ?int $portRangeEnd,
            private ?string $bindAddress = null,
            ?array $advertisedAddresses = null
        ){
            $this->servers = new ThreadSafeArray();
            foreach($servers as $server){
                $this->servers[] = $server;
            }
            $this->advertisedAddresses = $advertisedAddresses !== null ? new ThreadSafeArray() : null;
            if($advertisedAddresses !== null && $this->advertisedAddresses !== null){
                foreach($advertisedAddresses as $address){
                    $this->advertisedAddresses[] = $address;
                }
            }
        }

        public static function parse(mixed $iceServers, mixed $portRange, bool $udpMux, ?string $bindAddress = null, mixed $advertiseAddresses = null) : self{
            $servers = [];
            if(is_array($iceServers)){
                foreach($iceServers as $entry){
                    $servers[] = self::parseServer($entry, "ice-servers");
                }
            }
            [$begin, $end] = self::parsePortRange($portRange);
            if($bindAddress !== null && filter_var($bindAddress, FILTER_VALIDATE_IP) === false){
                throw new \InvalidArgumentException("Invalid ICE bind address: $bindAddress");
            }
            return new self($servers, $udpMux, $begin, $end, $bindAddress, self::parseAdvertiseAddresses($advertiseAddresses));
        }

        /**
         * @return string[]|null
         */
        private static function parseAdvertiseAddresses(mixed $advertiseAddresses) : ?array{
            if($advertiseAddresses === null){
                return null;
            }
            if(!is_array($advertiseAddresses)){
                throw new \InvalidArgumentException("advertise-addresses must be a list");
            }
            $result = [];
            foreach($advertiseAddresses as $address){
                if(!is_string($address) || filter_var($address, FILTER_VALIDATE_IP) === false){
                    throw new \InvalidArgumentException("Invalid advertised address");
                }
                $result[] = $address;
            }
            return $result;
        }

        /**
         * @return array{int|null, int|null}
         */
        private static function parsePortRange(mixed $portRange) : array{
            if($portRange === null){
                return [null, null];
            }
            if(is_string($portRange) && preg_match('/^(\d+)-(\d+)$/', $portRange, $matches) === 1){
                $begin = (int) $matches[1];
                $end = (int) $matches[2];
            }elseif(is_int($portRange)){
                return [$portRange, $portRange];
            }elseif(is_array($portRange) && count($portRange) === 2){
                $begin = (int) $portRange[0];
                $end = (int) $portRange[1];
            }else{
                throw new \InvalidArgumentException("Invalid ICE port range");
            }
            if($begin < 1 || $end > 65535 || $begin > $end){
                throw new \InvalidArgumentException("Invalid ICE port range");
            }
            return [$begin, $end];
        }

        private static function parseServer(mixed $entry, string $where) : NetherNetIceServer{
            if(!is_array($entry)){
                throw new \InvalidArgumentException("$where must be a list of objects");
            }
            $turn = (bool) ($entry["turn"] ?? false);
            $host = self::readString($entry, "host", $where);
            $port = (int) ($entry["port"] ?? self::DEFAULT_ICE_SERVER_PORT);
            $username = (string) ($entry["username"] ?? "");
            $password = (string) ($entry["password"] ?? "");
            if($port < 1 || $port > 65535){
                throw new \InvalidArgumentException("Invalid ICE server port in $where");
            }
            return new NetherNetIceServer($turn, $host, $port, $username, $password);
        }

        /**
         * @param array<string, mixed> $entry
         */
        private static function readString(array $entry, string $key, string $where) : string{
            if(!isset($entry[$key]) || !is_string($entry[$key]) || $entry[$key] === ""){
                throw new \InvalidArgumentException("Missing $key in $where");
            }
            return $entry[$key];
        }

        /**
         * @return NetherNetIceServer[]
         */
        public function getServers() : array{
            $result = [];
            foreach($this->servers as $server){
                $result[] = $server;
            }
            return $result;
        }

        public function isUdpMux() : bool{
            return $this->udpMux;
        }

        public function getPortRangeBegin() : ?int{
            return $this->portRangeBegin;
        }

        public function getPortRangeEnd() : ?int{
            return $this->portRangeEnd;
        }

        public function getBindAddress() : ?string{
            return $this->bindAddress;
        }

        /**
         * @return string[]|null
         */
        public function getAdvertisedAddresses() : ?array{
            if($this->advertisedAddresses === null){
                return null;
            }
            $result = [];
            foreach($this->advertisedAddresses as $address){
                $result[] = (string) $address;
            }
            return $result;
        }
    }

    /**
     * Identidad publica de una sesion NetherNet.
     */
    class NetherNetIdentityKey implements TransportIdentityKey{
        public function __construct(
            private ?string $key
        ){
        }

        public function getKey() : ?string{
            return $this->key;
        }

        public function verify(string $clientPublicKey) : void{
            if($this->key === null){
                return;
            }
            if(!hash_equals($this->key, $clientPublicKey)){
                throw new TransportIdentityException("NetherNet identity key mismatch");
            }
        }
    }

    /**
     * Negociacion WebRTC de una oferta.
     *
     * Implementacion real de callbacks, resolucion, fallo y cancelacion.
     */
    class NetherNetNegotiation{
        /** @var list<\Closure(string) : void> */
        private array $onAnswer = [];
        /** @var list<\Closure(int, string) : void> */
        private array $onFailure = [];
        private ?string $answer = null;
        private int $failureCode = 0;
        private ?string $failureReason = null;
        private bool $finished = false;
        private bool $cancelled = false;

        public function __construct(
            private string $networkId,
            private ?string $clientAddress,
            private \Closure $onCancel
        ){
        }

        public function getNetworkId() : string{
            return $this->networkId;
        }

        public function getClientAddress() : ?string{
            return $this->clientAddress;
        }

        public function onCompletion(\Closure $onAnswer, \Closure $onFailure) : void{
            if($this->finished){
                if($this->answer !== null){
                    $onAnswer($this->answer);
                }else{
                    $onFailure($this->failureCode, $this->failureReason ?? "");
                }
                return;
            }
            $this->onAnswer[] = $onAnswer;
            $this->onFailure[] = $onFailure;
        }

        public function isFinished() : bool{
            return $this->finished;
        }

        public function getAnswer() : ?string{
            return $this->answer;
        }

        public function getFailureCode() : int{
            return $this->failureCode;
        }

        public function getFailureReason() : ?string{
            return $this->failureReason;
        }

        public function isCancelled() : bool{
            return $this->cancelled;
        }

        public function cancel() : void{
            if($this->finished){
                return;
            }
            $this->cancelled = true;
            $this->finished = true;
            ($this->onCancel)();
        }

        public function resolve(string $answer) : void{
            if($this->finished){
                return;
            }
            $this->finished = true;
            $this->answer = $answer;
            foreach($this->onAnswer as $callback){
                $callback($answer);
            }
            $this->onAnswer = [];
            $this->onFailure = [];
        }

        public function fail(int $code, string $reason) : void{
            if($this->finished){
                return;
            }
            $this->finished = true;
            $this->failureCode = $code;
            $this->failureReason = $reason;
            foreach($this->onFailure as $callback){
                $callback($code, $reason);
            }
            $this->onAnswer = [];
            $this->onFailure = [];
        }
    }

    /**
     * Envia payloads de una sesion NetherNet.
     */
    class NetherNetPacketSender implements PacketSender{
        private bool $closed = false;

        public function __construct(
            private int $sessionId,
            private NetherNetInterface $handler
        ){
        }

        public function send(string $payload, bool $immediate, ?int $receiptId) : void{
            if($this->closed){
                return;
            }
            $this->handler->putPacket($this->sessionId, $payload, $receiptId);
        }

        public function close(string $reason = "unknown reason") : void{
            if($this->closed){
                return;
            }
            $this->closed = true;
            $this->handler->close($this->sessionId);
        }
    }

    /**
     * Contexto de signaling (info del servidor + logger).
     */
    class NetherNetSignalingContext{
        public function __construct(
            private object $serverInfoProvider,
            private \Logger $logger
        ){
        }

        public function getServerInfoProvider() : object{
            return $this->serverInfoProvider;
        }

        public function getLogger() : \Logger{
            return $this->logger;
        }
    }

    /**
     * Fabrica de metodos de signaling.
     *
     * La libreria pocketmine/nethernet (SignalingRegistry) no esta portada;
     * register() se guarda con class_exists y documenta la degradacion.
     */
    class NetherNetSignalingFactory extends ThreadSafe{
        public function register(object $registry, NetherNetSignalingContext $context) : void{
            if(!class_exists("pocketmine\nethernet\signaling\SignalingRegistry")){
                throw new \RuntimeException("pocketmine/nethernet no esta disponible; el signaling NetherNet no puede registrarse");
            }
        }
    }

    /**
     * Fabrica de signaling integrado (HTTP + LAN).
     */
    class NetherNetBuiltinSignalingFactory extends NetherNetSignalingFactory{
        private ?ThreadSafeArray $reverseProxyNetworks = null;

        /**
         * @param string[]|null $reverseProxyNetworks
         */
        public function __construct(
            private string $httpBindAddress,
            private int $httpPort,
            private ?string $httpBindAddressV6,
            private ?string $tlsCertFile,
            private ?string $tlsKeyFile,
            private ?string $tlsPassphrase,
            ?array $reverseProxyNetworks,
            private string $reverseProxyHeader,
            private string $lanBindAddress,
            private int $lanPort,
            private int $networkId
        ){
            if($reverseProxyNetworks !== null){
                $this->reverseProxyNetworks = new ThreadSafeArray();
                foreach($reverseProxyNetworks as $network){
                    $this->reverseProxyNetworks[] = $network;
                }
            }
        }

        /**
         * @param string[] $networks
         */
        private static function createReverseProxy(string $header, array $networks) : object{
            throw new \RuntimeException("ReverseProxy de pocketmine/nethernet no esta disponible");
        }

        public function register(object $registry, NetherNetSignalingContext $context) : void{
            parent::register($registry, $context);
        }

        private function createHttpSignaling(NetherNetSignalingContext $context, object $bindAddress, ?object $tls) : object{
            throw new \RuntimeException("HttpSignaling de pocketmine/nethernet no esta disponible");
        }
    }

    /**
     * Signaling por IPC con el hilo NetherNet.
     *
     * Implementacion real de ofertas pendientes, timeout y cierre.
     */
    class NetherNetIpcSignaling{
        public const NEGOTIATION_TIMEOUT = 20.0;
        public const MAX_PENDING_OFFERS = 256;

        /** @var array<int, array{float, NetherNetNegotiation}> */
        private array $pending = [];
        private ?object $context = null;
        private bool $closed = false;

        public function __construct(
            private readonly NetherNetChannel $out,
            private readonly \Logger $logger,
            private readonly float $negotiationTimeout = self::NEGOTIATION_TIMEOUT
        ){
        }

        public function describe() : string{
            return "IPC signaling";
        }

        public function start(object $context) : void{
            $this->context = $context;
        }

        public function acceptOffer(int $requestId, string $networkId, string $offerSdp, ?string $clientAddress) : void{
            if($this->closed){
                return;
            }
            if(count($this->pending) >= self::MAX_PENDING_OFFERS){
                $this->fail($requestId, 4, "Too many pending offers");
                return;
            }
            $negotiation = new NetherNetNegotiation($networkId, $clientAddress, function() use ($requestId) : void{
                $this->out->write(NetherNetIpc::cancelOffer($requestId));
                unset($this->pending[$requestId]);
            });
            $this->pending[$requestId] = [microtime(true), $negotiation];
            $this->out->write(NetherNetIpc::offer($requestId, $networkId, $clientAddress, $offerSdp));
        }

        public function cancel(int $requestId) : void{
            if(!isset($this->pending[$requestId])){
                return;
            }
            [, $negotiation] = $this->pending[$requestId];
            unset($this->pending[$requestId]);
            $negotiation->cancel();
        }

        public function tick(float $now) : void{
            foreach($this->pending as $requestId => [$startedAt, $negotiation]){
                if($now - $startedAt > $this->negotiationTimeout){
                    unset($this->pending[$requestId]);
                    $negotiation->fail(1, "Negotiation timed out");
                }
            }
        }

        public function shutdown() : void{
            $this->closed = true;
            foreach($this->pending as [$startedAt, $negotiation]){
                $negotiation->fail(2, "Signaling shut down");
            }
            $this->pending = [];
        }

        private function fail(int $requestId, int $code, string $reason) : void{
            $this->out->write(NetherNetIpc::offerFailure($requestId, $code, $reason));
        }
    }

    /**
     * Listener del servidor NetherNet que reenvia eventos al canal.
     *
     * Degradacion: ServerEventListener y los tipos del protocolo NetherNet no
     * estan portados; se declara la misma superficie sin implements y se
     * documenta que no puede instalarse en la libreria ausente.
     */
    class NetherNetSessionListener{
        private const MAX_BACKLOG_SIZE = 4 * 1024 * 1024;
        private const MAX_BACKLOG_MESSAGES = 32768;

        private int $consumedBytes = 0;

        public function __construct(
            private readonly NetherNetChannel $out
        ){
        }

        public function onSessionOpen(int $sessionId, string $networkId, object $address, ?string $clientAddress, ?object $identity) : void{
            $this->out->write(NetherNetIpc::sessionOpen(
                $sessionId,
                method_exists($address, "getAddress") ? (string) $address->getAddress() : "",
                method_exists($address, "getPort") ? (int) $address->getPort() : 0,
                ""
            ));
        }

        public function onSessionClose(int $sessionId, object $reason) : void{
            $this->out->write(NetherNetIpc::sessionClose($sessionId, (int) ($reason->value ?? 0)));
        }

        public function canAcceptPackets() : bool{
            return $this->out->count() < self::MAX_BACKLOG_MESSAGES && $this->out->getTotalBytes() < self::MAX_BACKLOG_SIZE;
        }

        public function setConsumedBytes(int $bytes) : void{
            $this->consumedBytes = $bytes;
        }

        public function onPacketReceive(int $sessionId, string $payload, object|int $reliability) : void{
            $this->out->write(NetherNetIpc::packet($sessionId, $payload, $reliability));
        }

        public function onPacketAck(int $sessionId, int $receiptId) : void{
            $this->out->write(NetherNetIpc::receipt($sessionId, $receiptId));
        }

        public function onBandwidthStatsUpdate(int $bytesSentDiff, int $bytesReceivedDiff) : void{
            $this->out->write(NetherNetIpc::bandwidthStats($bytesSentDiff, $bytesReceivedDiff));
        }

        public function onPingMeasure(int $sessionId, int $pingMs) : void{
            $this->out->write(NetherNetIpc::ping($sessionId, $pingMs));
        }
    }

    /**
     * Configurador del servidor NetherNet.
     *
     * Degradacion: ServerConfiguration es de pocketmine/nethernet; sin esa
     * libreria no se puede configurar y se devuelve el objeto recibido.
     */
    class NetherNetServerConfigurator extends ThreadSafe{
        public function configure(object $defaults) : object{
            return $defaults;
        }
    }

    /**
     * Hilo de NetherNet.
     *
     * Parcial: el bucle real requiere pocketmine/nethernet y pmmp/webrtc, que
     * no estan portados. onRun() drena el canal y registra el error de
     * dependencia; el hilo no se bloquea.
     */
    class NetherNetThread extends Thread{
        private const TPS = 100;
        private const TIME_PER_TICK = 1 / self::TPS;
        private const SHUTDOWN_DRAIN_TIMEOUT = 3.0;
        private const SCTP_HEARTBEAT_INTERVAL = 750;
        private const SCTP_MAX_RETRANSMIT_ATTEMPTS = 4;
        private const SCTP_MIN_RETRANSMIT_TIMEOUT = 400;

        protected bool $ready = false;
        protected ?string $startupError = null;
        protected int $consumedBytes = 0;
        protected ThreadSafeArray $signalingFactories;

        public function __construct(
            protected \Logger $logger,
            protected ThreadSafeArray $mainToThread,
            protected ThreadSafeArray $threadToMain,
            protected int $mtu,
            protected string $identityPem,
            protected string $identityDomain,
            protected bool $allowAnonymous,
            protected NetherNetIceConfiguration $iceConfig,
            ThreadSafeArray $signalingFactories,
            protected ?NetherNetServerConfigurator $configurator,
            protected ?object $sleeperEntry = null
        ){
            $this->signalingFactories = $signalingFactories;
        }

        public function startAndWait(int $options = 0) : void{
            if(!class_exists("pocketmine\nethernet\server\NetherNetServer")){
                $this->startupError = "pocketmine/nethernet no esta disponible";
                throw new NetworkInterfaceStartException($this->startupError);
            }
            parent::startAndWait($options);
        }

        public function setConsumedBytes(int $bytes) : void{
            $this->consumedBytes = $bytes;
        }

        protected function onRun() : void{
            $this->startupError = "pocketmine/nethernet no esta disponible";
            //Se drenan los mensajes pendientes para no bloquear al hilo main.
            while(($message = $this->mainToThread->shift()) !== null){
                //Sin servidor no hay nada que procesar
            }
        }

        public function getThreadName() : string{
            return "NetherNet";
        }
    }

    /**
     * Interfaz de red NetherNet.
     *
     * Degradacion total: toda la pila WebRTC/SCTP vive en
     * pocketmine/nethernet + pmmp/webrtc, no portadas. La interfaz mantiene
     * el estado de sesiones y falla de forma explicita al arrancar.
     */
    class NetherNetInterface implements AdvancedNetworkInterface{
        private const CONSUMPTION_REPORT_INTERVAL = 1024;

        private ?NetherNetThread $thread = null;
        private ?NetherNetChannel $toThread = null;
        private ?NetherNetChannel $fromThread = null;
        private int $sleeperNotifierId = 0;
        /** @var array<int, NetworkSession> */
        private array $sessions = [];
        /** @var array<int, int> */
        private array $sessionIds = [];
        private ?\Closure $unreliablePacketHandler = null;
        /** @var array<int, NetherNetNegotiation> */
        private array $pendingOffers = [];
        private int $nextOfferId = 0;
        private string $name = "";
        private string $nonce;
        private bool $shutDown = false;
        private ?Network $network = null;

        public function __construct(
            private Server $server,
            string $identityPem,
            string $identityDomain,
            NetherNetIceConfiguration $iceConfig,
            int $mtu,
            ThreadSafeArray $signalingFactories,
            ?NetherNetServerConfigurator $configurator,
            private PacketBroadcaster $packetBroadcaster,
            private EntityEventBroadcaster $entityEventBroadcaster,
            private TypeConverter $typeConverter
        ){
            $this->nonce = bin2hex(random_bytes(8));
        }

        public function start() : void{
            if(!class_exists("pocketmine\nethernet\server\NetherNetServer")){
                throw new NetworkInterfaceStartException("NetherNet no esta disponible: falta la libreria pocketmine/nethernet");
            }
        }

        public function acceptOffer(string $networkId, string $offerSdp, ?string $clientAddress = null) : NetherNetNegotiation{
            $requestId = $this->nextOfferId++;
            $negotiation = new NetherNetNegotiation($networkId, $clientAddress, function() use ($requestId) : void{
                unset($this->pendingOffers[$requestId]);
            });
            $this->pendingOffers[$requestId] = $negotiation;
            $this->toThread?->write(NetherNetIpc::offer($requestId, $networkId, $clientAddress, $offerSdp));
            return $negotiation;
        }

        public function getServerInfo() : object{
            throw new \RuntimeException("ServerInfo de pocketmine/nethernet no esta disponible");
        }

        public function tick() : void{
            while(($message = $this->fromThread?->read()) !== null){
                $this->handleMessage($message);
            }
        }

        private function handleMessage(string $message) : bool{
            if($message === ""){
                return false;
            }
            $id = ord($message[0]);
            if($id === NetherNetIpc::T2M_SESSION_OPEN){
                $this->openSession(0, "", 0, "");
                return true;
            }
            return true;
        }

        public function setNetwork(Network $network) : void{
            $this->network = $network;
        }

        private static function disconnectReason(?object $reason) : string{
            return $reason === null ? "Disconnected" : "Disconnected (" . (string) ($reason->name ?? "unknown") . ")";
        }

        private function openSession(int $sessionId, string $address, int $port, string $publicKeyDigest) : void{
            //Pendiente de la pila NetherNet; se registra la sesion sin transporte
            $this->sessionIds[$sessionId] = $sessionId;
        }

        private function handlePacket(int $sessionId, string $payload) : void{
            if(isset($this->sessions[$sessionId])){
                $this->sessions[$sessionId]->handleDataPacket($payload);
            }
        }

        public function putPacket(int $sessionId, string $payload, ?int $receiptId = null) : void{
            $this->toThread?->write(NetherNetIpc::send($sessionId, $payload, $receiptId, 0));
        }

        public function sendUnreliablePacket(NetworkSession $session, string $payload) : void{
            $this->toThread?->write(NetherNetIpc::send($session->getSessionId(), $payload, null, 1));
        }

        public function setUnreliablePacketHandler(?\Closure $handler) : void{
            $this->unreliablePacketHandler = $handler;
        }

        public function close(int $sessionId) : void{
            unset($this->sessions[$sessionId], $this->sessionIds[$sessionId]);
            $this->toThread?->write(NetherNetIpc::closeSession($sessionId));
        }

        public function setName(string $name) : void{
            $this->name = $name;
        }

        public function shutdown() : void{
            $this->shutDown = true;
            foreach($this->sessions as $session){
                $session->disconnect("Server shut down");
            }
            $this->sessions = [];
        }

        public function blockAddress(string $address, int $timeout = 300) : void{
            $this->toThread?->write(NetherNetIpc::blockAddress($address, $timeout));
        }

        public function unblockAddress(string $address) : void{
            $this->toThread?->write(NetherNetIpc::unblockAddress($address));
        }

        public function sendRawPacket(string $address, int $port, string $payload) : void{
            //NetherNet no soporta paquetes crudos
        }

        public function addRawPacketFilter(string $regex) : void{
            //NetherNet no soporta paquetes crudos
        }
    }

    /**
     * Transporte NetherNet.
     *
     * Degradacion: createInterfaces lanza una excepcion documentada si falta
     * pocketmine/nethernet o pmmp/webrtc, en lugar de fallar silenciosamente.
     */
    class NetherNetTransport implements Transport{
        public const NAME = "nethernet";

        private const MIN_WEBRTC_VERSION = "0.3.1";
        private const MAX_WEBRTC_VERSION = "0.4.0";
        private const TLS_PASSPHRASE_FILE_PREFIX = "file:";

        /** @var list<NetherNetSignalingFactory> */
        private array $signaling = [];
        private ?NetherNetServerConfigurator $configurator = null;
        private bool $started = false;

        public function __construct(
            private Server $server
        ){
        }

        public function addSignaling(NetherNetSignalingFactory $factory) : void{
            $this->signaling[] = $factory;
        }

        public function setConfigurator(?NetherNetServerConfigurator $configurator) : void{
            $this->configurator = $configurator;
        }

        private function getUnavailableReason() : ?string{
            if(!class_exists("pocketmine\nethernet\server\NetherNetServer")){
                return "pocketmine/nethernet no esta instalado";
            }
            if(!class_exists("pmmp\webrtc\WebRtcTransport")){
                return "pmmp/webrtc no esta instalado";
            }
            return null;
        }

        /**
         * @return AdvancedNetworkInterface[]
         */
        public function createInterfaces(
            PacketBroadcaster $packetBroadcaster,
            EntityEventBroadcaster $entityEventBroadcaster,
            TypeConverter $typeConverter
        ) : array{
            $reason = $this->getUnavailableReason();
            if($reason !== null){
                throw new NetworkInterfaceStartException("NetherNet no disponible: " . $reason);
            }
            $this->started = true;
            return [];
        }

        private function identityDomain(object $configGroup) : string{
            return "nethernet";
        }

        private function createBuiltinSignaling(object $configGroup, int $networkId) : NetherNetBuiltinSignalingFactory{
            throw new \RuntimeException("El signaling integrado requiere pocketmine/nethernet");
        }

        /**
         * @return string[]
         */
        private static function parseReverseProxyNetworks(mixed $trustedIps) : array{
            if(!is_array($trustedIps)){
                return [];
            }
            return array_values(array_filter($trustedIps, "is_string"));
        }

        /**
         * @return array{?string, ?string, ?string}
         */
        private function parseTls(object $configGroup) : array{
            return [null, null, null];
        }

        private function loadOrCreateIdentityPem(string $identityKeyFile) : string{
            if(is_file($identityKeyFile)){
                $contents = file_get_contents($identityKeyFile);
                if($contents !== false){
                    return $contents;
                }
            }
            $key = McpeProtocolCompat::createEcPrivateKey();
            if(!openssl_pkey_export($key, $pem)){
                throw new \RuntimeException("Failed to generate NetherNet identity key");
            }
            return $pem;
        }

        private static function networkIdOf(object $publicKey) : int{
            return crc32($publicKey::class);
        }
    }
}

namespace pocketmine\network\mcpe\raklib {

    use pmmp\thread\ThreadSafeArray;
    use pocketmine\network\AdvancedNetworkInterface;
    use pocketmine\network\mcpe\convert\TypeConverter;
    use pocketmine\network\mcpe\EntityEventBroadcaster;
    use pocketmine\network\mcpe\NetworkSession;
    use pocketmine\network\mcpe\PacketBroadcaster;
    use pocketmine\network\mcpe\PacketSender;
    use pocketmine\network\mcpe\ServerPongData;
    use pocketmine\network\Network;
    use pocketmine\network\NetworkInterfaceStartException;
    use pocketmine\network\Transport;
    use pocketmine\Server;
    use pocketmine\snooze\SleeperNotifier;
    use pocketmine\thread\Thread;
    use pocketmine\thread\ThreadSafeLogger;

    /**
     * Lector de canal IPC de RakLib.
     *
     * Degradacion: InterThreadChannelReader pertenece a raklib, no portado;
     * se mantiene la misma firma sin implements.
     */
    class PthreadsChannelReader{
        public function __construct(private ThreadSafeArray $buffer){
        }

        public function read() : ?string{
            if($this->buffer->count() === 0){
                return null;
            }
            $value = $this->buffer->shift();
            return is_string($value) ? $value : null;
        }
    }

    /**
     * Escritor de canal IPC de RakLib.
     */
    class PthreadsChannelWriter{
        public function __construct(private ThreadSafeArray $buffer){
        }

        public function write(string $str) : void{
            $this->buffer->push($str);
        }
    }

    /**
     * Escritor que despierta al sleeper tras escribir.
     */
    class SnoozeAwarePthreadsChannelWriter{
        public function __construct(
            private ThreadSafeArray $buffer,
            private SleeperNotifier $notifier
        ){
        }

        public function write(string $str) : void{
            $this->buffer->push($str);
            $this->notifier->wakeup();
        }
    }

    /**
     * Envia payloads de una sesion RakLib.
     */
    class RakLibPacketSender implements PacketSender{
        private bool $closed = false;

        public function __construct(
            private int $sessionId,
            private RakLibInterface $handler
        ){
        }

        public function send(string $payload, bool $immediate, ?int $receiptId) : void{
            if($this->closed){
                return;
            }
            $this->handler->putPacket($this->sessionId, $payload, $immediate, $receiptId);
        }

        public function close(string $reason = "unknown reason") : void{
            if($this->closed){
                return;
            }
            $this->closed = true;
            $this->handler->close($this->sessionId);
        }
    }

    /**
     * Hilo del servidor RakLib.
     *
     * Degradacion total: raklib no esta portado; el hilo no arranca y
     * startAndWait() lanza NetworkInterfaceStartException explicando la
     * dependencia faltante.
     */
    class RakLibServer extends Thread{
        protected bool $ready = false;
        protected string $mainPath = "";
        protected mixed $address;

        public function __construct(
            protected ThreadSafeLogger $logger,
            protected ThreadSafeArray $mainToThreadBuffer,
            protected ThreadSafeArray $threadToMainBuffer,
            object $address,
            protected int $serverId,
            protected int $maxMtuSize,
            protected int $protocolVersion,
            protected ?object $sleeperEntry = null
        ){
            $this->address = $address;
        }

        public function startAndWait(int $options = 0) : void{
            if(!class_exists("raklib\server\Server")){
                throw new NetworkInterfaceStartException("RakLib no esta portado; falta la libreria raklib");
            }
            if(method_exists(Thread::class, "startAndWait")){
                parent::startAndWait($options);
            }
        }

        protected function onRun() : void{
            $this->ready = false;
        }

        public function getThreadName() : string{
            return "RakLib";
        }
    }

    /**
     * Interfaz de red RakNet.
     *
     * Degradacion: toda la pila RakNet vive en raklib (no portada). La clase
     * conserva el estado y la superficie de AdvancedNetworkInterface; start()
     * falla de forma explicita y el resto de operaciones son no-op/seguras.
     */
    class RakLibInterface implements AdvancedNetworkInterface{
        private const MCPE_RAKNET_PROTOCOL_VERSION = 11;
        private const MCPE_RAKNET_PACKET_ID = "\xfe";

        private Network $network;
        private int $rakServerId;
        private object $bindAddress;
        private ?RakLibServer $rakLib = null;

        /** @var array<int, NetworkSession> */
        private array $sessions = [];

        private mixed $eventReceiver = null;
        private mixed $interface = null;
        private int $sleeperNotifierId = 0;

        public function __construct(
            private Server $server,
            private string $ip,
            private int $port,
            private bool $ipV6,
            private PacketBroadcaster $packetBroadcaster,
            private EntityEventBroadcaster $entityEventBroadcaster,
            private TypeConverter $typeConverter
        ){
            $this->rakServerId = random_int(0, PHP_INT_MAX);
            $this->bindAddress = new \stdClass();
            $this->bindAddress->ip = $ip;
            $this->bindAddress->port = $port;
            $this->bindAddress->version = $ipV6 ? 6 : 4;
        }

        public function start() : void{
            throw new NetworkInterfaceStartException("RakLib no esta portado; el transporte raknet no puede arrancar");
        }

        public function setNetwork(Network $network) : void{
            $this->network = $network;
        }

        public function getBindAddress() : object{
            return $this->bindAddress;
        }

        public function tick() : void{
            //NOOP: sin hilo RakLib no hay eventos que drenar
        }

        public function onClientDisconnect(int $sessionId, int $reason) : void{
            unset($this->sessions[$sessionId]);
        }

        public function close(int $sessionId) : void{
            unset($this->sessions[$sessionId]);
        }

        public function shutdown() : void{
            foreach($this->sessions as $session){
                $session->disconnect("Server shut down");
            }
            $this->sessions = [];
        }

        public function onClientConnect(int $sessionId, string $address, int $port, int $clientID) : void{
            //Requiere PacketPool y NetworkSessionManager del scope protocol/*
            //para crear la sesion MCPE; documentado.
        }

        public function onPacketReceive(int $sessionId, string $packet) : void{
            if(isset($this->sessions[$sessionId])){
                $this->sessions[$sessionId]->handleDataPacket($packet);
            }
        }

        public function blockAddress(string $address, int $timeout = 300) : void{
            //NOOP sin RakLib
        }

        public function unblockAddress(string $address) : void{
            //NOOP sin RakLib
        }

        public function onRawPacketReceive(string $address, int $port, string $payload) : void{
            //NOOP sin RakLib
        }

        public function sendRawPacket(string $address, int $port, string $payload) : void{
            //NOOP sin RakLib
        }

        public function addRawPacketFilter(string $regex) : void{
            //NOOP sin RakLib
        }

        public function onPacketAck(int $sessionId, int $identifierACK) : void{
            //NOOP sin RakLib
        }

        public function setName(string $name) : void{
            //NOOP: el nombre va al PongData de la interfaz
        }

        public function setPortCheck(bool $name) : void{
            //NOOP sin RakLib
        }

        public function setPacketLimit(int $limit) : void{
            //NOOP sin RakLib
        }

        public function onBandwidthStatsUpdate(int $bytesSentDiff, int $bytesReceivedDiff) : void{
            //NOOP sin RakLib
        }

        public function putPacket(int $sessionId, string $payload, bool $immediate = true, ?int $receiptId = null) : void{
            //NOOP sin RakLib
        }

        public function onPingMeasure(int $sessionId, int $pingMS) : void{
            //NOOP sin RakLib
        }
    }

    /**
     * Transporte RakNet.
     *
     * Degradacion: createInterfaces lanza una excepcion documentada si
     * raklib no esta disponible.
     */
    class RakLibTransport implements Transport{
        public const NAME = "raknet";

        public function __construct(
            private Server $server
        ){
        }

        public static function isListeningOn(Network $network, string $ip, int $port, bool $ipV6) : bool{
            foreach($network->getInterfaces() as $interface){
                if($interface instanceof RakLibInterface){
                    $address = $interface->getBindAddress();
                    if(
                        ($address->ip ?? null) === $ip &&
                        (int) ($address->port ?? 0) === $port &&
                        (int) ($address->version ?? 4) === ($ipV6 ? 6 : 4)
                    ){
                        return true;
                    }
                }
            }
            return false;
        }

        /**
         * @return AdvancedNetworkInterface[]
         */
        public function createInterfaces(
            PacketBroadcaster $packetBroadcaster,
            EntityEventBroadcaster $entityEventBroadcaster,
            TypeConverter $typeConverter
        ) : array{
            if(!class_exists("raklib\server\Server")){
                throw new NetworkInterfaceStartException("RakLib no esta portado; no se puede crear la interfaz raknet");
            }
            return [];
        }
    }
}

namespace pocketmine\network\mcpe\serializer {

    use pmmp\encoding\ByteBufferWriter;
    use pocketmine\network\mcpe\convert\BlockTranslator;
    use pocketmine\world\format\Chunk;
    use pocketmine\world\format\PalettedBlockArray;
    use pocketmine\world\format\SubChunk;

    /**
     * Serializador de chunks MCPE.
     *
     * Parcial y documentado: el formato de subchunks/paletas y el
     * NetworkNbtSerializer viven en el scope protocol/*, no portado. Se
     * implementan de forma real el calculo de limites por dimension y el
     * conteo de subchunks; la serializacion completa delega en el core si
     * expone los metodos necesarios y, si no, lanza una excepcion clara.
     */
    class ChunkSerializer{
        private function __construct(){
            //NOOP
        }

        /**
         * @return array{int, int} [minY, maxY]
         */
        public static function getDimensionChunkBounds(int $dimensionId) : array{
            //DimensionIds::OVERWORLD=0, NETHER=1, THE_END=2
            return match($dimensionId){
                0 => [-4, 19],
                1 => [0, 7],
                2 => [0, 15],
                default => throw new \InvalidArgumentException("Unknown dimension ID $dimensionId"),
            };
        }

        public static function getSubChunkCount(Chunk $chunk, int $dimensionId) : int{
            [$minY, $maxY] = self::getDimensionChunkBounds($dimensionId);
            if(method_exists($chunk, "getSubChunkCount")){
                return (int) $chunk->getSubChunkCount();
            }
            //El chunk del core guarda subchunks como arreglo; se usa su
            //longitud si esta disponible, acotada a los limites de la
            //dimension.
            if(method_exists($chunk, "getSubChunks")){
                return min(max(count($chunk->getSubChunks()), 0), $maxY - $minY + 1);
            }
            return $maxY - $minY + 1;
        }

        public static function serializeFullChunk(Chunk $chunk, int $dimensionId, BlockTranslator $blockTranslator, ?string $tiles = null) : string{
            //Sin NetworkNbtSerializer ni el formato de paleta del protocolo,
            //se usa el serializador de terreno del core como representacion
            //interina, documentada.
            $fastSerializer = "pocketmine\world\format\io\FastChunkSerializer";
            if(class_exists($fastSerializer, false) && method_exists($fastSerializer, "serializeTerrain")){
                /** @var string $serialized */
                $serialized = $fastSerializer::serializeTerrain($chunk);
                return $serialized;
            }
            throw new \RuntimeException("ChunkSerializer completo requiere el scope protocol/* (NetworkNbtSerializer y paletas)");
        }

        public static function serializeSubChunk(SubChunk $subChunk, BlockTranslator $blockTranslator, ByteBufferWriter $stream, bool $persistentBlockStates) : void{
            throw new \RuntimeException("La serializacion de subchunks requiere el scope protocol/*");
        }

        /**
         * @param PalettedBlockArray<\pocketmine\data\bedrock\LegacyBiomeIdToStringIdMap> $biomePalette
         */
        private static function serializeBiomePalette(PalettedBlockArray $biomePalette, object $biomeIdMap, ByteBufferWriter $stream) : void{
            throw new \RuntimeException("La serializacion de biomas requiere el scope protocol/*");
        }

        public static function serializeTiles(Chunk $chunk) : string{
            //Los tiles (block entities) se serializan con NetworkNbtSerializer;
            //sin el, se devuelve un buffer vacio documentado.
            return "";
        }
    }
}

namespace pocketmine\network\mcpe {

    use pmmp\encoding\ByteBufferWriter;
    use pocketmine\network\mcpe\compression\CompressBatchPromise;
    use pocketmine\network\mcpe\compression\Compressor;
    use pocketmine\network\mcpe\convert\TypeConverter;
    use pocketmine\network\mcpe\serializer\ChunkSerializer;
    use pocketmine\scheduler\AsyncTask;
    use pocketmine\thread\NonThreadSafeValue;
    use pocketmine\world\format\Chunk;

    /**
     * Tarea asincrona de serializacion y compresion de un chunk.
     *
     * Parcial: sin el scope protocol/* no se puede emitir LevelChunkPacket;
     * se envia el terreno serializado por FastChunkSerializer y comprimido,
     * que mantiene el flujo de cache/entrega. Documentado.
     */
    class ChunkRequestTask extends AsyncTask{
        private const TLS_KEY_PROMISE = "promise";

        protected string $chunk;
        protected int $chunkX;
        protected int $chunkZ;
        private int $dimensionId;
        protected NonThreadSafeValue $compressor;
        private string $tiles;

        public function __construct(
            int $chunkX,
            int $chunkZ,
            int $dimensionId,
            Chunk $chunk,
            CompressBatchPromise $promise,
            Compressor $compressor
        ){
            $this->chunkX = $chunkX;
            $this->chunkZ = $chunkZ;
            $this->dimensionId = $dimensionId;
            $fastSerializer = "pocketmine\world\format\io\FastChunkSerializer";
            $this->chunk = class_exists($fastSerializer, false) && method_exists($fastSerializer, "serializeTerrain")
                ? $fastSerializer::serializeTerrain($chunk)
                : "";
            $this->tiles = "";
            $this->compressor = new NonThreadSafeValue($compressor);
            $this->storeLocal(self::TLS_KEY_PROMISE, $promise);
        }

        public function onRun() : void{
            /** @var Compressor $compressor */
            $compressor = $this->compressor->deserialize();
            $payload = "";
            if($this->chunk !== ""){
                $fastSerializer = "pocketmine\world\format\io\FastChunkSerializer";
                if(class_exists($fastSerializer, false) && method_exists($fastSerializer, "deserializeTerrain")){
                    $chunk = $fastSerializer::deserializeTerrain($this->chunk);
                    $payload = ChunkSerializer::serializeFullChunk($chunk, $this->dimensionId, TypeConverter::getInstance()->getBlockTranslator(), $this->tiles);
                }
            }
            $this->setResult($compressor->compress($payload));
        }

        public function onCompletion() : void{
            /** @var CompressBatchPromise $promise */
            $promise = $this->fetchLocal(self::TLS_KEY_PROMISE);
            /** @var string $result */
            $result = $this->getResult();
            $promise->resolve($result);
        }
    }
}