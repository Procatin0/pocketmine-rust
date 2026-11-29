<?php

declare(strict_types=1);

/**
 * Compatibilidad PM5 para servicios del servidor:
 * - `pocketmine\lang\*` (1): `LanguageNotFoundException`
 * - `pocketmine\permission\*` (5): `PermissionParserException`,
 *   `PermissionAttachment`, `PermissionAttachmentInfo`,
 *   `PermissibleDelegateTrait`, `PermissibleBase`
 * - `pocketmine\plugin\*` (8): `ResourceProvider`, `DiskResourceProvider`,
 *   `ApiVersion`, `PluginGraylist`, `PluginLoadTriageEntry`, `PluginLoadTriage`,
 *   `PluginLoadabilityChecker`, `PluginLogger`
 * - `pocketmine\timings\*` (1): `TimingsRecord`
 * - `pocketmine\scheduler\*` (4): `DumpWorkerMemoryTask`,
 *   `GarbageCollectionTask`, `TimingsCollectionTask`, `TimingsControlTask`
 * - `pocketmine\thread\*` (2): `ThreadException`, `ThreadCrashException`
 *
 * DEGRADACIONES DOCUMENTADAS:
 * - `\PrefixedLogger` y `\AttachableLogger` no existen en el runtime del
 *   puente: `PluginLogger` implementa `\Logger` directamente con prefijo
 *   propio y gestión de adjuntos (`Closure`), delegando al `\Logger` padre.
 * - `Permissible` en `permission.php` solo declara `hasPermission($permission)`,
 *   `isPermissionSet($permission)` e `isOp()`, y `PermissibleInternal` no
 *   gestiona adjuntos: `PermissibleDelegateTrait` usa parámetro `mixed` para
 *   respetar la contravarianza de `Permissible`, y `PermissibleBase` mantiene
 *   el grafo completo de `PermissionAttachment`/`PermissionAttachmentInfo` y
 *   `ObjectSet` sobre `PermissionManager`, manteniendo sincronizado su
 *   `PermissibleInternal` interno.
 * - `KnownTranslationFactory` en `enchantment.php` intenta instanciar la
 *   interfaz `Translatable`, y `ProtocolInfo` / `Utils::getOS()` no están en el
 *   runtime: `PluginLoadabilityChecker` devuelve objetos anónimos `Translatable`,
 *   detecta el SO con `php_uname()` y omite la comprobación de protocolo MCPE
 *   cuando `ProtocolInfo::CURRENT_PROTOCOL` no está definido.
 * - `TimingsHandler` en `block_tiles.php` solo expone `startTiming()` /
 *   `stopTiming()` y `Server::TARGET_NANOSECONDS_PER_TICK` no está definido:
 *   `TimingsRecord`, `TimingsCollectionTask` y `TimingsControlTask` degradan
 *   sobre `TimingsRecord::getAll()` / `TimingsRecord::reset()` cuando faltan
 *   dichos métodos/constantes.
 * - `AsyncPool` ejecuta tareas en el hilo principal sin `AsyncWorker` activo ni
 *   `Symfony\Component\Filesystem\Path`: `DumpWorkerMemoryTask` cae a
 *   `Server::getInstance()` si `Thread::getCurrentThread()` no es un
 *   `AsyncWorker`, y une rutas con `DIRECTORY_SEPARATOR`.
 */

namespace pocketmine\lang {

    /**
     * Excepción lanzada cuando no se encuentra un idioma solicitado.
     */
    class LanguageNotFoundException extends \RuntimeException
    {
    }
}

namespace pocketmine\permission {

    use pocketmine\plugin\Plugin;
    use pocketmine\plugin\PluginException;
    use pocketmine\utils\ObjectSet;
    use function count;
    use function method_exists;
    use function spl_object_id;

    /**
     * Excepción lanzada por `PermissionParser` ante datos inválidos.
     */
    final class PermissionParserException extends \RuntimeException
    {
    }

    /**
     * Adjunto de permisos asociado a un plugin y suscriptores `Permissible`.
     */
    class PermissionAttachment
    {
        /**
         * @var bool[]
         * @phpstan-var array<string, bool>
         */
        private array $permissions = [];

        /**
         * @var array<int, Permissible>
         */
        private array $subscribers = [];

        /**
         * @throws PluginException
         */
        public function __construct(
            private Plugin $plugin
        ) {
            if (!$plugin->isEnabled()) {
                throw new PluginException("Plugin " . $plugin->getDescription()->getName() . " is disabled");
            }
        }

        public function getPlugin(): Plugin
        {
            return $this->plugin;
        }

        /**
         * @return array<int, Permissible>
         */
        public function getSubscribers(): array
        {
            return $this->subscribers;
        }

        /**
         * @return bool[]
         * @phpstan-return array<string, bool>
         */
        public function getPermissions(): array
        {
            return $this->permissions;
        }

        private function recalculatePermissibles(): void
        {
            foreach ($this->subscribers as $permissible) {
                if (method_exists($permissible, 'recalculatePermissions')) {
                    $permissible->recalculatePermissions();
                }
            }
        }

        public function clearPermissions(): void
        {
            $this->permissions = [];
            $this->recalculatePermissibles();
        }

        /**
         * @param bool[] $permissions
         * @phpstan-param array<string, bool> $permissions
         */
        public function setPermissions(array $permissions): void
        {
            foreach ($permissions as $key => $value) {
                $this->permissions[(string) $key] = (bool) $value;
            }
            $this->recalculatePermissibles();
        }

        /**
         * @param string[] $permissions
         */
        public function unsetPermissions(array $permissions): void
        {
            foreach ($permissions as $node) {
                unset($this->permissions[$node]);
            }
            $this->recalculatePermissibles();
        }

