#!/usr/bin/env python3
"""
fetch_vanilla_data.py

Legal vanilla data extractor for pocketmine-rust.
Follows the PaperMC / Horizon model:
1. Queries official Mojang version manifest (piston-meta.mojang.com).
2. Downloads official server.jar for the target version (default: 1.21.4).
3. Verifies official SHA-1 checksum.
4. Extracts worldgen data (density_function, noise, noise_settings) locally.
5. Never commits or redistributes proprietary assets in Git.
"""

import hashlib
import io
import json
import os
import shutil
import sys
import urllib.request
import zipfile

MANIFEST_URL = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json"
DEFAULT_VERSION = "26.3"

ROOT_DIR = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
CACHE_DIR = os.path.join(ROOT_DIR, ".vanilla_cache")
DATA_DIR = os.path.join(ROOT_DIR, "crates", "bedrock-world", "data")


def fetch_json(url: str):
    req = urllib.request.Request(url, headers={"User-Agent": "pocketmine-rust/fetch-vanilla-data"})
    with urllib.request.urlopen(req) as resp:
        return json.loads(resp.read().decode("utf-8"))


def download_file(url: str, dest_path: str, expected_sha1: str = None):
    os.makedirs(os.path.dirname(dest_path), exist_ok=True)
    if os.path.exists(dest_path) and expected_sha1:
        with open(dest_path, "rb") as f:
            current_sha1 = hashlib.sha1(f.read()).hexdigest()
        if current_sha1.lower() == expected_sha1.lower():
            print(f"[*] Usando archivo existente en cache: {dest_path}")
            return

    print(f"[*] Descargando desde {url}...")
    req = urllib.request.Request(url, headers={"User-Agent": "pocketmine-rust/fetch-vanilla-data"})
    hasher = hashlib.sha1()
    with urllib.request.urlopen(req) as resp, open(dest_path, "wb") as out:
        while True:
            chunk = resp.read(64 * 1024)
            if not chunk:
                break
            hasher.update(chunk)
            out.write(chunk)

    if expected_sha1 and hasher.hexdigest().lower() != expected_sha1.lower():
        os.remove(dest_path)
        raise RuntimeError(f"Error de checksum SHA-1: esperado {expected_sha1}, obtenido {hasher.hexdigest()}")
    print(f"[+] Descarga completada y verificada: {dest_path}")


def main():
    version_id = sys.argv[1] if len(sys.argv) > 1 else DEFAULT_VERSION
    print(f"=== Mojang Vanilla Worldgen Extractor (Version: {version_id}) ===")

    print(f"[*] Consultando manifiesto de Mojang en {MANIFEST_URL}...")
    manifest = fetch_json(MANIFEST_URL)
    version_entry = next((v for v in manifest["versions"] if v["id"] == version_id), None)
    if not version_entry:
        print(f"[-] Error: Version {version_id} no encontrada en el manifiesto.")
        sys.exit(1)

    print(f"[*] Obteniendo paquete de version para {version_id}...")
    version_pkg = fetch_json(version_entry["url"])
    server_info = version_pkg.get("downloads", {}).get("server")
    if not server_info:
        print("[-] Error: No se encontro informacion de descarga de server.jar en el paquete.")
        sys.exit(1)

    server_jar_path = os.path.join(CACHE_DIR, f"server-{version_id}.jar")
    download_file(server_info["url"], server_jar_path, server_info.get("sha1"))

    print(f"[*] Desempaquetando archivos worldgen de {server_jar_path}...")
    with zipfile.ZipFile(server_jar_path) as outer_zip:
        inner_jar_name = f"META-INF/versions/{version_id}/server-{version_id}.jar"
        if inner_jar_name in outer_zip.namelist():
            inner_bytes = outer_zip.read(inner_jar_name)
            game_zip = zipfile.ZipFile(io.BytesIO(inner_bytes))
        else:
            game_zip = outer_zip

        # Extraer archivos worldgen
        extracted_count = 0
        prefix = "data/minecraft/worldgen/"
        for name in game_zip.namelist():
            if name.startswith(prefix):
                rel_path = name[len(prefix):]
                if not rel_path or name.endswith("/"):
                    continue

                # Mapear hacia crates/bedrock-world/data/
                # Manejar noise_settings/overworld.json -> noise_settings_overworld.json
                if rel_path == "noise_settings/overworld.json":
                    target_path = os.path.join(DATA_DIR, "noise_settings_overworld.json")
                else:
                    target_path = os.path.join(DATA_DIR, rel_path)

                os.makedirs(os.path.dirname(target_path), exist_ok=True)
                with open(target_path, "wb") as f:
                    f.write(game_zip.read(name))
                extracted_count += 1

        print(f"[+] Se extrajeron con exito {extracted_count} archivos de datos de worldgen en {DATA_DIR}.")
        print("[+] Proceso completado limpiamente de acuerdo al EULA de Mojang.")


if __name__ == "__main__":
    main()
