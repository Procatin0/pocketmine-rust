<?php

declare(strict_types=1);

/*
 * Implementacion PHP pura de las clases de infraestructura de PocketMine-MP 5
 * que el puente necesita: consola, crash dumps, promesas, resource packs,
 * estadisticas, updater y asistente de primera ejecucion.
 *
 * El codigo sigue la API publica de PM5. Cuando una dependencia del host no
 * existe en este bridge (JsonMapper, VersionString, PrefixedLogger, Process,
 * Filesystem, Terminal, ProtocolInfo, etc.) se indica con DEGRADACION y se
 * resuelve con una implementacion local equivalente.
 */

namespace pocketmine\console {

    use pocketmine\command\CommandSender;
    use pocketmine\lang\Language;
    use pocketmine\lang\Translatable;
    use pocketmine\permission\DefaultPermissions;
    use pocketmine\permission\Permission;
    use pocketmine\permission\PermissibleInternal;
    use pocketmine\Server;
    use pocketmine\utils\TextFormat;

    /**
     * PM5 `pocketmine\console\ConsoleCommandSender`.
     *
     * Envía la salida de los comandos ejecutados desde la consola al logger del
     * servidor, con el mismo prefijo visible que usa PM5.
     *
     * DEGRADACION: el bridge no declara `PermissibleBase` ni
     * `PermissibleDelegateTrait`; se usa `PermissibleInternal`, que es la
     * implementacion equivalente disponible, y se replican los metodos publicos
     * del trait.
     * DEGRADACION: no existe `pocketmine\utils\Terminal`; la salida se emite
     * por el logger del servidor y, si este falla, por STDERR.
     */
    class ConsoleCommandSender implements CommandSender{
        /** @phpstan-var positive-int|null */
        protected ?int $lineHeight = null;

        private PermissibleInternal $perm;

        public function __construct(
            private Server $server,
            private Language $language
        ){
            // La consola tiene todos los permisos raiz concedidos, como en PM5.
            $this->perm = new PermissibleInternal([DefaultPermissions::ROOT_CONSOLE => true]);
        }

        public function getServer() : Server{
            return $this->server;
        }

        public function getLanguage() : Language{
            return $this->language;
        }

        public function sendMessage(Translatable|string $message) : void{
            if($message instanceof Translatable){
                $message = $this->getLanguage()->translate($message);
            }
            foreach(explode("\n", trim($message)) as $line){
                $text = TextFormat::GREEN . "Command output | " . TextFormat::WHITE . $line;
                try{
                    $this->server->getLogger()->info($text);
                }catch(\Throwable){
                    $stream = defined("STDERR") ? STDERR : fopen("php://stderr", "wb");
                    if(is_resource($stream)){
                        fwrite($stream, TextFormat::toANSI($text) . PHP_EOL);
                    }
                }
            }
        }

        public function getName() : string{
            return "CONSOLE";
        }

        public function getScreenLineHeight() : int{
            return $this->lineHeight ?? PHP_INT_MAX;
        }

        public function setScreenLineHeight(?int $height) : void{
            if($height !== null && $height < 1){
                throw new \InvalidArgumentException("Line height must be at least 1");
            }
            $this->lineHeight = $height;
        }

        // Metodos que PM5 aporta mediante PermissibleDelegateTrait.

        public function setBasePermission(Permission|string $name, bool $grant) : void{
            $this->perm->setBasePermission($name, $grant);
        }

        public function unsetBasePermission(Permission|string $name) : void{
            $this->perm->unsetBasePermission($name);
        }

        public function isPermissionSet(Permission|string $name) : bool{
            return $this->perm->isPermissionSet($name);
        }

        /**
         * La interfaz `CommandSender` del bridge declara este parametro sin
         * tipo, por lo que la firma debe permanecer sin tipo para ser
         * compatible. En PM5 el tipo es `Permission|string`.
         *
         * @param Permission|string $permission
         */
        public function hasPermission($permission) : bool{
            return $this->perm->hasPermission($permission);
        }

        public function recalculatePermissions() : void{
            $this->perm->recalculatePermissions();
        }

        public function isPlayer() : bool{
            return false;
        }

        public function isOp() : bool{
            return true;
        }
    }

    /**
     * Lector de lineas de STDIN.
     *
     * DEGRADACION: en Windows `stream_select()` sobre la consola nativa no es
     * fiable (ver el comentario de PM5 en el daemon). Para no bloquear el hilo
     * del servidor se hace una lectura no bloqueante; el host Rust es quien
     * gestiona realmente la consola interactiva.
     */
    final class ConsoleReader{
        /** @var resource|null */
        private $stdin = null;

        public function __construct(){
            $this->initStdin();
        }

        private function initStdin() : void{
            if(is_resource($this->stdin)){
                fclose($this->stdin);
            }
            $stdin = fopen("php://stdin", "r");
            if($stdin === false){
                throw new \RuntimeException("Opening stdin should never fail");
            }
            $this->stdin = $stdin;
        }

        public function readLine() : ?string{
            if(!is_resource($this->stdin)){
                $this->initStdin();
            }

            if(PHP_OS_FAMILY === "Windows"){
                $meta = @stream_get_meta_data($this->stdin);
                $blocking = is_array($meta) ? (bool) ($meta["blocked"] ?? true) : true;
                @stream_set_blocking($this->stdin, false);
                try{
                    $raw = fgets($this->stdin);
                }finally{
                    @stream_set_blocking($this->stdin, $blocking);
                }
                if($raw === false){
                    usleep(200000);
                    return null;
                }
                $line = trim($raw);
                return $line !== "" ? $line : null;
            }

            $r = [$this->stdin];
            $w = null;
            $e = null;
            if(($count = stream_select($r, $w, $e, 0, 200000)) === 0){
                return null;
            }elseif($count === false){
                return null;
            }

            $raw = fgets($this->stdin);
            if($raw === false){
                usleep(200000);
                return null;
            }

            $line = trim($raw);
            return $line !== "" ? $line : null;
        }

        public function __destruct(){
            if(is_resource($this->stdin)){
                fclose($this->stdin);
            }
        }
    }

    /**
     * Daemon de lectura de consola de PM5.
     *
     * DEGRADACION: PM5 delega la lectura en el script
     * `ConsoleReaderChildProcess.php` para poder matar el subproceso en Windows.
     * Ese script no forma parte del brief y el bridge ya tiene un host Rust que
     * posee la consola, por lo que aqui se delega en `ConsoleReader` dentro del
     * mismo proceso. Los tokens de IPC se conservan para no romper la API.
     */
    final class ConsoleReaderChildProcessDaemon{
        public const TOKEN_DELIMITER = ":";
        public const TOKEN_HASH_ALGO = "xxh3";

        private \Logger $logger;
        private int $commandTokenSeed;
        private ?ConsoleReader $reader = null;

        public function __construct(\Logger $logger){
            $this->logger = $logger;
            $this->commandTokenSeed = mt_rand();
            $this->prepareSubprocess();
        }

        private function prepareSubprocess() : void{
            $this->reader = new ConsoleReader();
            try{
                $this->logger->debug("Console reader running in-process (no child process in the bridge)");
            }catch(\Throwable){
                // El logger es opcional en este punto.
            }
        }

        private function shutdownSubprocess() : void{
            // No hay subproceso que terminar; se libera el lector en proceso.
            $this->reader = null;
        }

        public function readLine() : ?string{
            $line = $this->reader?->readLine();
            if($line === null){
                return null;
            }
            $command = preg_replace("#\\x1b\\x5b([^\\x1b]*\\x7e|[\\x40-\\x50])#", "", trim($line));
            if($command === null){
                return null;
            }
            $command = preg_replace('/[[:cntrl:]]/', "", $command);
            if($command === null){
                return null;
            }
            return $command !== "" ? $command : null;
        }

        public function quit() : void{
            $this->shutdownSubprocess();
        }
    }

    /**
     * Utilidades del protocolo de mensajes del lector de consola.
     */
    final class ConsoleReaderChildProcessUtils{
        public const TOKEN_DELIMITER = ":";
        public const TOKEN_HASH_ALGO = "xxh3";

        private function __construct(){
        }

        public static function createMessage(string $line, int &$counter) : string{
            $token = hash(self::TOKEN_HASH_ALGO, $line, options: ["seed" => $counter]);
            $counter++;
            return $line . self::TOKEN_DELIMITER . $token;
        }

        public static function parseMessage(string $message, int &$counter) : ?string{
            $delimiterPos = strrpos($message, self::TOKEN_DELIMITER);
            if($delimiterPos !== false){
                $left = substr($message, 0, $delimiterPos);
                $right = substr($message, $delimiterPos + strlen(self::TOKEN_DELIMITER));
                $expectedToken = hash(self::TOKEN_HASH_ALGO, $left, options: ["seed" => $counter]);
                if($expectedToken === $right){
                    $counter++;
                    return $left;
                }
            }
            return null;
        }
    }
}

namespace pocketmine\crash {

    use pocketmine\plugin\PluginManager;
    use pocketmine\Server;

    /**
     * Datos serializables de un crash dump (formato 4 de PM5).
     */
    final class CrashDumpData implements \JsonSerializable{
        public int $format_version;
        public float $time;
        public float $uptime;

        /** @var mixed[] */
        public array $lastError = [];

        /** @var mixed[] */
        public array $error;

        public string $thread;
        public string $plugin_involvement;
        public string $plugin = "";

        /** @var string[] */
        public array $code = [];

        /** @var string[] */
        public array $trace;

        /** @var CrashDumpDataPluginEntry[] */
        public array $plugins = [];

        /** @var string[] */
        public array $parameters = [];

        public string $serverDotProperties = "";
        public string $pocketmineDotYml = "";

        /** @var array<string, string> */
        public array $extensions = [];

        public ?int $jit_mode = null;
        public string $phpinfo = "";
        public CrashDumpDataGeneral $general;

