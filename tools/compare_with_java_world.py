import os
import sys
import math
import struct
import zlib
import gzip
sys.path.append(os.path.dirname(os.path.abspath(__file__)))
from inspect_java_world import NbtReader, read_chunk_from_mca

REGION_DIR = r"C:\Users\matic\AppData\Roaming\.minecraft\saves\Mundo nuevo (2)\dimensions\minecraft\overworld\region"

def get_block_name(palette_entry):
    if isinstance(palette_entry, str):
        return palette_entry
    if isinstance(palette_entry, dict):
        return palette_entry.get('id') or palette_entry.get('Name') or palette_entry.get('') or 'minecraft:air'
    return 'minecraft:air'

def unpack_section(sec):
    block_states = sec.get("block_states", {})
    palette = [get_block_name(p) for p in block_states.get("palette", [])]
    if not palette:
        return ["minecraft:air"] * 4096
    if len(palette) == 1:
        return palette * 4096
    
    b = max(4, math.ceil(math.log2(len(palette))))
    indices_per_long = 64 // b
    mask = (1 << b) - 1
    longs = block_states.get("data", [])
    
    blocks = []
    # longs are signed 64-bit ints in python, convert to unsigned
    u_longs = [l & 0xFFFFFFFFFFFFFFFF for l in longs]
    
    for i in range(4096):
        l_idx = i // indices_per_long
        bit_off = (i % indices_per_long) * b
        if l_idx < len(u_longs):
            val = (u_longs[l_idx] >> bit_off) & mask
            if val < len(palette):
                blocks.append(palette[val])
            else:
                blocks.append('minecraft:air')
        else:
            blocks.append('minecraft:air')
    return blocks

def get_java_chunk_voxels(cx, cz):
    reg_x = cx >> 5
    reg_z = cz >> 5
    mca_path = os.path.join(REGION_DIR, f"r.{reg_x}.{reg_z}.mca")
    if not os.path.exists(mca_path):
        return None
    chunk = read_chunk_from_mca(mca_path, cx, cz)
    if not chunk:
        return None
    
    # 16x16x384 voxels from Y = -64 to 319
    # indexed by (lx, y + 64, lz)
    world_chunk = {}
    for sec in chunk.get("sections", []):
        y_sec = sec.get("Y")
        if y_sec is None:
            continue
        # Convert signed byte if >= 128
        if y_sec >= 128:
            y_sec -= 256
        if y_sec < -4 or y_sec >= 20:
            continue
        sec_blocks = unpack_section(sec)
        sec_y_base = y_sec * 16
        for dy in range(16):
            y = sec_y_base + dy
            for lz in range(16):
                for lx in range(16):
                    # In Java: (dy * 16 + lz) * 16 + lx
                    b_idx = (dy * 16 + lz) * 16 + lx
                    world_chunk[(lx, y, lz)] = sec_blocks[b_idx]
    return world_chunk

def inspect_java_chunk(cx, cz):
    print(f"\n=======================================================")
    print(f"  OFFICIAL MINECRAFT JAVA 26.3 CHUNK ({cx}, {cz})")
    print(f"=======================================================")
    voxels = get_java_chunk_voxels(cx, cz)
    if not voxels:
        print("Chunk not found!")
        return

    # Print Sea Level (Y = 63) slice
    print("\n--- Java 26.3: Slice at Y = 63 ---")
    header = "   " + "".join(f"{x%10}" for x in range(16))
    print(header)
    for lz in range(16):
        row = []
        for lx in range(16):
            b = voxels.get((lx, 63, lz), 'minecraft:air')
            if 'water' in b:
                row.append('~')
            elif b == 'minecraft:air':
                row.append(' ')
            elif 'grass' in b:
                row.append('G')
            elif 'sand' in b:
                row.append('.')
            elif 'stone' in b:
                row.append('S')
            elif 'gravel' in b:
                row.append('g')
            elif 'dirt' in b:
                row.append('D')
            else:
                row.append('#')
        print(f"{lz:2d} " + "".join(row))

    # Print Highest Solid Surface Block
    print("\n--- Java 26.3: Highest Solid Surface Height & Block ---")
    for lz in range(0, 16, 2):
        row = []
        for lx in range(16):
            highest_y = -64
            highest_b = 'minecraft:air'
            for y in range(319, -64, -1):
                b = voxels.get((lx, y, lz), 'minecraft:air')
                if b != 'minecraft:air' and 'water' not in b:
                    highest_y = y
                    highest_b = b
                    break
            short_name = highest_b.replace('minecraft:', '')
            row.append(f"({lx},{lz}): Y={highest_y:2d} {short_name[:8]}")
        # print sample
        print(f"Z={lz:2d}: Y={highest_y} {highest_b}")

if __name__ == "__main__":
    inspect_java_chunk(0, 0)
    inspect_java_chunk(1, 0)
    inspect_java_chunk(-1, 0)
    inspect_java_chunk(0, 1)
    inspect_java_chunk(0, -1)
