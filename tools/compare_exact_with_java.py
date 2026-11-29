import os
import sys
import subprocess
sys.path.append(os.path.dirname(os.path.abspath(__file__)))
from compare_with_java_world import get_java_chunk_voxels

def main():
    print("=== EXTRACTING JAVA 26.3 CHUNK DATA FOR CHUNK (0, 0) ===")
    java_voxels = get_java_chunk_voxels(0, 0)
    
    # Calculate Java surface heights and blocks
    java_heights = {}
    java_surface = {}
    for lx in range(16):
        for lz in range(16):
            h = -64
            sb = 'minecraft:air'
            for y in range(319, -64, -1):
                b = java_voxels.get((lx, y, lz), 'minecraft:air')
                if b != 'minecraft:air':
                    h = y
                    sb = b
                    break
            java_heights[(lx, lz)] = h
            java_surface[(lx, lz)] = sb

    print("\n--- Java 26.3 Surface Height (Y) Matrix (Chunk 0, 0) ---")
    header = "   " + "".join(f"{x:3d}" for x in range(16))
    print(header)
    for lz in range(16):
        row = [f"{java_heights[(lx, lz)]:3d}" for lx in range(16)]
        print(f"{lz:2d} " + "".join(row))

    print("\n--- Java 26.3 Surface Block Matrix (Chunk 0, 0) ---")
    for lz in range(16):
        row = []
        for lx in range(16):
            b = java_surface[(lx, lz)].replace('minecraft:', '')
            if 'water' in b:
                row.append('~')
            elif 'grass' in b:
                row.append('G')
            elif 'sand' in b:
                row.append('.')
            elif 'gravel' in b:
                row.append('g')
            elif 'dirt' in b:
                row.append('D')
            elif 'leaves' in b:
                row.append('L')
            elif 'log' in b:
                row.append('T')
            else:
                row.append('#')
        print(f"{lz:2d} " + "".join(row))

if __name__ == "__main__":
    main()