        /** @return mixed[] */
        public function jsonSerialize() : array{
            $result = (array) $this;
            unset($result["serverDotProperties"], $result["pocketmineDotYml"]);
            $result["pocketmine.yml"] = $this->pocketmineDotYml;
            $result["server.properties"] = $this->serverDotProperties;
            return $result;
        }
    }

    /**
     * Datos generales del servidor incluidos en el crash dump.
     */
    final class CrashDumpDataGeneral{
        /**
         * @param array<string, string> $composer_libraries
         */
        public function __construct(
            public string $name,
            public string $base_version,
            public int $build,
            public bool $is_dev,
            public int $protocol,
            public string $git,
            public string $uname,
            public string $php,
            public string $zend,
            public string $php_os,
            public string $os,
            public array $composer_libraries,
        ){
        }
    }

    /**
     * Entrada de un plugin cargado en el crash dump.
     */
    final class CrashDumpDataPluginEntry{
        /**
         * @param string[] $authors
         * @param string[] $api
         * @param string[] $depends
         * @param string[] $softDepends
         */
        public function __construct(
            public string $name,
            public string $version,
            public array $authors,
            public array $api,
            public bool $enabled,
            public array $depends,
            public array $softDepends,
            public string $main,
            public string $load,
            public string $website,
        ){
        }
    }

    /**
     * Genera y codifica el crash dump.
     *
     * DEGRADACION: `VersionInfo`, `ProtocolInfo`, `Composer\InstalledVersions`,
     * `Utils::printableTrace()`, `Filesystem::cleanPath()` y
     * `ErrorTypeToStringMap` no existen en el bridge. Se calculan localmente
     * valores equivalentes y se documenta donde el dato no esta disponible.
     */
    class CrashDump{
        private const FORMAT_VERSION = 4;

        public const PLUGIN_INVOLVEMENT_NONE = "none";
        public const PLUGIN_INVOLVEMENT_DIRECT = "direct";
        public const PLUGIN_INVOLVEMENT_INDIRECT = "indirect";

        public const FATAL_ERROR_MASK =
            E_ERROR | E_PARSE | E_CORE_ERROR | E_COMPILE_ERROR | E_USER_ERROR | E_RECOVERABLE_ERROR;

        private CrashDumpData $data;
        private string $encodedData;

        public function __construct(
            private Server $server,
            private ?PluginManager $pluginManager
        ){
            $now = microtime(true);

            $this->data = new CrashDumpData();
            $this->data->format_version = self::FORMAT_VERSION;
            $this->data->time = $now;
            $this->data->uptime = $now - $this->server->getStartTime();

            $this->baseCrash();
            $this->generalData();
            $this->pluginsData();
            $this->extraData();

            $json = json_encode($this->data, JSON_UNESCAPED_SLASHES | JSON_THROW_ON_ERROR);
            $compressed = zlib_encode($json, ZLIB_ENCODING_DEFLATE, 9);
            if($compressed === false){
                throw new \RuntimeException("ZLIB compression failed");
            }
            $this->encodedData = $compressed;
        }

        public function getEncodedData() : string{
            return $this->encodedData;
        }

        public function getData() : CrashDumpData{
            return $this->data;
        }

        public function encodeData(CrashDumpRenderer $renderer) : void{
            $renderer->addLine();
            $renderer->addLine("----------------------REPORT THE DATA BELOW THIS LINE-----------------------");
            $renderer->addLine();
            $renderer->addLine("===BEGIN CRASH DUMP===");
            foreach(str_split(base64_encode($this->encodedData), 76) as $line){
                $renderer->addLine($line);
            }
            $renderer->addLine("===END CRASH DUMP===");
        }

        private function pluginsData() : void{
            if($this->pluginManager === null){
                return;
            }
            $plugins = $this->pluginManager->getPlugins();
            ksort($plugins, SORT_STRING);
            foreach($plugins as $p){
                $d = $p->getDescription();
                $this->data->plugins[$d->getName()] = new CrashDumpDataPluginEntry(
                    name: $d->getName(),
                    version: $d->getVersion(),
                    authors: $d->getAuthors(),
                    api: $d->getCompatibleApis(),
                    enabled: $p->isEnabled(),
                    depends: $d->getDepend(),
                    softDepends: $d->getSoftDepend(),
                    main: $d->getMain(),
                    load: strtoupper($d->getOrder()->name),
                    website: $d->getWebsite()
                );
            }
        }

        private function extraData() : void{
            global $argv;

            if($this->configBool("auto-report.send-settings", true)){
                $this->data->parameters = is_array($argv ?? null) ? $argv : [];
                $dataPath = $this->server->getDataPath();
                $serverProperties = @file_get_contents($dataPath . "server.properties");
                if($serverProperties !== false){
                    $this->data->serverDotProperties = preg_replace(
                        "#^rcon\\.password=(.*)$#m",
                        "rcon.password=******",
                        $serverProperties
                    ) ?? $serverProperties;
                }
                $pocketmineYml = @file_get_contents($dataPath . "pocketmine.yml");
                if($pocketmineYml !== false){
                    $this->data->pocketmineDotYml = $pocketmineYml;
                }
            }

            $extensions = [];
            foreach(get_loaded_extensions() as $ext){
                $version = phpversion($ext);
                $extensions[$ext] = $version !== false ? $version : "**UNKNOWN**";
            }
            $this->data->extensions = $extensions;

            $jit = ini_get("opcache.jit");
            $this->data->jit_mode = is_string($jit) && is_numeric($jit) ? (int) $jit : null;

            if($this->configBool("auto-report.send-phpinfo", true)){
                ob_start();
                try{
                    phpinfo();
                }finally{
                    $phpinfo = ob_get_contents();
                    ob_end_clean();
                }
                $this->data->phpinfo = is_string($phpinfo) ? $phpinfo : "";
            }
        }

        private function baseCrash() : void{
            global $lastExceptionError, $lastError;

            if(isset($lastExceptionError) && is_array($lastExceptionError)){
                $error = $lastExceptionError;
            }else{
                $last = error_get_last();
                if($last === null || ($last["type"] & self::FATAL_ERROR_MASK) === 0){
                    throw new \RuntimeException("Crash error information missing - did something use exit()?");
                }
                $error = $last;
                $frames = [];
                foreach(array_slice(debug_backtrace(DEBUG_BACKTRACE_IGNORE_ARGS), 2) as $i => $frame){
                    $frames[] = [
                        "file" => $frame["file"] ?? null,
                        "line" => $frame["line"] ?? 0,
                        "function" => $frame["function"] ?? "{main}",
                        "class" => $frame["class"] ?? "",
                        "type" => $frame["type"] ?? "",
                        "index" => $i,
                    ];
                }
                $error["trace"] = $frames;
                $error["fullFile"] = $error["file"] ?? "";
                $error["file"] = $this->cleanPath($error["fullFile"]);
                if(is_int($error["type"] ?? null)){
                    $error["type"] = $this->errorTypeToString($error["type"]);
                }
                $newline = strpos((string) ($error["message"] ?? ""), "\n");
                if($newline !== false){
                    $error["message"] = substr((string) $error["message"], 0, $newline);
                }
                $error["thread"] = "Main";
            }

            $error["message"] = self::scrub((string) ($error["message"] ?? ""));
            $error["fullFile"] = $error["fullFile"] ?? $error["file"] ?? "";
            $error["file"] = $this->cleanPath((string) $error["file"]);
            $error["thread"] = (string) ($error["thread"] ?? "Main");
            $error["trace"] = $this->normalizeTrace($error["trace"] ?? []);
            if(!isset($error["type"])){
                $error["type"] = "Unknown";
            }

            if(isset($lastError) && is_array($lastError)){
                $this->data->lastError = $lastError;
                $this->data->lastError["message"] = self::scrub(
                    (string) ($this->data->lastError["message"] ?? "")
                );
                $this->data->lastError["trace"] = array_map(
                    fn(array $frame) : string => $frame["printable"],
                    $this->normalizeTrace($lastError["trace"] ?? [])
                );
            }

            $this->data->error = $error;
            unset($this->data->error["fullFile"], $this->data->error["trace"]);

            $this->data->plugin_involvement = self::PLUGIN_INVOLVEMENT_NONE;
            if(!$this->determinePluginFromFile((string) $error["fullFile"], true)){
                foreach($error["trace"] as $frame){
                    $frameFile = $frame["file"];
                    if($frameFile === null){
                        continue;
                    }
                    if($this->determinePluginFromFile($frameFile, false)){
                        break;
                    }
                }
            }

            if($this->configBool("auto-report.send-code", true) && is_file((string) $error["fullFile"])){
                $file = @file((string) $error["fullFile"], FILE_IGNORE_NEW_LINES);
                if($file !== false){
                    $errorLine = (int) ($error["line"] ?? 0);
                    for($l = max(0, $errorLine - 10); $l < $errorLine + 10 && isset($file[$l]); ++$l){
                        $this->data->code[$l + 1] = $file[$l];
                    }
                }
            }

            $this->data->trace = array_map(
                fn(array $frame) : string => $frame["printable"],
                $error["trace"]
            );
            $this->data->thread = $error["thread"];
        }

        /**
         * Normaliza frames de trace de distintas fuentes (arrays del bridge,
         * `ThreadCrashInfoFrame` de PM5 o cadenas) a un formato uniforme.
         *
         * @return array<int, array{printable: string, file: ?string}>
         */
        private function normalizeTrace(mixed $trace) : array{
            if(!is_array($trace)){
                return [];
            }
            $frames = [];
            foreach($trace as $i => $frame){
                if(is_array($frame)){
                    $file = isset($frame["file"]) && is_string($frame["file"]) ? $frame["file"] : null;
                    if(isset($frame["printable"]) && is_string($frame["printable"])){
                        $printable = $frame["printable"];
                    }else{
                        $function = (string) ($frame["class"] ?? "") . (string) ($frame["type"] ?? "") . (string) ($frame["function"] ?? "{main}");
                        $printable = "#" . ($frame["index"] ?? $i) . " ";
                        if($file !== null){
                            $printable .= $this->cleanPath($file) . "(" . (int) ($frame["line"] ?? 0) . "): ";
                        }
                        $printable .= $function . "()";
                    }
                    $frames[] = ["printable" => $printable, "file" => $file];
                }elseif(is_object($frame)){
                    $printable = method_exists($frame, "getPrintableFrame")
                        ? (string) $frame->getPrintableFrame()
                        : (string) $frame;
                    $file = method_exists($frame, "getFile") ? $frame->getFile() : null;
                    $frames[] = ["printable" => $printable, "file" => is_string($file) ? $file : null];
                }elseif(is_string($frame)){
                    $frames[] = ["printable" => $frame, "file" => null];
                }
            }
            return $frames;
        }

