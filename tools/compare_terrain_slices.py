import os
import sys
import subprocess
import re

sys.path.append(os.path.dirname(os.path.abspath(__file__)))
from compare_with_java_world import get_java_chunk_voxels

def compare_chunk(cx, cz):
    print(f"\n=======================================================")
    print(f"       COMPARING CHUNK ({cx:2d}, {cz:2d}) [Java 26.3 vs Rust]")
    print(f"=======================================================")
    
    java_voxels = get_java_chunk_voxels(cx, cz)
    if not java_voxels:
        print(f"Chunk ({cx}, {cz}) not found in Java save!")
        return

    # Java solid heights & surface blocks
    j_solid_h = {}
    j_surf_b = {}
    for lx in range(16):
        for lz in range(16):
            sh = -64
            sb = 'minecraft:air'
            for y in range(319, -64, -1):
                b = java_voxels.get((lx, y, lz), 'minecraft:air')
                if b != 'minecraft:air' and sb == 'minecraft:air':
                    sb = b
                if b not in ('minecraft:air', 'minecraft:water') and 'leaves' not in b and 'log' not in b and 'wood' not in b:
                    sh = y
                    break
            j_solid_h[(lx, lz)] = sh
            j_surf_b[(lx, lz)] = sb

    # Run Rust generator
    res = subprocess.check_output(
        ['cargo', 'run', '--quiet', '--example', 'dump_chunk_0_0', '--', str(cx), str(cz)],
        text=True
    )

    # Parse Rust solid heights
    lines = res.splitlines()
    r_solid_h = {}
    in_solid = False
    row_idx = 0
    for line in lines:
        if '--- Solid Terrain Height' in line:
            in_solid = True
            continue
        if in_solid:
            parts = line.strip().split()
            if not parts:
                continue
            if len(parts) == 17: # lz followed by 16 values
                lz = int(parts[0])
                for lx in range(16):
                    r_solid_h[(lx, lz)] = int(parts[lx + 1])

    # Compute difference statistics
    diffs = []
    for lz in range(16):
        for lx in range(16):
            jh = j_solid_h[(lx, lz)]
            rh = r_solid_h.get((lx, lz), -64)
            diffs.append(abs(jh - rh))

    mae = sum(diffs) / len(diffs)
    max_err = max(diffs)
    exact_matches = sum(1 for d in diffs if d == 0)
    within_1 = sum(1 for d in diffs if d <= 1)
    within_2 = sum(1 for d in diffs if d <= 2)

    print(f"Solid Terrain Height Statistics:")
    print(f"  Mean Absolute Error (MAE): {mae:.2f} blocks")
    print(f"  Exact matches:             {exact_matches}/256 ({exact_matches/256*100:.1f}%)")
    print(f"  Within ±1 block:           {within_1}/256 ({within_1/256*100:.1f}%)")
    print(f"  Within ±2 blocks:          {within_2}/256 ({within_2/256*100:.1f}%)")
    print(f"  Max error:                 {max_err} blocks")

    print("\n--- Difference Matrix (Java - Rust) ---")
    header = "   " + "".join(f"{x:3d}" for x in range(16))
    print(header)
    for lz in range(16):
        row = [f"{j_solid_h[(lx, lz)] - r_solid_h.get((lx, lz), -64):+3d}" for lx in range(16)]
        print(f"{lz:2d} " + "".join(row))

if __name__ == "__main__":
    compare_chunk(0, 0)
    compare_chunk(1, 0)
    compare_chunk(-1, 0)
    compare_chunk(0, 1)
    compare_chunk(0, -1)