        public function setPermission(Permission|string $name, bool $value): void
        {
            $name = $name instanceof Permission ? $name->getName() : $name;
            if (isset($this->permissions[$name])) {
                if ($this->permissions[$name] === $value) {
                    return;
                }
                // Se elimina primero para conservar el orden de inserción en PHP
                // al resolver conflictos entre permisos heredados.
                unset($this->permissions[$name]);
            }
            $this->permissions[$name] = $value;
            $this->recalculatePermissibles();
        }

        public function unsetPermission(Permission|string $name): void
        {
            $name = $name instanceof Permission ? $name->getName() : $name;
            if (isset($this->permissions[$name])) {
                unset($this->permissions[$name]);
                $this->recalculatePermissibles();
            }
        }

        /**
         * Suscribe un sujeto `Permissible` (`PermissibleInternal` o `PermissibleBase`).
         *
         * DEGRADACION: acepta cualquier `Permissible` (en lugar de solo
         * `PermissibleInternal`) para que `PermissibleBase` pueda recibir
         * recálculos directos cuando cambia el adjunto.
         *
         * @internal
         */
        public function subscribePermissible(Permissible $permissible): void
        {
            $this->subscribers[spl_object_id($permissible)] = $permissible;
        }

        /**
         * @internal
         */
        public function unsubscribePermissible(Permissible $permissible): void
        {
            unset($this->subscribers[spl_object_id($permissible)]);
        }
    }

    /**
     * Metadatos de un permiso efectivo calculado para un `Permissible`.
     */
    class PermissionAttachmentInfo
    {
        public function __construct(
            private string $permission,
            private ?PermissionAttachment $attachment,
            private bool $value,
            private ?PermissionAttachmentInfo $groupPermission
        ) {
        }

        public function getPermission(): string
        {
            return $this->permission;
        }

        public function getAttachment(): ?PermissionAttachment
        {
            return $this->attachment;
        }

        public function getValue(): bool
        {
            return $this->value;
        }

        /**
         * Devuelve la información del permiso padre que originó este permiso, si existe.
         */
        public function getGroupPermissionInfo(): ?PermissionAttachmentInfo
        {
            return $this->groupPermission;
        }
    }

    /**
     * Trait de delegación para implementar `Permissible` sobre otro objeto `$perm`.
     *
     * DEGRADACION: la interfaz `Permissible` de `permission.php` define
     * `hasPermission($permission)` e `isPermissionSet($permission)` sin tipo de
     * parámetro; aquí se usa `mixed $name` para mantener compatibilidad estricta
     * en PHP 8.2.
     */
    trait PermissibleDelegateTrait
    {
        /** @var Permissible */
        private $perm;

        public function setBasePermission(Permission|string $name, bool $grant): void
        {
            $this->perm->setBasePermission($name, $grant);
        }

        public function unsetBasePermission(Permission|string $name): void
        {
            $this->perm->unsetBasePermission($name);
        }

        /**
         * @param Permission|string $name
         */
        public function isPermissionSet(mixed $name): bool
        {
            return $this->perm->isPermissionSet($name);
        }

        /**
         * @param Permission|string $name
         */
        public function hasPermission(mixed $name): bool
        {
            return $this->perm->hasPermission($name);
        }

        public function addAttachment(Plugin $plugin, ?string $name = null, ?bool $value = null): PermissionAttachment
        {
            return $this->perm->addAttachment($plugin, $name, $value);
        }

        public function removeAttachment(PermissionAttachment $attachment): void
        {
            $this->perm->removeAttachment($attachment);
        }

        /**
         * @return bool[]
         * @phpstan-return array<string, bool>
         */
        public function recalculatePermissions(): array
        {
            return $this->perm->recalculatePermissions();
        }

        /**
         * @return ObjectSet|\Closure[]
         * @phpstan-return ObjectSet<\Closure(array<string, bool> $changedPermissionsOldValues) : void>
         */
        public function getPermissionRecalculationCallbacks(): ObjectSet
        {
            return $this->perm->getPermissionRecalculationCallbacks();
        }

        /**
         * @return PermissionAttachmentInfo[]
         */
        public function getEffectivePermissions(): array
        {
            return $this->perm->getEffectivePermissions();
        }
    }

    /**
     * Implementación base de `Permissible` con soporte completo de adjuntos,
     * permisos raíz, herencia de hijos y callbacks de recálculo.
     *
     * DEGRADACION: `PermissibleInternal` en `permission.php` no implementa
     * adjuntos ni `ObjectSet`; `PermissibleBase` mantiene una instancia interna
     * sincronizada para compatibilidad y resuelve el grafo completo sobre
     * `PermissionManager::getInstance()`.
     */
    final class PermissibleBase implements Permissible
    {
        use PermissibleDelegateTrait;

        private PermissibleInternal $permissibleBase;

        /**
         * @var bool[]
         * @phpstan-var array<string, bool>
         */
        private array $rootPermissions = [];

        /**
         * @var PermissionAttachment[]
         * @phpstan-var array<int, PermissionAttachment>
         */
        private array $attachments = [];

        /**
         * @var PermissionAttachmentInfo[]
         * @phpstan-var array<string, PermissionAttachmentInfo>
         */
        private array $permissions = [];

        /**
         * @var ObjectSet<\Closure(array<string, bool> $changedPermissionsOldValues) : void>
         */
        private ObjectSet $permissionRecalculationCallbacks;

        /** @var array<string, true> */
        private array $subscribedPermissions = [];

        private string $subscriptionKey;