        private function determinePluginFromFile(string $filePath, bool $crashFrame) : bool{
            $frameCleanPath = $this->cleanPath($filePath);
            if(!str_starts_with($frameCleanPath, "pmsrc")){
                if($crashFrame){
                    $this->data->plugin_involvement = self::PLUGIN_INVOLVEMENT_DIRECT;
                }else{
                    $this->data->plugin_involvement = self::PLUGIN_INVOLVEMENT_INDIRECT;
                }

                if(file_exists($filePath)){
                    $needle = strtolower(str_replace("\\", "/", $frameCleanPath));
                    foreach($this->server->getPluginManager()->getPlugins() as $plugin){
                        $pluginFile = null;
                        if(method_exists($plugin, "getFile")){
                            $pluginFile = $plugin->getFile();
                        }elseif(property_exists($plugin, "file")){
                            $pluginFile = $plugin->file;
                        }
                        if(!is_string($pluginFile)){
                            continue;
                        }
                        $pluginPath = strtolower(str_replace("\\", "/", $this->cleanPath($pluginFile)));
                        if(str_starts_with($needle, $pluginPath)){
                            $this->data->plugin = $plugin->getName();
                            break;
                        }
                    }
                }
                return true;
            }
            return false;
        }

        private function generalData() : void{
            $versionString = (string) $this->server->getVersion();
            $baseVersion = preg_replace('/\\+(dev\\.)?\\d+$/', "", $versionString) ?? $versionString;
            $isDev = str_contains($versionString, "+dev") || str_contains($versionString, "-dev");
            $build = 0;
            if(preg_match('/\\+(?:dev\\.)?(\\d+)$/', $versionString, $matches) === 1){
                $build = (int) $matches[1];
            }

            // DEGRADACION: ProtocolInfo no esta declarado en el bridge.
            $protocol = 0;
            try{
                $protocol = (int) \pocketmine\network\mcpe\protocol\ProtocolInfo::CURRENT_PROTOCOL;
            }catch(\Throwable){
            }

            $this->data->general = new CrashDumpDataGeneral(
                name: $this->server->getName(),
                base_version: $baseVersion,
                build: $build,
                is_dev: $isDev,
                protocol: $protocol,
                git: "",
                uname: php_uname("a"),
                php: PHP_VERSION,
                zend: zend_version(),
                php_os: PHP_OS,
                os: PHP_OS_FAMILY,
                composer_libraries: []
            );
        }

        private function configBool(string $key, bool $default) : bool{
            $config = $this->server->getConfigGroup();
            if(is_object($config)){
                if(method_exists($config, "getPropertyBool")){
                    return (bool) $config->getPropertyBool($key, $default);
                }
                if(method_exists($config, "get")){
                    $value = $config->get($key, $default);
                    if(is_bool($value)){
                        return $value;
                    }
                    if(is_string($value)){
                        return in_array(strtolower($value), ["1", "true", "yes", "on"], true);
                    }
                    if(is_int($value)){
                        return $value !== 0;
                    }
                }
            }
            return $default;
        }

        /**
         * Sustituye `Filesystem::cleanPath()`. Las rutas del nucleo se
         * etiquetan como `pmsrc` y las de plugins como `plugins`, igual que
         * PM5, para decidir la implicacion de un plugin.
         */
        private function cleanPath(string $path) : string{
            $path = str_replace("\\", "/", $path);
            $dataPath = rtrim(str_replace("\\", "/", $this->server->getDataPath()), "/");
            $pluginPath = $dataPath . "/plugins";
            if($path === $pluginPath || str_starts_with($path, $pluginPath . "/")){
                return "plugins" . substr($path, strlen($pluginPath));
            }
            if($path === $dataPath || str_starts_with($path, $dataPath . "/")){
                return "pmsrc" . substr($path, strlen($dataPath));
            }
            $corePath = rtrim(str_replace("\\", "/", __DIR__), "/");
            if($path === $corePath || str_starts_with($path, $corePath . "/")){
                return "pmsrc" . substr($path, strlen($corePath));
            }
            $cwd = rtrim(str_replace("\\", "/", (string) getcwd()), "/");
            if($cwd !== "" && ($path === $cwd || str_starts_with($path, $cwd . "/"))){
                return "pmsrc" . substr($path, strlen($cwd));
            }
            return $path;
        }

        private static function scrub(string $value) : string{
            return function_exists("mb_scrub") ? mb_scrub($value, "UTF-8") : $value;
        }

        private function errorTypeToString(int $type) : string{
            return match($type){
                E_ERROR => "E_ERROR",
                E_WARNING => "E_WARNING",
                E_PARSE => "E_PARSE",
                E_NOTICE => "E_NOTICE",
                E_CORE_ERROR => "E_CORE_ERROR",
                E_CORE_WARNING => "E_CORE_WARNING",
                E_COMPILE_ERROR => "E_COMPILE_ERROR",
                E_COMPILE_WARNING => "E_COMPILE_WARNING",
                E_USER_ERROR => "E_USER_ERROR",
                E_USER_WARNING => "E_USER_WARNING",
                E_USER_NOTICE => "E_USER_NOTICE",
                E_STRICT => "E_STRICT",
                E_RECOVERABLE_ERROR => "E_RECOVERABLE_ERROR",
                E_DEPRECATED => "E_DEPRECATED",
                E_USER_DEPRECATED => "E_USER_DEPRECATED",
                default => "E_UNKNOWN",
            };
        }
    }

    /**
     * Renderiza un crash dump en formato legible.
     *
     * DEGRADACION: no existe VersionString; la version se compone a mano a
     * partir de base_version, build e is_dev.
     */
    final class CrashDumpRenderer{
        /** @var resource */
        private $fp;

        public function __construct($fp, private CrashDumpData $data){
            $this->fp = $fp;
        }

        public function renderHumanReadable() : void{
            $this->addLine("Crash Dump - " . date("D M j H:i:s Y", (int) $this->data->time));
            $this->addLine();

            $this->renderSection("General", [
                "Name" => $this->data->general->name,
                "Version" => self::formatVersion($this->data->general),
                "Protocol" => $this->data->general->protocol,
                "Git commit" => $this->data->general->git,
                "Uname" => $this->data->general->uname,
                "PHP" => $this->data->general->php,
                "Zend" => $this->data->general->zend,
                "PHP OS" => $this->data->general->php_os,
                "OS" => $this->data->general->os,
                "Composer libraries" => $this->data->general->composer_libraries
            ]);

            $this->renderSection("Error", $this->data->error);
            $this->addLine("Thread: " . $this->data->thread);
            $this->addLine("Plugin involvement: " . $this->data->plugin_involvement);
            if($this->data->plugin !== ""){
                $this->addLine("Plugin: " . $this->data->plugin);
            }
            $this->addLine();

            if(count($this->data->code) > 0){
                $this->addLine("Code:");
                foreach($this->data->code as $line => $code){
                    $this->addLine("  $line: $code");
                }
                $this->addLine();
            }

            if(count($this->data->lastError) > 0){
                $this->renderSection("Previous error", $this->data->lastError);
            }

            if(count($this->data->trace) > 0){
                $this->addLine("Stack trace:");
                foreach($this->data->trace as $line){
                    $this->addLine("  " . $line);
                }
                $this->addLine();
            }

            if(count($this->data->plugins) > 0){
                $this->addLine("Plugins:");
                foreach($this->data->plugins as $name => $plugin){
                    $this->addLine("  $name:");
                    $this->renderValue($plugin, 2);
                }
                $this->addLine();
            }

            $this->renderSection("Server parameters", $this->data->parameters);
            if($this->data->serverDotProperties !== ""){
                $this->renderSection("server.properties", $this->data->serverDotProperties);
            }
            if($this->data->pocketmineDotYml !== ""){
                $this->renderSection("pocketmine.yml", $this->data->pocketmineDotYml);
            }
            $this->renderSection("Extensions", $this->data->extensions);
            if($this->data->jit_mode !== null){
                $this->addLine("JIT mode: " . $this->data->jit_mode);
                $this->addLine();
            }
            if($this->data->phpinfo !== ""){
                $this->addLine("PHP info:");
                $this->renderValue($this->data->phpinfo, 1);
                $this->addLine();
            }
        }

        public function addLine(string $line = "") : void{
            if(is_resource($this->fp)){
                fwrite($this->fp, $line . PHP_EOL);
            }else{
                echo $line . PHP_EOL;
            }
        }

        private function renderSection(string $title, mixed $data) : void{
            $this->addLine($title . ":");
            $this->renderValue($data, 1);
            $this->addLine();
        }

        private function renderValue(mixed $value, int $depth) : void{
            $indent = str_repeat("  ", $depth);
            if(is_array($value) || is_object($value)){
                $entries = is_array($value) ? $value : get_object_vars($value);
                if(count($entries) === 0){
                    $this->addLine($indent . "[]");
                    return;
                }
                foreach($entries as $key => $entry){
                    if(is_array($entry) || is_object($entry)){
                        $this->addLine($indent . $key . ":");
                        $this->renderValue($entry, $depth + 1);
                    }else{
                        $this->addLine($indent . $key . ": " . self::stringify($entry));
                    }
                }
            }else{
                $this->addLine($indent . self::stringify($value));
            }
        }

