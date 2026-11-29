import os
import sys
import subprocess

sys.path.append(os.path.dirname(os.path.abspath(__file__)))
from compare_with_java_world import get_java_chunk_voxels

print(f"{'Chunk':^10} | {'Java Water':>10} {'Rust Water':>10} | {'Java Caves':>10} {'Rust Caves':>10} | {'Java Trees':>10} {'Rust Trees':>10}")
print("-" * 75)

for cz in range(-1, 2):
    for cx in range(-1, 2):
        j_vox = get_java_chunk_voxels(cx, cz)
        if not j_vox:
            continue
        
        j_water = sum(1 for (lx,y,lz), b in j_vox.items() if 'water' in b)
        j_caves = sum(1 for (lx,y,lz), b in j_vox.items() if y >= -60 and y < 55 and b == 'minecraft:air')
        j_trees = sum(1 for (lx,y,lz), b in j_vox.items() if 'leaves' in b or 'log' in b)
        
        cmd = ["target/release/examples/dump_chunk_0_0.exe", str(cx), str(cz)]
        res = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        out = res.stdout
        
        r_water = 0
        r_caves = 0
        r_trees = 0
        for line in out.splitlines():
            if "Cave Air Voxels" in line:
                r_caves = int(line.split(":")[-1].strip())
            elif "Water Voxels:" in line:
                r_water = int(line.split(":")[-1].strip())
            elif "Tree Voxels:" in line:
                r_trees = int(line.split(":")[-1].strip())
                
        print(f"({cx:2d}, {cz:2d})   | {j_water:10d} {r_water:10d} | {j_caves:10d} {r_caves:10d} | {j_trees:10d} {r_trees:10d}")