        /**
         * @param bool[] $basePermissions
         * @phpstan-param array<string, bool> $basePermissions
         */
        public function __construct(array $basePermissions)
        {
            $this->subscriptionKey = 'permissible#' . spl_object_id($this);
            $this->permissionRecalculationCallbacks = new ObjectSet();
            $this->rootPermissions = $basePermissions;
            $this->permissibleBase = new PermissibleInternal($basePermissions);
            $this->perm = $this->permissibleBase;
            $this->recalculatePermissions();
        }

        public function __destruct()
        {
            $this->destroyCycles();
        }

        public function setBasePermission(Permission|string $name, bool $grant): void
        {
            $key = $name instanceof Permission ? $name->getName() : $name;
            $this->rootPermissions[$key] = $grant;
            $this->permissibleBase->setBasePermission($name, $grant);
            $this->recalculatePermissions();
        }

        public function unsetBasePermission(Permission|string $name): void
        {
            $key = $name instanceof Permission ? $name->getName() : $name;
            unset($this->rootPermissions[$key]);
            $this->permissibleBase->unsetBasePermission($name);
            $this->recalculatePermissions();
        }

        /**
         * @param Permission|string $name
         */
        public function isPermissionSet(mixed $name): bool
        {
            $key = $name instanceof Permission ? $name->getName() : (string) $name;
            return isset($this->permissions[$key]);
        }

        /**
         * @param Permission|string $name
         */
        public function hasPermission(mixed $name): bool
        {
            $key = $name instanceof Permission ? $name->getName() : (string) $name;
            if (isset($this->permissions[$key])) {
                return $this->permissions[$key]->getValue();
            }
            return false;
        }

        public function isOp(): bool
        {
            return false;
        }

        public function addAttachment(Plugin $plugin, ?string $name = null, ?bool $value = null): PermissionAttachment
        {
            if (!$plugin->isEnabled()) {
                throw new PluginException("Plugin " . $plugin->getDescription()->getName() . " is disabled");
            }

            $result = new PermissionAttachment($plugin);
            $this->attachments[spl_object_id($result)] = $result;
            if ($name !== null && $value !== null) {
                $result->setPermission($name, $value);
            }

            $result->subscribePermissible($this);
            $this->recalculatePermissions();

            return $result;
        }

        public function removeAttachment(PermissionAttachment $attachment): void
        {
            $id = spl_object_id($attachment);
            if (isset($this->attachments[$id])) {
                unset($this->attachments[$id]);
                $attachment->unsubscribePermissible($this);
                $this->recalculatePermissions();
            }
        }

        /**
         * @return bool[]
         * @phpstan-return array<string, bool>
         */
        public function recalculatePermissions(): array
        {
            $permManager = PermissionManager::getInstance();
            foreach ($this->subscribedPermissions as $permName => $_) {
                $permManager->unsubscribeFromPermission($permName, $this->subscriptionKey);
            }
            $this->subscribedPermissions = [];

            $oldPermissions = $this->permissions;
            $this->permissions = [];

            foreach ($this->rootPermissions as $name => $isGranted) {
                $name = (string) $name;
                $isGranted = (bool) $isGranted;
                $perm = $permManager->getPermission($name);
                $info = new PermissionAttachmentInfo($name, null, $isGranted, null);
                $this->permissions[$name] = $info;
                $permManager->subscribeToPermission($name, $this->subscriptionKey);
                $this->subscribedPermissions[$name] = true;
                if ($perm !== null) {
                    $this->calculateChildPermissions($perm->getChildren(), !$isGranted, null, $info);
                }
            }

            foreach ($this->attachments as $attachment) {
                $this->calculateChildPermissions($attachment->getPermissions(), false, $attachment, null);
            }

            $diff = [];
            foreach ($this->permissions as $permissionAttachmentInfo) {
                $name = $permissionAttachmentInfo->getPermission();
                if (!isset($oldPermissions[$name])) {
                    $diff[$name] = false;
                } elseif ($oldPermissions[$name]->getValue() !== $permissionAttachmentInfo->getValue()) {
                    continue;
                }
                unset($oldPermissions[$name]);
            }
            foreach ($oldPermissions as $permissionAttachmentInfo) {
                $diff[$permissionAttachmentInfo->getPermission()] = $permissionAttachmentInfo->getValue();
            }

            if (count($diff) > 0) {
                foreach ($this->permissionRecalculationCallbacks as $closure) {
                    $closure($diff);
                }
            }

            return $diff;
        }

        /**
         * @param array<string, bool> $children
         */
        private function calculateChildPermissions(
            array $children,
            bool $invert,
            ?PermissionAttachment $attachment,
            ?PermissionAttachmentInfo $parent
        ): void {
            $permManager = PermissionManager::getInstance();
            foreach ($children as $name => $v) {
                $name = (string) $name;
                $perm = $permManager->getPermission($name);
                $value = ((bool) $v xor $invert);
                $info = new PermissionAttachmentInfo($name, $attachment, $value, $parent);
                $this->permissions[$name] = $info;
                $permManager->subscribeToPermission($name, $this->subscriptionKey);
                $this->subscribedPermissions[$name] = true;

                if ($perm instanceof Permission) {
                    $this->calculateChildPermissions($perm->getChildren(), !$value, $attachment, $info);
                }
            }
        }

        /**
         * @return ObjectSet|\Closure[]
         * @phpstan-return ObjectSet<\Closure(array<string, bool> $changedPermissionsOldValues) : void>
         */
        public function getPermissionRecalculationCallbacks(): ObjectSet
        {
            return $this->permissionRecalculationCallbacks;
        }

        /**
         * @return PermissionAttachmentInfo[]
         */
        public function getEffectivePermissions(): array
        {
            return $this->permissions;
        }