        private static function stringify(mixed $value) : string{
            if($value === null){
                return "null";
            }
            if(is_bool($value)){
                return $value ? "true" : "false";
            }
            if(is_string($value)){
                if(strlen($value) > 2000){
                    return substr($value, 0, 2000) . "... (truncated)";
                }
                return str_replace(["\r\n", "\n", "\r"], " ", $value);
            }
            if(is_scalar($value)){
                return (string) $value;
            }
            return gettype($value);
        }

        private static function formatVersion(CrashDumpDataGeneral $general) : string{
            $version = $general->base_version;
            if($general->build > 0){
                $version .= "+" . $general->build;
            }
            if($general->is_dev){
                $version .= "-dev";
            }
            return $version;
        }
    }
}

namespace pocketmine\promise {

    /**
     * Estado compartido entre un `Promise` y su `PromiseResolver`.
     *
     * @internal
     */
    final class PromiseSharedData{
        /** @var array<int, \Closure> */
        public array $onSuccess = [];

        /** @var array<int, \Closure> */
        public array $onFailure = [];

        public ?bool $state = null;

        public mixed $result;
    }

    /**
     * Promesa de PM5.
     *
     * Se agrega `onResolve()` como alias compatible de `onCompletion()` porque
     * `network_mcpe_compat.php` ya usa ese nombre. La API principal y sus
     * firmas son las de PM5.
     */
    final class Promise{
        /**
         * @internal No llamar directamente: usar `PromiseResolver`.
         */
        public function __construct(private PromiseSharedData $shared){
        }

        public function onCompletion(\Closure $onSuccess, \Closure $onFailure) : void{
            $state = $this->shared->state;
            if($state === true){
                $onSuccess($this->shared->result);
            }elseif($state === false){
                $onFailure();
            }else{
                $this->shared->onSuccess[spl_object_id($onSuccess)] = $onSuccess;
                $this->shared->onFailure[spl_object_id($onFailure)] = $onFailure;
            }
        }

        public function isResolved() : bool{
            return $this->shared->state === true;
        }

        /**
         * Alias usado por el codigo de red del bridge.
         */
        public function onResolve(\Closure $onSuccess, \Closure $onFailure) : void{
            $this->onCompletion($onSuccess, $onFailure);
        }

        /**
         * Espera a que todas las promesas se resuelvan y devuelve sus valores
         * conservando las claves del array original.
         *
         * @param Promise[] $promises
         */
        public static function all(array $promises) : Promise{
            $resolver = new PromiseResolver();
            if(count($promises) === 0){
                $resolver->resolve([]);
                return $resolver->getPromise();
            }
            $values = [];
            $toResolve = count($promises);
            $continue = true;
            $settled = false;

            foreach($promises as $key => $promise){
                $promise->onCompletion(
                    function(mixed $value) use ($resolver, $key, $toResolve, &$values, &$settled) : void{
                        $values[$key] = $value;
                        if(!$settled && count($values) === $toResolve){
                            $settled = true;
                            $resolver->resolve($values);
                        }
                    },
                    function() use ($resolver, &$continue, &$settled) : void{
                        if($continue && !$settled){
                            $continue = false;
                            $settled = true;
                            $resolver->reject();
                        }
                    }
                );

                if(!$continue){
                    break;
                }
            }

            return $resolver->getPromise();
        }
    }

    /**
     * Resolutor de promesas de PM5.
     */
    final class PromiseResolver{
        private PromiseSharedData $shared;
        private Promise $promise;

        public function __construct(){
            $this->shared = new PromiseSharedData();
            $this->promise = new Promise($this->shared);
        }

        public function resolve(mixed $value) : void{
            if($this->shared->state !== null){
                throw new \LogicException("Promise has already been resolved/rejected");
            }
            $this->shared->state = true;
            $this->shared->result = $value;
            foreach($this->shared->onSuccess as $c){
                $c($value);
            }
            $this->shared->onSuccess = [];
            $this->shared->onFailure = [];
        }

        /**
         * PM5 no recibe motivo de rechazo. El parametro opcional se acepta
         * para no romper a los consumidores del bridge que ya pasan una
         * excepcion (por ejemplo `network_mcpe_compat.php`).
         */
        public function reject(mixed $reason = null) : void{
            if($this->shared->state !== null){
                throw new \LogicException("Promise has already been resolved/rejected");
            }
            $this->shared->state = false;
            foreach($this->shared->onFailure as $c){
                $c();
            }
            $this->shared->onSuccess = [];
            $this->shared->onFailure = [];
        }

        public function getPromise() : Promise{
            return $this->promise;
        }
    }
}

namespace pocketmine\resourcepacks {

    use pocketmine\utils\Config;

    /**
     * Contrato de un resource pack, identico al de PM5.
     */
    interface ResourcePack{
        public function getPackName() : string;

        public function getPackId() : string;

        public function getPackSize() : int;

        public function getPackVersion() : string;

        /** @return string byte-array de 32 bytes */
        public function getSha256() : string;

        /**
         * @param int $start Offset desde el que leer
         * @param int $length Longitud maxima a devolver
         * @return string byte-array
         * @throws \InvalidArgumentException si el chunk no existe
         */
        public function getPackChunk(int $start, int $length) : string;
    }

    /**
     * Error de carga de un resource pack.
     */
    class ResourcePackException extends \RuntimeException{
    }
}

namespace pocketmine\resourcepacks\json {

    /**
     * Modelo de `manifest.json` de un resource pack.
     */
    final class Manifest{
        public int $format_version;
        public ManifestHeader $header;

        /** @var ManifestModuleEntry[] */
        public array $modules;

        public ?ManifestMetadata $metadata = null;

        /** @var string[]|null */
        public ?array $capabilities = null;

        /** @var ManifestDependencyEntry[]|null */
        public ?array $dependencies = null;
    }

    /**
     * Cabecera de `manifest.json`.
     */
    final class ManifestHeader{
        public string $description;
        public string $name;
        public string $uuid;

        /** @var int[] */
        public array $version;

        /** @var int[] */
        public array $min_engine_version;
    }

    /**
     * Metadatos opcionales de `manifest.json`.
     */
    final class ManifestMetadata{
        /** @var string[]|null */
        public ?array $authors = null;

        public ?string $license = null;
        public ?string $url = null;
    }

    /**
     * Modulo de `manifest.json`.
     */
    final class ManifestModuleEntry{
        public string $description;
        public string $type;
        public string $uuid;

        /** @var int[] */
        public array $version;
    }

    /**
     * Dependencia declarada por un resource pack.
     */
    final class ManifestDependencyEntry{
        public string $uuid;

        /** @var int[] */
        public array $version;
    }
}

namespace pocketmine\resourcepacks {

    use pocketmine\resourcepacks\json\Manifest;
    use pocketmine\resourcepacks\json\ManifestDependencyEntry;
    use pocketmine\resourcepacks\json\ManifestHeader;
    use pocketmine\resourcepacks\json\ManifestMetadata;
    use pocketmine\resourcepacks\json\ManifestModuleEntry;

    /**
     * Resource pack en formato ZIP/`mcpack`.
     *
     * DEGRADACION: el bridge no incluye `JsonMapper` ni `Ramsey\Uuid`; el
     * manifiesto se mapea a mano sobre los DTO de `resourcepacks\json` y el
     * UUID se valida con una expresion regular equivalente.
     */
    class ZippedResourcePack implements ResourcePack{
        protected string $path;
        protected Manifest $manifest;
        protected ?string $sha256 = null;

        /** @var resource|null */
        protected $fileResource = null;

        /**
         * @param string $zipPath Ruta al ZIP del resource pack
         * @throws ResourcePackException
         */
        public function __construct(string $zipPath){
            $this->path = $zipPath;

            if(!file_exists($zipPath)){
                throw new ResourcePackException("File not found");
            }
            $size = filesize($zipPath);
            if($size === false){
                throw new ResourcePackException("Unable to determine size of file");
            }
            if($size === 0){
                throw new ResourcePackException("Empty file, probably corrupted");
            }

            $archive = new \ZipArchive();
            if(($openResult = $archive->open($zipPath)) !== true){
                throw new ResourcePackException("Encountered ZipArchive error code $openResult while trying to open $zipPath");
            }

            try{
                $manifestData = $archive->getFromName("manifest.json");
                if($manifestData === false){
                    $manifestPath = null;
                    $manifestIdx = null;
                    for($i = 0; $i < $archive->numFiles; ++$i){
                        $name = $archive->getNameIndex($i);
                        if($name === false){
                            continue;
                        }
                        if(
                            ($manifestPath === null || strlen($name) < strlen($manifestPath)) &&
                            preg_match('#.*/manifest.json$#', $name) === 1
                        ){
                            $manifestPath = $name;
                            $manifestIdx = $i;
                        }
                    }
                    if($manifestIdx !== null){
                        $manifestData = $archive->getFromIndex($manifestIdx);
                        if($manifestData === false){
                            throw new ResourcePackException("Unable to read manifest.json from the archive");
                        }
                    }elseif($archive->locateName("pack_manifest.json") !== false){
                        throw new ResourcePackException("Unsupported old pack format");
                    }else{
                        throw new ResourcePackException("manifest.json not found in the archive root");
                    }
                }
            }finally{
                $archive->close();
            }

            // Algunos packs de Mojang incluyen comentarios en el JSON.
            $manifestData = self::stripJsonComments($manifestData);
            if(str_starts_with($manifestData, "\xEF\xBB\xBF")){
                $manifestData = substr($manifestData, 3);
            }

            try{
                $decoded = json_decode($manifestData, false, 512, JSON_THROW_ON_ERROR);
            }catch(\JsonException $e){
                throw new ResourcePackException("Failed to parse manifest.json: " . $e->getMessage(), 0, $e);
            }
            if(!$decoded instanceof \stdClass){
                throw new ResourcePackException("manifest.json should contain a JSON object, not " . gettype($decoded));
            }

            try{
                $manifest = self::mapManifest($decoded);
            }catch(\InvalidArgumentException $e){
                throw new ResourcePackException("Invalid manifest.json contents: " . $e->getMessage(), 0, $e);
            }
            if(!self::isValidUuid($manifest->header->uuid)){
                throw new ResourcePackException("Resource pack has an invalid UUID");
            }

            $this->manifest = $manifest;
            $resource = fopen($zipPath, "rb");
            if($resource === false){
                throw new ResourcePackException("Unable to open the resource pack for reading");
            }
            $this->fileResource = $resource;
        }

