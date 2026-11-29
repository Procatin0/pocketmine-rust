import os
import sys

sys.path.append(os.path.dirname(os.path.abspath(__file__)))
from compare_with_java_world import get_java_chunk_voxels

# Java voxels around (-23, -20)
chunks = {}
for cx in [-2, -1]:
    for cz in [-2, -1]:
        chunks[(cx, cz)] = get_java_chunk_voxels(cx, cz)

def get_java_floor(wx, wz):
    cx = wx >> 4
    cz = wz >> 4
    lx = wx & 15
    lz = wz & 15
    ch = chunks.get((cx, cz))
    if not ch: return 'air'
    for y in range(62, 45, -1):
        b = ch.get((lx, y, lz), 'air').replace('minecraft:', '')
        if b != 'air' and 'water' not in b and 'seagrass' not in b:
            return b
    return 'air'

print("Java River Floor from X = -28 to -16, Z = -26 to -14:")
for wz in range(-26, -13):
    row = []
    for wx in range(-28, -15):
        b = get_java_floor(wx, wz)
        if b == 'dirt': ch = 'D'
        elif b == 'sand': ch = '.'
        elif b == 'clay': ch = 'C'
        elif b == 'gravel': ch = 'g'
        elif 'grass' in b: ch = 'G'
        else: ch = '?'
        row.append(ch)
    print(f"Z={wz:3d}: " + "".join(row))