        private function destroyCycles(): void
        {
            $permManager = PermissionManager::getInstance();
            foreach ($this->subscribedPermissions as $permName => $_) {
                $permManager->unsubscribeFromPermission($permName, $this->subscriptionKey);
            }
            $this->subscribedPermissions = [];
            $this->permissions = [];
            foreach ($this->attachments as $attachment) {
                $attachment->unsubscribePermissible($this);
            }
            $this->attachments = [];
            $this->permissionRecalculationCallbacks->clear();
            $this->permissibleBase->destroyCycles();
        }
    }
}

namespace pocketmine\plugin {

    use pocketmine\lang\Translatable;
    use pocketmine\utils\AssumptionFailedError;
    use pocketmine\utils\VersionString;
    use function array_fill_keys;
    use function array_intersect;
    use function array_keys;
    use function array_map;
    use function array_push;
    use function constant;
    use function count;
    use function defined;
    use function extension_loaded;
    use function file_exists;
    use function fopen;
    use function implode;
    use function in_array;
    use function is_array;
    use function is_dir;
    use function is_float;
    use function is_int;
    use function is_string;
    use function method_exists;
    use function php_uname;
    use function phpversion;
    use function rtrim;
    use function spl_object_id;
    use function str_replace;
    use function str_starts_with;
    use function stripos;
    use function strlen;
    use function substr;
    use function usort;
    use function version_compare;
    use const DIRECTORY_SEPARATOR;

    /**
     * Contrato para proveedores de recursos embebidos de un plugin.
     *
     * @deprecated
     */
    interface ResourceProvider
    {
        /**
         * Obtiene un recurso embebido del plugin (el llamador debe cerrar el stream).
         *
         * @return null|resource
         */
        public function getResource(string $filename);

        /**
         * Devuelve todos los recursos empaquetados como ["ruta/en/resources" => SplFileInfo].
         *
         * @return \SplFileInfo[]
         */
        public function getResources(): array;
    }

    /**
     * Proveedor de recursos de plugin leídos desde disco.
     *
     * @deprecated
     */
    class DiskResourceProvider implements ResourceProvider
    {
        private string $file;

        public function __construct(string $path)
        {
            $this->file = rtrim(str_replace(DIRECTORY_SEPARATOR, "/", $path), "/") . "/";
        }

        /**
         * @return null|resource
         */
        public function getResource(string $filename)
        {
            $filename = rtrim(str_replace(DIRECTORY_SEPARATOR, "/", $filename), "/");
            if (file_exists($this->file . $filename)) {
                $resource = fopen($this->file . $filename, "rb");
                if ($resource === false) {
                    throw new AssumptionFailedError("fopen() should not fail on a file which exists");
                }
                return $resource;
            }

            return null;
        }

        /**
         * @return \SplFileInfo[]
         */
        public function getResources(): array
        {
            $resources = [];
            if (is_dir($this->file)) {
                /** @var \SplFileInfo $resource */
                foreach (new \RecursiveIteratorIterator(new \RecursiveDirectoryIterator($this->file)) as $resource) {
                    if ($resource->isFile()) {
                        $path = str_replace(DIRECTORY_SEPARATOR, "/", substr((string) $resource, strlen($this->file)));
                        $resources[$path] = $resource;
                    }
                }
            }

            return $resources;
        }
    }

    /**
     * Utilidades de compatibilidad semántica entre versiones de la API de PM5.
     */
    final class ApiVersion
    {
        private function __construct()
        {
            // NOOP
        }

        /**
         * @param string[] $wantVersionsStr
         */
        public static function isCompatible(string $myVersionStr, array $wantVersionsStr): bool
        {
            $myVersion = new VersionString($myVersionStr);
            foreach ($wantVersionsStr as $versionStr) {
                $version = new VersionString($versionStr);
                if ($version->getBaseVersion() !== $myVersion->getBaseVersion()) {
                    if ($version->getMajor() !== $myVersion->getMajor()) {
                        continue;
                    }

                    if ($version->getMinor() > $myVersion->getMinor()) {
                        continue;
                    }

                    if ($version->getMinor() === $myVersion->getMinor() && $version->getPatch() > $myVersion->getPatch()) {
                        continue;
                    }
                }

                return true;
            }

            return false;
        }

        /**
         * @param string[] $versions
         *
         * @return string[]
         */
        public static function checkAmbiguousVersions(array $versions): array
        {
            $indexedVersions = [];

            foreach ($versions as $str) {
                $v = new VersionString($str);
                if ($v->getSuffix() !== "") {
                    continue;
                }
                if (!isset($indexedVersions[$v->getMajor()])) {
                    $indexedVersions[$v->getMajor()] = [$v];
                } else {
                    $indexedVersions[$v->getMajor()][] = $v;
                }
            }

            $result = [];
            foreach ($indexedVersions as $list) {
                if (count($list) > 1) {
                    array_push($result, ...$list);
                }
            }

            usort($result, static function (VersionString $string1, VersionString $string2): int {
                return $string1->compare($string2);
            });

            return array_map(static function (VersionString $string): string {
                return $string->getBaseVersion();
            }, $result);
        }
    }

    /**
     * Lista blanca / negra de nombres de plugins permitidos al cargar.
     */
    class PluginGraylist
    {
        /**
         * @var true[]
         * @phpstan-var array<string, true>
         */
        private array $plugins;
        private bool $isWhitelist = false;

        /**
         * @param string[] $plugins
         * @phpstan-param list<string> $plugins
         */
        public function __construct(array $plugins = [], bool $whitelist = false)
        {
            $this->plugins = array_fill_keys($plugins, true);
            $this->isWhitelist = $whitelist;
        }

        /**
         * @return string[]
         * @phpstan-return list<string>
         */
        public function getPlugins(): array
        {
            return array_keys($this->plugins);
        }