        public function __destruct(){
            if(is_resource($this->fileResource)){
                fclose($this->fileResource);
            }
        }

        public function getPath() : string{
            return $this->path;
        }

        public function getPackName() : string{
            return $this->manifest->header->name;
        }

        public function getPackVersion() : string{
            return implode(".", array_map("strval", $this->manifest->header->version));
        }

        public function getPackId() : string{
            return $this->manifest->header->uuid;
        }

        public function getPackSize() : int{
            $size = filesize($this->path);
            return $size !== false ? $size : 0;
        }

        public function getSha256(bool $cached = true) : string{
            if($this->sha256 === null || !$cached){
                $hash = hash_file("sha256", $this->path, true);
                if($hash === false){
                    throw new ResourcePackException("Unable to hash the resource pack");
                }
                $this->sha256 = $hash;
            }
            return $this->sha256;
        }

        public function getPackChunk(int $start, int $length) : string{
            if($length < 1){
                throw new \InvalidArgumentException("Pack length must be positive");
            }
            if(!is_resource($this->fileResource)){
                throw new \InvalidArgumentException("Resource pack file is not open");
            }
            if(fseek($this->fileResource, $start) !== 0 || feof($this->fileResource)){
                throw new \InvalidArgumentException("Requested a resource pack chunk with invalid start offset");
            }
            $chunk = fread($this->fileResource, $length);
            if($chunk === false){
                throw new \RuntimeException("Failed to read resource pack chunk");
            }
            return $chunk;
        }

        /**
         * Elimina comentarios de linea y de bloque fuera de cadenas JSON.
         */
        private static function stripJsonComments(string $json) : string{
            $out = "";
            $length = strlen($json);
            $inString = false;
            $escaped = false;
            for($i = 0; $i < $length; ++$i){
                $char = $json[$i];
                if($inString){
                    $out .= $char;
                    if($escaped){
                        $escaped = false;
                    }elseif($char === "\\"){
                        $escaped = true;
                    }elseif($char === "\""){
                        $inString = false;
                    }
                    continue;
                }
                if($char === "\""){
                    $inString = true;
                    $out .= $char;
                    continue;
                }
                if($char === "/" && $i + 1 < $length && $json[$i + 1] === "/"){
                    while($i < $length && $json[$i] !== "\n"){
                        ++$i;
                    }
                    $out .= "\n";
                    continue;
                }
                if($char === "/" && $i + 1 < $length && $json[$i + 1] === "*"){
                    $i += 2;
                    while($i + 1 < $length && !($json[$i] === "*" && $json[$i + 1] === "/")){
                        ++$i;
                    }
                    ++$i;
                    continue;
                }
                $out .= $char;
            }
            return $out;
        }

        private static function mapManifest(\stdClass $data) : Manifest{
            $manifest = new Manifest();
            $manifest->format_version = self::requireInt($data, "format_version");

            $headerData = self::requireObject($data, "header");
            $header = new ManifestHeader();
            $header->name = self::requireString($headerData, "name");
            $header->uuid = self::requireString($headerData, "uuid");
            $header->version = self::requireIntArray($headerData, "version");
            if(property_exists($headerData, "description")){
                $header->description = self::requireString($headerData, "description");
            }
            if(property_exists($headerData, "min_engine_version")){
                $header->min_engine_version = self::requireIntArray($headerData, "min_engine_version");
            }
            $manifest->header = $header;

            $modulesData = self::requireArray($data, "modules");
            $modules = [];
            foreach($modulesData as $index => $moduleData){
                if(!$moduleData instanceof \stdClass){
                    throw new \InvalidArgumentException("modules[$index] must be an object");
                }
                $module = new ManifestModuleEntry();
                $module->type = self::requireString($moduleData, "type");
                $module->uuid = self::requireString($moduleData, "uuid");
                $module->version = self::requireIntArray($moduleData, "version");
                if(property_exists($moduleData, "description")){
                    $module->description = self::requireString($moduleData, "description");
                }
                $modules[] = $module;
            }
            $manifest->modules = $modules;

            if(property_exists($data, "metadata") && $data->metadata !== null){
                if(!$data->metadata instanceof \stdClass){
                    throw new \InvalidArgumentException("metadata must be an object");
                }
                $metadata = new ManifestMetadata();
                if(property_exists($data->metadata, "authors") && $data->metadata->authors !== null){
                    $authors = [];
                    foreach(self::requireArray($data->metadata, "authors") as $author){
                        if(!is_string($author)){
                            throw new \InvalidArgumentException("metadata.authors must contain strings");
                        }
                        $authors[] = $author;
                    }
                    $metadata->authors = $authors;
                }
                if(property_exists($data->metadata, "license") && $data->metadata->license !== null){
                    $metadata->license = self::requireString($data->metadata, "license");
                }
                if(property_exists($data->metadata, "url") && $data->metadata->url !== null){
                    $metadata->url = self::requireString($data->metadata, "url");
                }
                $manifest->metadata = $metadata;
            }

            if(property_exists($data, "capabilities") && $data->capabilities !== null){
                $capabilities = [];
                foreach(self::requireArray($data, "capabilities") as $capability){
                    if(!is_string($capability)){
                        throw new \InvalidArgumentException("capabilities must contain strings");
                    }
                    $capabilities[] = $capability;
                }
                $manifest->capabilities = $capabilities;
            }

            if(property_exists($data, "dependencies") && $data->dependencies !== null){
                $dependencies = [];
                foreach(self::requireArray($data, "dependencies") as $index => $dependencyData){
                    if(!$dependencyData instanceof \stdClass){
                        throw new \InvalidArgumentException("dependencies[$index] must be an object");
                    }
                    $dependency = new ManifestDependencyEntry();
                    $dependency->uuid = self::requireString($dependencyData, "uuid");
                    $dependency->version = self::requireIntArray($dependencyData, "version");
                    $dependencies[] = $dependency;
                }
                $manifest->dependencies = $dependencies;
            }

            return $manifest;
        }

        private static function requireObject(\stdClass $data, string $key) : \stdClass{
            if(!property_exists($data, $key) || !($data->{$key} instanceof \stdClass)){
                throw new \InvalidArgumentException("Missing or invalid required property '$key'");
            }
            return $data->{$key};
        }

        private static function requireString(\stdClass $data, string $key) : string{
            if(!property_exists($data, $key) || !is_string($data->{$key})){
                throw new \InvalidArgumentException("Missing or invalid required property '$key'");
            }
            return $data->{$key};
        }

        private static function requireInt(\stdClass $data, string $key) : int{
            if(!property_exists($data, $key) || !is_int($data->{$key})){
                throw new \InvalidArgumentException("Missing or invalid required property '$key'");
            }
            return $data->{$key};
        }

        /** @return array<int, mixed> */
        private static function requireArray(\stdClass $data, string $key) : array{
            if(!property_exists($data, $key) || !is_array($data->{$key})){
                throw new \InvalidArgumentException("Missing or invalid required property '$key'");
            }
            return $data->{$key};
        }

        /** @return int[] */
        private static function requireIntArray(\stdClass $data, string $key) : array{
            $values = self::requireArray($data, $key);
            $result = [];
            foreach($values as $value){
                if(!is_int($value)){
                    throw new \InvalidArgumentException("$key must contain integers");
                }
                $result[] = $value;
            }
            return $result;
        }

        private static function isValidUuid(string $uuid) : bool{
            return preg_match('/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i', $uuid) === 1;
        }
    }

    /**
     * Carga y mantiene la pila de resource packs del servidor.
     *
     * DEGRADACION: no existe `pocketmine\RESOURCE_PATH` ni `Symfony\Path`; si
     * falta `resource_packs.yml` se crea un archivo por defecto equivalente.
     * `Ramsey\Uuid` se sustituye por una validacion local del formato UUID.
     */
    class ResourcePackManager{
        private string $path;
        private bool $serverForceResources = false;

        /** @var ResourcePack[] */
        private array $resourcePacks = [];

        /** @var array<string, ResourcePack> */
        private array $uuidList = [];

        /** @var array<string, string> */
        private array $encryptionKeys = [];

        /**
         * @param string $path Ruta al directorio de resource packs
         */
        public function __construct(string $path, \Logger $logger){
            $this->path = $path;

            if(!file_exists($this->path)){
                $logger->debug("Resource packs path $path does not exist, creating directory");
                if(!@mkdir($this->path) && !is_dir($this->path)){
                    throw new \RuntimeException("Unable to create resource packs directory $path");
                }
            }elseif(!is_dir($this->path)){
                throw new \InvalidArgumentException("Resource packs path $path exists and is not a directory");
            }

            $resourcePacksYml = $this->joinPath($this->path, "resource_packs.yml");
            if(!file_exists($resourcePacksYml)){
                $defaultConfig = new Config($resourcePacksYml, Config::YAML, [
                    "force_resources" => false,
                    "resource_stack" => []
                ]);
                $defaultConfig->save();
            }

            $resourcePacksConfig = new Config($resourcePacksYml, Config::YAML, []);
            $this->serverForceResources = (bool) $resourcePacksConfig->get("force_resources", false);

            $logger->info("Loading resource packs...");

            $resourceStack = $resourcePacksConfig->get("resource_stack", []);
            if(!is_array($resourceStack)){
                throw new \InvalidArgumentException("\"resource_stack\" key should contain a list of pack names");
            }

            foreach(array_values($resourceStack) as $pos => $pack){
                if(!is_string($pack) && !is_int($pack) && !is_float($pack)){
                    $logger->critical("Found invalid entry in resource pack list at offset $pos of type " . gettype($pack));
                    continue;
                }
                $pack = (string) $pack;
                try{
                    $newPack = $this->loadPackFromPath($this->joinPath($this->path, $pack));

                    $index = strtolower($newPack->getPackId());
                    if(!self::isValidUuid($index)){
                        throw new ResourcePackException("Invalid UUID ($index)");
                    }
                    $this->uuidList[$index] = $newPack;
                    $this->resourcePacks[] = $newPack;

                    $keyPath = $this->joinPath($this->path, $pack . ".key");
                    if(file_exists($keyPath)){
                        $key = @file_get_contents($keyPath);
                        if($key === false){
                            throw new ResourcePackException("Could not read encryption key file");
                        }
                        $key = rtrim($key, "\r\n");
                        if(strlen($key) !== 32){
                            throw new ResourcePackException("Invalid encryption key length, must be exactly 32 bytes");
                        }
                        $this->encryptionKeys[$index] = $key;
                    }
                }catch(ResourcePackException $e){
                    $logger->critical("Could not load resource pack \"$pack\": " . $e->getMessage());
                }
            }

            $logger->debug("Successfully loaded " . count($this->resourcePacks) . " resource packs");
        }