        public function isWhitelist(): bool
        {
            return $this->isWhitelist;
        }

        public function isAllowed(string $name): bool
        {
            return $this->isWhitelist() === isset($this->plugins[$name]);
        }

        /**
         * @param mixed[] $array
         */
        public static function fromArray(array $array): PluginGraylist
        {
            if (!isset($array["mode"]) || ($array["mode"] !== "whitelist" && $array["mode"] !== "blacklist")) {
                throw new \InvalidArgumentException("\"mode\" must be set");
            }
            $isWhitelist = match ($array["mode"]) {
                "whitelist" => true,
                "blacklist" => false
            };
            $plugins = [];
            if (isset($array["plugins"])) {
                if (!is_array($array["plugins"])) {
                    throw new \InvalidArgumentException("\"plugins\" must be an array");
                }
                foreach ($array["plugins"] as $k => $v) {
                    if (!is_string($v) && !is_int($v) && !is_float($v)) {
                        throw new \InvalidArgumentException("\"plugins\" contains invalid element at position $k");
                    }
                    $plugins[] = (string) $v;
                }
            }
            return new PluginGraylist($plugins, $isWhitelist);
        }

        /**
         * @return mixed[]
         * @phpstan-return array<string, mixed>
         */
        public function toArray(): array
        {
            return [
                "mode" => $this->isWhitelist ? 'whitelist' : 'blacklist',
                "plugins" => $this->plugins
            ];
        }
    }

    /**
     * Entrada de triaje de carga para un candidato de plugin.
     *
     * @internal
     */
    final class PluginLoadTriageEntry
    {
        public function __construct(
            private string $file,
            private PluginLoader $loader,
            private PluginDescription $description
        ) {
        }

        public function getFile(): string
        {
            return $this->file;
        }

        public function getLoader(): PluginLoader
        {
            return $this->loader;
        }

        public function getDescription(): PluginDescription
        {
            return $this->description;
        }
    }

    /**
     * Estructura de clasificación previa de plugins y sus dependencias.
     */
    final class PluginLoadTriage
    {
        /**
         * @var PluginLoadTriageEntry[]
         * @phpstan-var array<string, PluginLoadTriageEntry>
         */
        public array $plugins = [];

        /**
         * @var string[][]
         * @phpstan-var array<string, array<string>>
         */
        public array $dependencies = [];

        /**
         * @var string[][]
         * @phpstan-var array<string, array<string>>
         */
        public array $softDependencies = [];
    }

    /**
     * Valida si un `PluginDescription` es compatible con la API, SO, protocolo
     * y extensiones PHP del servidor actual.
     *
     * DEGRADACION:
     * - `KnownTranslationFactory` en `enchantment.php` falla al intentar instanciar
     *   la interfaz `Translatable`, por lo que aquí se construye una instancia
     *   anónima de `Translatable`.
     * - `Utils::getOS()` no existe en `text.php`: se detecta el identificador de
     *   SO con `php_uname()`.
     * - `ProtocolInfo` no está declarado en el puente: si falta la constante
     *   `ProtocolInfo::CURRENT_PROTOCOL`, no se rechazan plugins por protocolo MCPE.
     */
    final class PluginLoadabilityChecker
    {
        public function __construct(
            private string $apiVersion
        ) {
        }

        public function check(PluginDescription $description): Translatable|null
        {
            $name = $description->getName();
            if (stripos($name, "pocketmine") !== false || stripos($name, "minecraft") !== false || stripos($name, "mojang") !== false) {
                return self::makeTranslatable("Plugin name cannot contain 'PocketMine', 'Minecraft' or 'Mojang'");
            }

            foreach ($description->getCompatibleApis() as $api) {
                if (!VersionString::isValidBaseVersion($api)) {
                    return self::makeTranslatable("Invalid API version \"$api\"");
                }
            }

            if (!ApiVersion::isCompatible($this->apiVersion, $description->getCompatibleApis())) {
                return self::makeTranslatable("Incompatible API version(s): " . implode(", ", $description->getCompatibleApis()));
            }

            $ambiguousVersions = ApiVersion::checkAmbiguousVersions($description->getCompatibleApis());
            if (count($ambiguousVersions) > 0) {
                return self::makeTranslatable("Ambiguous minimum API version(s): " . implode(", ", $ambiguousVersions));
            }

            if (count($description->getCompatibleOperatingSystems()) > 0 && !in_array(self::detectOS(), $description->getCompatibleOperatingSystems(), true)) {
                return self::makeTranslatable("Incompatible operating system: " . implode(", ", $description->getCompatibleOperatingSystems()));
            }

            if (count($pluginMcpeProtocols = $description->getCompatibleMcpeProtocols()) > 0) {
                $protocolConst = \pocketmine\network\mcpe\protocol\ProtocolInfo::class . '::CURRENT_PROTOCOL';
                if (defined($protocolConst)) {
                    $serverMcpeProtocols = [(int) constant($protocolConst)];
                    if (count(array_intersect($pluginMcpeProtocols, $serverMcpeProtocols)) === 0) {
                        return self::makeTranslatable("Incompatible MCPE protocol version(s): " . implode(", ", $pluginMcpeProtocols));
                    }
                }
            }

            foreach ($description->getRequiredExtensions() as $extensionName => $versionConstrs) {
                $extensionName = (string) $extensionName;
                if (!extension_loaded($extensionName)) {
                    return self::makeTranslatable("Required PHP extension \"$extensionName\" is not loaded");
                }
                $gotVersion = phpversion($extensionName);
                if ($gotVersion === false) {
                    $gotVersion = "**UNKNOWN**";
                }

                foreach ($versionConstrs as $k => $constr) {
                    if ($constr === "*") {
                        continue;
                    }
                    if ($constr === "") {
                        return self::makeTranslatable("Empty version constraint at index $k for extension \"$extensionName\"");
                    }
                    foreach (["<=", "le", "<>", "!=", "ne", "<", "lt", "==", "=", "eq", ">=", "ge", ">", "gt"] as $comparator) {
                        if (str_starts_with($constr, $comparator)) {
                            $version = substr($constr, strlen($comparator));
                            if (!version_compare($gotVersion, $version, $comparator)) {
                                return self::makeTranslatable("Incompatible version \"$gotVersion\" for extension \"$extensionName\" (required: \"$constr\")");
                            }
                            continue 2;
                        }
                    }
                    return self::makeTranslatable("Invalid version constraint \"$constr\" for extension \"$extensionName\"");
                }
            }

            return null;
        }

        private static function makeTranslatable(string $text): Translatable
        {
            return new class($text) implements Translatable {
                public function __construct(
                    private string $text
                ) {
                }

                public function getText(): string
                {
                    return $this->text;
                }
            };
        }

        private static function detectOS(): string
        {
            $uname = php_uname("s");
            if (stripos($uname, "Darwin") !== false) {
                return str_starts_with(php_uname("m"), "iP") ? "ios" : "mac";
            }
            if (stripos($uname, "Win") !== false || $uname === "Msys") {
                return "win";
            }
            if (stripos($uname, "Linux") !== false) {
                return @file_exists("/system/build.prop") ? "android" : "linux";
            }
            if (stripos($uname, "BSD") !== false || $uname === "DragonFly") {
                return "bsd";
            }
            return "other";
        }
    }

    /**
     * Logger con prefijo y soporte de adjuntos para plugins.
     *
     * DEGRADACION: `\PrefixedLogger` y `\AttachableLogger` no están declarados en
     * el runtime; esta clase implementa `\Logger` directamente delegando en el
     * logger recibido con el prefijo `[prefix]`.
     */
    class PluginLogger implements \Logger
    {
        /**
         * @var \Closure[]
         * @phpstan-var array<int, \Closure(mixed, string) : void>
         */
        private array $attachments = [];

        public function __construct(
            private \Logger $delegate,
            private string $prefix
        ) {
        }

        public function getPrefix(): string
        {
            return $this->prefix;
        }

        public function setPrefix(string $prefix): void
        {
            $this->prefix = $prefix;
        }

        /**
         * @phpstan-param \Closure(mixed, string) : void $attachment
         */
        public function addAttachment(\Closure $attachment): void
        {
            $this->attachments[spl_object_id($attachment)] = $attachment;
        }

        /**
         * @phpstan-param \Closure(mixed, string) : void $attachment
         */
        public function removeAttachment(\Closure $attachment): void
        {
            unset($this->attachments[spl_object_id($attachment)]);
        }

        public function removeAttachments(): void
        {
            $this->attachments = [];
        }

        /**
         * @return \Closure[]
         * @phpstan-return array<int, \Closure(mixed, string) : void>
         */
        public function getAttachments(): array
        {
            return $this->attachments;
        }

        public function emergency($message)
        {
            $this->log("emergency", $message);
        }

        public function alert($message)
        {
            $this->log("alert", $message);
        }

        public function critical($message)
        {
            $this->log("critical", $message);
        }

        public function error($message)
        {
            $this->log("error", $message);
        }

        public function warning($message)
        {
            $this->log("warning", $message);
        }

        public function notice($message)
        {
            $this->log("notice", $message);
        }

        public function info($message)
        {
            $this->log("info", $message);
        }

        public function debug($message)
        {
            $this->log("debug", $message);
        }

        public function log($level, $message)
        {
            $prefixed = "[" . $this->prefix . "] " . $message;
            switch (strtolower((string) $level)) {
                case "emergency":
                    $this->delegate->emergency($prefixed);
                    break;
                case "alert":
                    $this->delegate->alert($prefixed);
                    break;
                case "critical":
                    $this->delegate->critical($prefixed);
                    break;
                case "error":
                    $this->delegate->error($prefixed);
                    break;
                case "warning":
                case "warn":
                    $this->delegate->warning($prefixed);
                    break;
                case "notice":
                    $this->delegate->notice($prefixed);
                    break;
                case "info":
                    $this->delegate->info($prefixed);
                    break;
                case "debug":
                    $this->delegate->debug($prefixed);
                    break;
                default:
                    $this->delegate->log($level, $prefixed);
                    break;
            }
            foreach ($this->attachments as $attachment) {
                $attachment($level, $message);
            }
        }

        /**
         * @param mixed[]|null $trace
         */
        public function logException(\Throwable $e, ?array $trace = null): void
        {
            if (method_exists($this->delegate, "logException")) {
                $this->delegate->logException($e, $trace ?? []);
                return;
            }
            $this->critical($e::class . ": " . $e->getMessage() . " in " . $e->getFile() . ":" . $e->getLine());
        }
    }
}

namespace pocketmine\timings {

    use pocketmine\Server;
    use pocketmine\utils\AssumptionFailedError;
    use function constant;
    use function defined;
    use function floor;
    use function method_exists;
    use function spl_object_id;

    /**
     * Registro de métricas recolectadas por un `TimingsHandler`.
     *
     * DEGRADACION: `TimingsHandler` en `block_tiles.php` no implementa `reset()`,
     * `getName()` ni `getGroup()`, y `Server::TARGET_NANOSECONDS_PER_TICK` no
     * está declarado en `core.php`; se comprueban dinámicamente con respaldo
     * seguro (`50_000_000` ns por tick y valores por defecto).
     */
    final class TimingsRecord
    {
        private const FALLBACK_NANOSECONDS_PER_TICK = 50_000_000;