        private function loadPackFromPath(string $packPath) : ResourcePack{
            if(!file_exists($packPath)){
                throw new ResourcePackException("File or directory not found");
            }
            if(is_dir($packPath)){
                throw new ResourcePackException("Directory resource packs are unsupported");
            }

            $extension = strtolower(pathinfo($packPath, PATHINFO_EXTENSION));
            if($extension === "zip" || $extension === "mcpack"){
                return new ZippedResourcePack($packPath);
            }

            throw new ResourcePackException("Format not recognized");
        }

        /**
         * Devuelve el directorio desde el que se cargan los packs.
         */
        public function getPath() : string{
            return $this->path . DIRECTORY_SEPARATOR;
        }

        public function resourcePacksRequired() : bool{
            return $this->serverForceResources;
        }

        public function setResourcePacksRequired(bool $value) : void{
            $this->serverForceResources = $value;
        }

        /** @return ResourcePack[] */
        public function getResourceStack() : array{
            return $this->resourcePacks;
        }

        /**
         * @param ResourcePack[] $resourceStack
         */
        public function setResourceStack(array $resourceStack) : void{
            $uuidList = [];
            $resourcePacks = [];
            foreach($resourceStack as $pack){
                if(!$pack instanceof ResourcePack){
                    throw new \InvalidArgumentException("Resource stack must only contain ResourcePack instances");
                }
                $uuid = strtolower($pack->getPackId());
                if(!self::isValidUuid($uuid)){
                    throw new \InvalidArgumentException("Invalid resource pack UUID ($uuid)");
                }
                if(isset($uuidList[$uuid])){
                    throw new \InvalidArgumentException("Cannot load two resource pack with the same UUID ($uuid)");
                }
                $uuidList[$uuid] = $pack;
                $resourcePacks[] = $pack;
            }
            $this->resourcePacks = $resourcePacks;
            $this->uuidList = $uuidList;
        }

        public function getPackById(string $id) : ?ResourcePack{
            return $this->uuidList[strtolower($id)] ?? null;
        }

        /** @return string[] */
        public function getPackIdList() : array{
            return array_keys($this->uuidList);
        }

        public function getPackEncryptionKey(string $id) : ?string{
            return $this->encryptionKeys[strtolower($id)] ?? null;
        }

        public function setPackEncryptionKey(string $id, ?string $key) : void{
            $id = strtolower($id);
            if($key === null){
                unset($this->encryptionKeys[$id]);
            }elseif(isset($this->uuidList[$id])){
                if(strlen($key) !== 32){
                    throw new \InvalidArgumentException("Encryption key must be exactly 32 bytes long");
                }
                $this->encryptionKeys[$id] = $key;
            }else{
                throw new \InvalidArgumentException("Unknown pack ID $id");
            }
        }

        private function joinPath(string $base, string $path) : string{
            if(preg_match('#^([A-Za-z]:[\\\\/]|/)#', $path) === 1){
                return $path;
            }
            return rtrim($base, "/\\") . DIRECTORY_SEPARATOR . ltrim($path, "/\\");
        }

        private static function isValidUuid(string $uuid) : bool{
            return preg_match('/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i', $uuid) === 1;
        }
    }
}

namespace pocketmine\stats {

    use pocketmine\player\Player;
    use pocketmine\scheduler\AsyncTask;
    use pocketmine\Server;
    use pocketmine\utils\Internet;

    /**
     * Tarea asincrona que envia estadisticas anonimas al endpoint de PM5.
     *
     * DEGRADACION: el bridge no tiene `VersionInfo`, `ProtocolInfo`,
     * `Process`, `Utils::getOS()`, `Utils::getCoreCount()` ni
     * `Utils::getMachineUniqueId()`. Se usan equivalentes locales y los
     * valores no disponibles se envian como 0/cadena vacia.
     */
    class SendUsageTask extends AsyncTask{
        public const TYPE_OPEN = 1;
        public const TYPE_STATUS = 2;
        public const TYPE_CLOSE = 3;

        public string $endpoint;
        public string $data;

        /**
         * @param string[] $playerList
         */
        public function __construct(Server $server, int $type, array $playerList = []){
            $host = self::configString($server->getConfigGroup(), "anonymous-statistics.host", "stats.pocketmine.net");
            $endpoint = "http://" . $host . "/";

            $serverId = $server->getServerUniqueId();
            $serverId = is_object($serverId) && method_exists($serverId, "toString")
                ? (string) $serverId->toString()
                : (string) $serverId;

            $data = [];
            $data["uniqueServerId"] = $serverId;
            $data["uniqueMachineId"] = self::machineUniqueId();
            $data["uniqueRequestId"] = self::hashToUuid(md5($serverId . microtime(false)));

            switch($type){
                case self::TYPE_OPEN:
                    $data["event"] = "open";

                    $version = (string) $server->getVersion();
                    $baseVersion = preg_replace('/\\+.*$/', "", $version) ?? $version;
                    $build = 0;
                    if(preg_match('/\\+(?:dev\\.)?(\\d+)$/', $version, $matches) === 1){
                        $build = (int) $matches[1];
                    }
                    $protocol = 0;
                    try{
                        $protocol = (int) \pocketmine\network\mcpe\protocol\ProtocolInfo::CURRENT_PROTOCOL;
                    }catch(\Throwable){
                    }

                    $data["server"] = [
                        "port" => $server->getPort(),
                        "software" => $server->getName(),
                        "fullVersion" => $version,
                        "version" => $baseVersion,
                        "build" => $build,
                        "api" => $server->getApiVersion(),
                        "minecraftVersion" => $server->getVersion(),
                        "protocol" => $protocol
                    ];

                    $data["system"] = [
                        "operatingSystem" => PHP_OS_FAMILY,
                        "cores" => self::coreCount(),
                        "phpVersion" => PHP_VERSION,
                        "machine" => php_uname("a"),
                        "release" => php_uname("r"),
                        "platform" => php_uname("m")
                    ];

                    $data["players"] = [
                        "count" => 0,
                        "limit" => $server->getMaxPlayers()
                    ];

                    $plugins = [];
                    foreach($server->getPluginManager()->getPlugins() as $plugin){
                        $description = $plugin->getDescription();
                        $plugins[$description->getName()] = [
                            "name" => $description->getName(),
                            "version" => $description->getVersion(),
                            "enabled" => $plugin->isEnabled()
                        ];
                    }
                    $data["plugins"] = $plugins;
                    break;

                case self::TYPE_STATUS:
                    $data["event"] = "status";

                    $ticksPerSecond = method_exists($server, "getTicksPerSecondAverage")
                        ? $server->getTicksPerSecondAverage()
                        : $server->getTicksPerSecond();
                    $tickUsage = method_exists($server, "getTickUsageAverage")
                        ? $server->getTickUsageAverage()
                        : $server->getTickUsage();
                    $data["server"] = [
                        "ticksPerSecond" => $ticksPerSecond,
                        "tickUsage" => $tickUsage,
                        "ticks" => $server->getTick()
                    ];

                    $playerList = array_map("md5", $playerList);
                    $players = array_map(
                        function(Player $player) : string{
                            return md5($player->getUniqueId()->getBytes());
                        },
                        $server->getOnlinePlayers()
                    );

                    $data["players"] = [
                        "count" => count($players),
                        "limit" => $server->getMaxPlayers(),
                        "currentList" => array_values($players),
                        "historyList" => array_values($playerList)
                    ];

                    $data["system"] = [
                        "mainMemory" => memory_get_usage(),
                        "totalMemory" => memory_get_usage(),
                        "availableMemory" => memory_get_usage(true),
                        "threadCount" => 1
                    ];
                    break;

                case self::TYPE_CLOSE:
                    $data["event"] = "close";
                    $data["crashing"] = method_exists($server, "isRunning") ? $server->isRunning() : false;
                    break;
            }

            $this->endpoint = $endpoint . "api/post";
            $encoded = json_encode($data, JSON_THROW_ON_ERROR);
            $this->data = (string) $encoded;
        }

        public function onRun() : void{
            Internet::postURL($this->endpoint, $this->data, 5, [
                "Content-Type: application/json",
                "Content-Length: " . strlen($this->data)
            ]);
        }

        private static function configString(mixed $config, string $key, string $default) : string{
            if(is_object($config)){
                if(method_exists($config, "getPropertyString")){
                    return (string) $config->getPropertyString($key, $default);
                }
                if(method_exists($config, "get")){
                    $value = $config->get($key, $default);
                    if(is_scalar($value)){
                        return (string) $value;
                    }
                }
            }
            return $default;
        }

        private static function coreCount() : int{
            $value = getenv("NUMBER_OF_PROCESSORS");
            if(is_string($value) && is_numeric($value) && (int) $value > 0){
                return (int) $value;
            }
            return 1;
        }

        private static function machineUniqueId() : string{
            $seed = php_uname("a") . "|" . php_uname("n") . "|" . PHP_BINARY;
            $uid = function_exists("getmyuid") ? (string) getmyuid() : "";
            return self::hashToUuid(md5($seed . "|" . $uid));
        }

        private static function hashToUuid(string $hash) : string{
            $hash = substr($hash, 0, 32);
            return substr($hash, 0, 8) . "-" .
                substr($hash, 8, 4) . "-" .
                substr($hash, 12, 4) . "-" .
                substr($hash, 16, 4) . "-" .
                substr($hash, 20, 12);
        }
    }
}

namespace pocketmine\updater {

    use pocketmine\event\server\UpdateNotifyEvent;
    use pocketmine\scheduler\AsyncTask;
    use pocketmine\Server;
    use pocketmine\utils\Internet;

    /**
     * Informacion devuelta por la API de actualizaciones.
     */
    final class UpdateInfo{
        public string $php_version;
        public string $base_version;
        public bool $is_dev;
        public string $channel;
        public string $git_commit;
        public string $mcpe_version;
        public int $build;
        public int $date;
        public string $details_url;
        public string $download_url;
        public string $source_url;
    }

    /**
     * Tarea asincrona de comprobacion de actualizaciones.
     *
     * DEGRADACION: sin `JsonMapper`, la respuesta se mapea a mano validando
     * los campos requeridos y sus tipos.
     */
    class UpdateCheckTask extends AsyncTask{
        private const TLS_KEY_UPDATER = "updater";

        private string $error = "Unknown error";

        public function __construct(
            UpdateChecker $updater,
            private string $endpoint,
            private string $channel
        ){
            $this->storeLocal(self::TLS_KEY_UPDATER, $updater);
        }

        public function onRun() : void{
            $error = "";
            $response = Internet::getURL($this->endpoint . "?channel=" . $this->channel, 4, [], $error);
            $this->error = $error;

            if($response !== null){
                $decoded = json_decode($response->getBody(), true);
                if(is_array($decoded)){
                    if(isset($decoded["error"]) && is_string($decoded["error"])){
                        $this->error = $decoded["error"];
                    }else{
                        try{
                            $this->setResult(self::mapUpdateInfo($decoded));
                        }catch(\InvalidArgumentException $e){
                            $this->error = "Invalid JSON response data: " . $e->getMessage();
                        }
                    }
                }else{
                    $this->error = "Invalid response data";
                }
            }
        }

        public function onCompletion() : void{
            $updater = $this->fetchLocal(self::TLS_KEY_UPDATER);
            if(!$updater instanceof UpdateChecker){
                return;
            }
            if($this->hasResult()){
                $response = $this->getResult();
                if($response instanceof UpdateInfo){
                    $updater->checkUpdateCallback($response);
                }else{
                    $updater->checkUpdateError($this->error);
                }
            }else{
                $updater->checkUpdateError($this->error);
            }
        }

        /**
         * @param array<string, mixed> $response
         */
        private static function mapUpdateInfo(array $response) : UpdateInfo{
            $info = new UpdateInfo();
            $info->php_version = self::requireString($response, "php_version");
            $info->base_version = self::requireString($response, "base_version");
            $info->is_dev = self::requireBool($response, "is_dev");
            $info->channel = self::requireString($response, "channel");
            $info->git_commit = self::requireString($response, "git_commit");
            $info->mcpe_version = self::requireString($response, "mcpe_version");
            $info->build = self::requireInt($response, "build");
            $info->date = self::requireInt($response, "date");
            $info->details_url = self::requireString($response, "details_url");
            $info->download_url = self::requireString($response, "download_url");
            $info->source_url = self::requireString($response, "source_url");
            return $info;
        }

        private static function requireString(array $response, string $key) : string{
            if(!isset($response[$key]) || !is_string($response[$key])){
                throw new \InvalidArgumentException("Missing or invalid property '$key'");
            }
            return $response[$key];
        }

        private static function requireBool(array $response, string $key) : bool{
            if(!isset($response[$key]) || !is_bool($response[$key])){
                throw new \InvalidArgumentException("Missing or invalid property '$key'");
            }
            return $response[$key];
        }

        private static function requireInt(array $response, string $key) : int{
            if(!isset($response[$key]) || !is_int($response[$key])){
                throw new \InvalidArgumentException("Missing or invalid property '$key'");
            }
            return $response[$key];
        }
    }

    /**
     * Comprobador de actualizaciones.
     *
     * DEGRADACION: sin `VersionString` ni `VersionInfo`, las versiones se
     * comparan con un parser local. Como el bridge no expone el numero de
     * build de la distribucion, se usa 1 cuando no hay build en la version.
     * Tampoco existe `PrefixedLogger`; los mensajes se prefijan a mano.
     */
    class UpdateChecker{
        protected Server $server;
        protected string $endpoint;
        protected ?UpdateInfo $updateInfo = null;
        private \Logger $logger;

        public function __construct(Server $server, string $endpoint){
            $this->server = $server;
            $this->logger = $server->getLogger();
            $this->endpoint = "http://$endpoint/api/";

            if(self::configBool($server->getConfigGroup(), "auto-updater.enabled", true)){
                $this->doCheck();
            }
        }

        public function checkUpdateError(string $error) : void{
            $this->logger->debug("Update Checker: Async update check failed due to \"$error\"");
        }

        public function checkUpdateCallback(UpdateInfo $updateInfo) : void{
            $this->checkUpdate($updateInfo);
            if($this->hasUpdate()){
                try{
                    (new UpdateNotifyEvent($this))->call();
                }catch(\Throwable $e){
                    $this->logger->debug("Update Checker: could not dispatch UpdateNotifyEvent: " . $e->getMessage());
                }
                if(self::configBool($this->server->getConfigGroup(), "auto-updater.on-update.warn-console", true)){
                    $this->showConsoleUpdate();
                }
            }else{
                $isDev = $this->isDevelopmentBuild();
                if(!$isDev && $this->getChannel() !== "stable"){
                    $this->showChannelSuggestionStable();
                }elseif($isDev && $this->getChannel() === "stable"){
                    $this->showChannelSuggestionBeta();
                }
            }
        }

        public function hasUpdate() : bool{
            return $this->updateInfo !== null;
        }

        public function showConsoleUpdate() : void{
            if($this->updateInfo === null){
                return;
            }
            $messages = [
                "Your version of " . $this->server->getName() . " is out of date. Version " .
                $this->formatVersion($this->updateInfo) . " was released on " .
                date("D M j h:i:s Y", $this->updateInfo->date)
            ];
            $messages[] = "Details: " . $this->updateInfo->details_url;
            $messages[] = "Download: " . $this->updateInfo->download_url;
            $this->printConsoleMessage($messages, "warning");
        }

        protected function showChannelSuggestionStable() : void{
            $this->printConsoleMessage([
                "You're running a Stable build, but you're receiving update notifications for " . ucfirst($this->getChannel()) . " builds.",
                "To get notified about new Stable builds only, change 'preferred-channel' in your pocketmine.yml to 'stable'."
            ]);
        }

        protected function showChannelSuggestionBeta() : void{
            $this->printConsoleMessage([
                "You're running a Beta build, but you're receiving update notifications for Stable builds.",
                "To get notified about new Beta or Development builds, change 'preferred-channel' in your pocketmine.yml to 'beta' or 'development'."
            ]);
        }

        /**
         * @param string[] $lines
         */
        protected function printConsoleMessage(array $lines, string $logLevel = "info") : void{
            foreach($lines as $line){
                $this->logger->log($logLevel, "Update Checker: " . $line);
            }
        }

        public function getUpdateInfo() : ?UpdateInfo{
            return $this->updateInfo;
        }

        public function doCheck() : void{
            $this->server->getAsyncPool()->submitTask(new UpdateCheckTask($this, $this->endpoint, $this->getChannel()));
        }

        protected function checkUpdate(UpdateInfo $updateInfo) : void{
            $current = $this->parseVersion((string) $this->server->getVersion());
            $new = $this->parseVersion($updateInfo->base_version);
            if($new === null || $current === null){
                $this->logger->debug("Update Checker: invalid version, assuming no update");
                return;
            }

            // El build real de la distribucion no esta expuesto por el host.
            if($current["build"] === 0){
                $current["build"] = 1;
            }

            if($this->compareVersions($new, $current) > 0){
                $this->updateInfo = $updateInfo;
            }else{
                $this->logger->debug("Update Checker: API reported version is older or the same (" . $this->formatVersion($updateInfo) . "), not showing notification");
            }
        }

        public function getChannel() : string{
            return strtolower(self::configString($this->server->getConfigGroup(), "auto-updater.preferred-channel", "stable"));
        }

        public function getEndpoint() : string{
            return $this->endpoint;
        }

        private function isDevelopmentBuild() : bool{
            $version = (string) $this->server->getVersion();
            return str_contains($version, "+dev") || str_contains($version, "-dev");
        }

        /** @return array{numbers: array{int, int, int}, isDev: bool, suffix: string, build: int}|null */
        private function parseVersion(string $version) : ?array{
            if(preg_match('/^(\\d+)\\.(\\d+)\\.(\\d+)(?:-([A-Za-z0-9]+))?(?:\\+dev(?:\\.(\\d+))?)?$/', $version, $matches) !== 1){
                return null;
            }
            return [
                "numbers" => [(int) $matches[1], (int) $matches[2], (int) $matches[3]],
                "isDev" => isset($matches[4]) ? false : str_contains($version, "+dev"),
                "suffix" => (string) ($matches[4] ?? ""),
                "build" => (int) ($matches[5] ?? 0)
            ];
        }

        /**
         * @param array{numbers: array{int, int, int}, isDev: bool, suffix: string, build: int} $target
         * @param array{numbers: array{int, int, int}, isDev: bool, suffix: string, build: int} $current
         */
        private function compareVersions(array $target, array $current) : int{
            for($i = 0; $i < 3; ++$i){
                if($target["numbers"][$i] !== $current["numbers"][$i]){
                    return $target["numbers"][$i] <=> $current["numbers"][$i];
                }
            }
            if($target["isDev"] !== $current["isDev"]){
                return $target["isDev"] ? -1 : 1;
            }
            if(($target["suffix"] === "") !== ($current["suffix"] === "")){
                return $target["suffix"] !== "" ? -1 : 1;
            }
            return $target["build"] <=> $current["build"];
        }