        /**
         * @var self[]
         * @phpstan-var array<int, self>
         */
        private static array $records = [];

        private static ?self $currentRecord = null;

        /**
         * @internal
         */
        public static function reset(): void
        {
            foreach (self::$records as $record) {
                if (method_exists($record->handler, "reset")) {
                    $record->handler->reset();
                }
            }
            self::$records = [];
            self::$currentRecord = null;
        }

        /**
         * @return self[]
         * @phpstan-return array<int, self>
         */
        public static function getAll(): array
        {
            return self::$records;
        }

        public static function tick(bool $measure = true): void
        {
            $constName = Server::class . "::TARGET_NANOSECONDS_PER_TICK";
            $targetNs = defined($constName) ? (int) constant($constName) : self::FALLBACK_NANOSECONDS_PER_TICK;

            if ($measure) {
                foreach (self::$records as $record) {
                    if ($record->curCount > 0) {
                        if ($record->curTickTotal > $targetNs) {
                            $record->violations += (int) floor($record->curTickTotal / $targetNs);
                        }
                        $record->curTickTotal = 0;
                        $record->curCount = 0;
                        $record->ticksActive++;
                    }
                }
            } else {
                foreach (self::$records as $record) {
                    $record->totalTime -= $record->curTickTotal;
                    $record->count -= $record->curCount;

                    $record->curTickTotal = 0;
                    $record->curCount = 0;
                }
            }
        }

        private int $count = 0;
        private int $curCount = 0;
        private int $start = 0;
        private int $totalTime = 0;
        private int $curTickTotal = 0;
        private int $violations = 0;
        private int $ticksActive = 0;
        private int $peakTime = 0;

        public function __construct(
            private TimingsHandler $handler,
            private ?TimingsRecord $parentRecord
        ) {
            self::$records[spl_object_id($this)] = $this;
        }

        public function getId(): int
        {
            return spl_object_id($this);
        }

        public function getParentId(): ?int
        {
            return $this->parentRecord?->getId();
        }

        public function getTimerId(): int
        {
            return spl_object_id($this->handler);
        }

        public function getName(): string
        {
            return method_exists($this->handler, "getName") ? (string) $this->handler->getName() : "Unknown";
        }

        public function getGroup(): string
        {
            return method_exists($this->handler, "getGroup") ? (string) $this->handler->getGroup() : "Default";
        }

        public function getCount(): int
        {
            return $this->count;
        }

        public function getCurCount(): int
        {
            return $this->curCount;
        }

        public function getStart(): float
        {
            return $this->start;
        }

        public function getTotalTime(): float
        {
            return $this->totalTime;
        }

        public function getCurTickTotal(): float
        {
            return $this->curTickTotal;
        }

        public function getViolations(): int
        {
            return $this->violations;
        }

        public function getTicksActive(): int
        {
            return $this->ticksActive;
        }

        public function getPeakTime(): int
        {
            return $this->peakTime;
        }

        public function startTiming(int $now): void
        {
            $this->start = $now;
            self::$currentRecord = $this;
        }

        public function stopTiming(int $now): void
        {
            if ($this->start === 0) {
                return;
            }
            if (self::$currentRecord !== $this) {
                if (self::$currentRecord === null) {
                    return;
                }

                throw new AssumptionFailedError("stopTiming() called on a non-current timer");
            }
            self::$currentRecord = $this->parentRecord;
            $diff = $now - $this->start;
            $this->totalTime += $diff;
            $this->curTickTotal += $diff;
            ++$this->curCount;
            ++$this->count;
            $this->start = 0;
            if ($diff > $this->peakTime) {
                $this->peakTime = $diff;
            }
        }

        public static function getCurrentRecord(): ?self
        {
            return self::$currentRecord;
        }
    }
}

namespace pocketmine\scheduler {

    use pocketmine\MemoryDump;
    use pocketmine\plugin\PluginLogger;
    use pocketmine\promise\PromiseResolver;
    use pocketmine\Server;
    use pocketmine\thread\Thread as PmThread;
    use pocketmine\timings\TimingsHandler;
    use pocketmine\timings\TimingsRecord;
    use function class_exists;
    use function gc_collect_cycles;
    use function gc_enable;
    use function gc_mem_caches;
    use function implode;
    use function method_exists;
    use function rtrim;
    use const DIRECTORY_SEPARATOR;

    /**
     * Tarea asíncrona para volcar la memoria de un `AsyncWorker` a disco.
     *
     * DEGRADACION: el `AsyncPool` del puente ejecuta `AsyncTask` en el hilo
     * principal sin `AsyncWorker` activo ni `Symfony\Component\Filesystem\Path`
     * ni `AsyncWorker::getLogger()`. Si no hay `AsyncWorker` actual, vuelca
     * `Server::getInstance()` con el `workerId` asignado a la tarea y une rutas
     * con `DIRECTORY_SEPARATOR`.
     */
    class DumpWorkerMemoryTask extends AsyncTask
    {
        public function __construct(
            private string $outputFolder,
            private int $maxNesting,
            private int $maxStringSize
        ) {
        }