        private function formatVersion(UpdateInfo $info) : string{
            $version = $info->base_version;
            if($info->is_dev){
                $version .= "+dev";
            }
            return $version;
        }

        private static function configBool(mixed $config, string $key, bool $default) : bool{
            if(is_object($config)){
                if(method_exists($config, "getPropertyBool")){
                    return (bool) $config->getPropertyBool($key, $default);
                }
                if(method_exists($config, "get")){
                    $value = $config->get($key, $default);
                    if(is_bool($value)){
                        return $value;
                    }
                    if(is_string($value)){
                        return in_array(strtolower($value), ["1", "true", "yes", "on"], true);
                    }
                    if(is_int($value)){
                        return $value !== 0;
                    }
                }
            }
            return $default;
        }

        private static function configString(mixed $config, string $key, string $default) : string{
            if(is_object($config)){
                if(method_exists($config, "getPropertyString")){
                    return (string) $config->getPropertyString($key, $default);
                }
                if(method_exists($config, "get")){
                    $value = $config->get($key, $default);
                    if(is_scalar($value)){
                        return (string) $value;
                    }
                }
            }
            return $default;
        }
    }
}

namespace pocketmine\wizard {

    use pocketmine\lang\Language;
    use pocketmine\player\GameMode;
    use pocketmine\utils\Config;
    use pocketmine\utils\Internet;

    /**
     * Asistente interactivo de primera configuracion.
     *
     * DEGRADACION: no existen `KnownTranslationFactory`, `ServerProperties`,
     * `VersionInfo` ni `Symfony\Component\Filesystem\Path`. Los textos se
     * emiten en ingles plano, las claves de `server.properties` se escriben
     * como literales y las rutas se unen localmente.
     */
    class SetupWizard{
        /** @deprecated */
        public const DEFAULT_NAME = "PocketMine-MP Server";

        /** @deprecated */
        public const DEFAULT_PORT = 19132;

        /** @deprecated */
        public const DEFAULT_PLAYERS = 20;

        private Language $lang;

        public function __construct(private string $dataPath){
        }

        public function run() : bool{
            $this->message("PocketMine-MP set-up wizard");
            $this->message("Please select a language to use for the server:");
            foreach(self::languageList() as $code => $name){
                $this->writeLine("  $code - $name");
            }

            $lang = strtolower($this->getInput("Language", "eng", "#^[a-z]{2,3}$#"));
            if(!isset(self::languageList()[$lang])){
                $this->error("Unknown language '$lang', falling back to eng");
                $lang = "eng";
            }
            $this->lang = new Language($lang);
            $this->message("Selected language: " . self::languageList()[$lang]);

            if(!$this->showLicense()){
                return false;
            }

            try{
                $config = new Config($this->joinPath($this->dataPath, "server.properties"), Config::PROPERTIES, []);
                $config->set("language", $lang);
                $config->save();
            }catch(\Throwable $e){
                $this->error("Could not write server.properties: " . $e->getMessage());
                return false;
            }

            if(strtolower($this->getInput("Do you want to skip the setup wizard?", "n", "#^[yn]$#")) === "y"){
                $this->printIpDetails();
                return true;
            }

            $this->welcome();
            $this->generateBaseConfig($config);
            $this->generateUserFiles($config);
            $this->networkFunctions($config);

            try{
                $config->save();
            }catch(\Throwable $e){
                $this->error("Could not save server.properties: " . $e->getMessage());
                return false;
            }

            $this->printIpDetails();
            $this->endWizard();
            return true;
        }

        private function showLicense() : bool{
            $this->writeLine();
            $this->writeLine("PocketMine-MP is free software: you can redistribute it and/or modify");
            $this->writeLine("it under the terms of the GNU Lesser General Public License as published");
            $this->writeLine("by the Free Software Foundation, either version 3 of the License, or");
            $this->writeLine("(at your option) any later version.");
            $this->writeLine();
            $this->writeLine("This program is distributed in the hope that it will be useful,");
            $this->writeLine("but WITHOUT ANY WARRANTY; without even the implied warranty of");
            $this->writeLine("MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the");
            $this->writeLine("GNU Lesser General Public License for more details.");
            $this->writeLine();
            $this->writeLine("You should have received a copy of the GNU Lesser General Public License");
            $this->writeLine("along with this program. If not, see <https://www.gnu.org/licenses/>.");
            $this->writeLine();

            if(strtolower($this->getInput("Do you accept the license?", "y", "#^[yn]$#")) !== "y"){
                $this->error("You must accept the license to use PocketMine-MP.");
                sleep(5);
                return false;
            }
            return true;
        }

        private function welcome() : void{
            $this->message("Welcome to the PocketMine-MP set-up wizard.");
            $this->message("This wizard will help you configure your server.");
        }

        private function generateBaseConfig(Config $config) : void{
            $name = $this->getInput("Server name", self::DEFAULT_NAME);
            $config->set("motd", $name);
            $this->message("Server name set to \"$name\"");

            $port = $this->getPort("Server port", self::DEFAULT_PORT);
            $config->set("server-port", $port);

            $portV6 = $this->getPort("Server port (IPv6)", $port);
            $config->set("server-portv6", $portV6);

            $gameModeInput = strtolower($this->getInput("Game mode (survival/creative/adventure/spectator)", "survival"));
            $gameMode = match($gameModeInput){
                "creative" => GameMode::fromId(GameMode::CREATIVE),
                "adventure" => GameMode::fromId(GameMode::ADVENTURE),
                "spectator" => GameMode::fromId(GameMode::SPECTATOR),
                default => GameMode::fromId(GameMode::SURVIVAL)
            };
            $config->set("gamemode", strtolower($gameMode->getEnglishName()));

            $maxPlayers = $this->getInt("Maximum players", self::DEFAULT_PLAYERS, 1);
            $config->set("max-players", $maxPlayers);

            $viewDistance = $this->getInt("View distance", 10, 2);
            $config->set("view-distance", $viewDistance);

            $whitelist = strtolower($this->getInput("Enable whitelist?", "n", "#^[yn]$#")) === "y";
            $config->set("white-list", $whitelist);
        }

        private function generateUserFiles(Config $config) : void{
            $this->ensureFile($this->joinPath($this->dataPath, "ops.txt"));
            $this->ensureFile($this->joinPath($this->dataPath, "white-list.txt"));
            $this->ensureFile($this->joinPath($this->dataPath, "banned-players.txt"));
            $this->ensureFile($this->joinPath($this->dataPath, "banned-ips.txt"));

            $operator = strtolower($this->getInput("Operator name (leave empty to skip)", ""));
            if($operator !== ""){
                $opsPath = $this->joinPath($this->dataPath, "ops.txt");
                if(@file_put_contents($opsPath, $operator . "\n", FILE_APPEND) === false){
                    $this->error("Could not write ops.txt");
                }
            }
            $this->message("User files created.");
        }

        private function networkFunctions(Config $config) : void{
            $query = strtolower($this->getInput("Enable query?", "y", "#^[yn]$#")) === "y";
            $config->set("enable-query", $query);
            $config->set("enable-rcon", false);
            $this->message("Network settings configured.");
        }

        private function printIpDetails() : void{
            $external = "unknown";
            $internal = "unknown";
            try{
                $external = Internet::getIP() ?? "unknown";
            }catch(\Throwable){
            }
            try{
                $internal = Internet::getInternalIP() ?? "unknown";
            }catch(\Throwable){
            }
            $this->message("Your server's public IP is: $external");
            $this->message("Your server's local IP is: $internal");
        }

        private function endWizard() : void{
            $this->message("The wizard has finished. Starting the server in 4 seconds...");
            sleep(4);
        }

        private function writeLine(string $line = "") : void{
            echo $line . PHP_EOL;
        }

        private function readLine() : string{
            $line = fgets(STDIN);
            return $line === false ? "" : rtrim($line, "\r\n");
        }

        private function message(string $message) : void{
            $this->writeLine("[*] " . $message);
        }

        private function error(string $message) : void{
            $this->writeLine("[!] " . $message);
        }

        /**
         * Lee una linea. `$validate` es una expresion regular opcional; si no
         * coincide se vuelve a preguntar hasta 3 veces.
         */
        private function getInput(string $message, string $default = "", string $validate = "") : string{
            for($attempt = 0; $attempt < 3; ++$attempt){
                $suffix = $default !== "" ? " (default: $default)" : "";
                $this->writeLine("[?] " . $message . $suffix . ": ");
                $input = trim($this->readLine());
                if($input === ""){
                    $input = $default;
                }
                if($validate === "" || preg_match($validate, $input) === 1){
                    return $input;
                }
                $this->error("Invalid input, please try again.");
            }
            return $default;
        }

        private function getInt(string $message, int $default, int $min) : int{
            $value = $this->getInput($message, (string) $default, '#^[0-9]+$#');
            $int = (int) $value;
            return max($min, $int);
        }

        private function getPort(string $message, int $default) : int{
            $port = $this->getInt($message, $default, 1);
            while($port > 65535){
                $this->error("Port must be between 1 and 65535.");
                $port = $this->getInt($message, $default, 1);
            }
            return $port;
        }

        private function ensureFile(string $path) : void{
            if(!file_exists($path) && @touch($path) === false){
                $this->error("Could not create " . basename($path));
            }
        }

        private function joinPath(string $base, string $path) : string{
            return rtrim($base, "/\\") . DIRECTORY_SEPARATOR . ltrim($path, "/\\");
        }

        /** @return array<string, string> */
        private static function languageList() : array{
            return [
                "eng" => "English",
                "spa" => "Espanol",
                "por" => "Portugues",
                "deu" => "Deutsch",
                "fra" => "Francais",
                "ita" => "Italiano",
                "rus" => "Russkiy",
                "zho" => "Zhongwen",
                "jpn" => "Nihongo",
                "kor" => "Hangugeo"
            ];
        }
    }
}