        public function onRun(): void
        {
            $worker = null;
            if (class_exists(\pmmp\thread\Thread::class)) {
                $worker = \pmmp\thread\Thread::getCurrentThread();
            }
            if ($worker === null) {
                $worker = PmThread::getCurrentThread();
            }

            if ($worker instanceof AsyncWorker) {
                $workerId = method_exists($worker, "getAsyncWorkerId") ? $worker->getAsyncWorkerId() : $worker->getId();
                $baseLogger = method_exists($worker, "getLogger")
                    ? $worker->getLogger()
                    : Server::getInstance()->getLogger();
                $target = $worker;
            } else {
                $workerId = $this->getWorkerId() ?? 0;
                $baseLogger = Server::getInstance()->getLogger();
                $target = Server::getInstance();
            }

            $outPath = rtrim($this->outputFolder, "/\\") . DIRECTORY_SEPARATOR . "AsyncWorker#" . $workerId;
            MemoryDump::dumpMemory(
                $target,
                $outPath,
                $this->maxNesting,
                $this->maxStringSize,
                new PluginLogger($baseLogger, "Memory Dump")
            );
        }
    }

    /**
     * Tarea asíncrona que fuerza la recolección de ciclos de PHP en el worker.
     */
    class GarbageCollectionTask extends AsyncTask
    {
        public function onRun(): void
        {
            gc_enable();
            gc_collect_cycles();
            gc_mem_caches();
        }
    }

    /**
     * Tarea asíncrona para recopilar registros de timings del hilo actual.
     *
     * DEGRADACION: `TimingsHandler::printCurrentThreadRecords()` no existe en
     * `block_tiles.php`; si no está disponible, se formatea la colección a
     * partir de `TimingsRecord::getAll()`.
     *
     * @phpstan-type Resolver PromiseResolver<list<string>>
     */
    final class TimingsCollectionTask extends AsyncTask
    {
        private const TLS_KEY_RESOLVER = "resolver";

        /**
         * @phpstan-param PromiseResolver<list<string>> $promiseResolver
         */
        public function __construct(PromiseResolver $promiseResolver)
        {
            $this->storeLocal(self::TLS_KEY_RESOLVER, $promiseResolver);
        }

        public function onRun(): void
        {
            if (method_exists(TimingsHandler::class, "printCurrentThreadRecords")) {
                $this->setResult(TimingsHandler::printCurrentThreadRecords());
                return;
            }

            $groups = [];
            foreach (TimingsRecord::getAll() as $timings) {
                $count = $timings->getCount();
                if ($count === 0) {
                    continue;
                }
                $time = $timings->getTotalTime();
                $avg = $time / $count;
                $groups[$timings->getGroup()][] = implode(" ", [
                    $timings->getName(),
                    "Time: $time",
                    "Count: $count",
                    "Avg: $avg",
                    "Violations: " . $timings->getViolations(),
                    "RecordId: " . $timings->getId(),
                    "ParentRecordId: " . ($timings->getParentId() ?? "none"),
                    "TimerId: " . $timings->getTimerId(),
                    "Ticks: " . $timings->getTicksActive(),
                    "Peak: " . $timings->getPeakTime(),
                ]);
            }

            $result = [];
            foreach ($groups as $groupName => $lines) {
                $result[] = (string) $groupName;
                foreach ($lines as $line) {
                    $result[] = "    $line";
                }
            }
            $this->setResult($result);
        }

        public function onCompletion(): void
        {
            /**
             * @var string[] $result
             * @phpstan-var list<string> $result
             */
            $result = $this->getResult();
            /**
             * @var PromiseResolver $promiseResolver
             * @phpstan-var PromiseResolver<list<string>> $promiseResolver
             */
            $promiseResolver = $this->fetchLocal(self::TLS_KEY_RESOLVER);

            $promiseResolver->resolve($result);
        }
    }

    /**
     * Tarea asíncrona para activar, desactivar o reiniciar los timings.
     *
     * DEGRADACION: `TimingsHandler` en `block_tiles.php` carece de
     * `setEnabled()` / `reload()`, y `\GlobalLogger` no existe en el runtime.
     * `reload()` limpia `TimingsRecord::reset()` y el log se dirige a
     * `Server::getInstance()->getLogger()` como respaldo.
     */
    final class TimingsControlTask extends AsyncTask
    {
        private const ENABLE = 1;
        private const DISABLE = 2;
        private const RELOAD = 3;

        private function __construct(
            private int $operation
        ) {
        }

        public static function setEnabled(bool $enable): self
        {
            return new self($enable ? self::ENABLE : self::DISABLE);
        }

        public static function reload(): self
        {
            return new self(self::RELOAD);
        }

        public function onRun(): void
        {
            $logger = class_exists(\GlobalLogger::class, false)
                ? \GlobalLogger::get()
                : Server::getInstance()->getLogger();

            if ($this->operation === self::ENABLE) {
                if (method_exists(TimingsHandler::class, "setEnabled")) {
                    TimingsHandler::setEnabled(true);
                }
                $logger->debug("Enabled timings");
            } elseif ($this->operation === self::DISABLE) {
                if (method_exists(TimingsHandler::class, "setEnabled")) {
                    TimingsHandler::setEnabled(false);
                }
                $logger->debug("Disabled timings");
            } elseif ($this->operation === self::RELOAD) {
                if (method_exists(TimingsHandler::class, "reload")) {
                    TimingsHandler::reload();
                } else {
                    TimingsRecord::reset();
                }
                $logger->debug("Reset timings");
            } else {
                throw new \InvalidArgumentException("Invalid operation $this->operation");
            }
        }
    }
}

namespace pocketmine\thread {

    /**
     * Excepción base para errores relacionados con hilos.
     */
    class ThreadException extends \RuntimeException
    {
    }

    /**
     * Excepción lanzada cuando un hilo termina con un fallo no capturado.
     */
    final class ThreadCrashException extends ThreadException
    {
        private ThreadCrashInfo $crashInfo;

        public function __construct(string $message, ThreadCrashInfo $crashInfo)
        {
            parent::__construct($message);
            $this->crashInfo = $crashInfo;
        }

        public function getCrashInfo(): ThreadCrashInfo
        {
            return $this->crashInfo;
        }
    }
}
