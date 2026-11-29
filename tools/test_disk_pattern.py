import random

class JavaRandom:
    def __init__(self, seed):
        self.seed = (seed ^ 0x5DEECE66D) & ((1 << 48) - 1)
    def next(self, bits):
        self.seed = (self.seed * 0x5DEECE66D + 0xB) & ((1 << 48) - 1)
        return self.seed >> (48 - bits)
    def next_int(self, n):
        return self.next(31) % n

# Let's simulate a 32x32 river bed from X=-32..0, Z=-32..0 with base DIRT and disks
grid = [['D' for _ in range(32)] for _ in range(32)]

seed = 0
for cz in range(-3, 1):
    for cx in range(-3, 1):
        # 3 sand disks
        for i in range(3):
            rng = random.Random(seed + cx * 341873128712 + cz * 132897987541 + i * 101)
            dcx = cx * 16 + rng.randint(0, 15)
            dcz = cz * 16 + rng.randint(0, 15)
            r = rng.randint(2, 6)
            for z in range(max(0, dcz - r + 32), min(32, dcz + r + 1 + 32)):
                for x in range(max(0, dcx - r + 32), min(32, dcx + r + 1 + 32)):
                    if (x - 32 - dcx)**2 + (z - 32 - dcz)**2 <= r*r:
                        grid[z][x] = '.'
        # 1 clay disk
        rng = random.Random(seed + cx * 341873128712 + cz * 132897987541 + 999)
        dcx = cx * 16 + rng.randint(0, 15)
        dcz = cz * 16 + rng.randint(0, 15)
        r = rng.randint(2, 3)
        for z in range(max(0, dcz - r + 32), min(32, dcz + r + 1 + 32)):
            for x in range(max(0, dcx - r + 32), min(32, dcx + r + 1 + 32)):
                if (x - 32 - dcx)**2 + (z - 32 - dcz)**2 <= r*r:
                    grid[z][x] = 'C'
        # 1 gravel disk
        rng = random.Random(seed + cx * 341873128712 + cz * 132897987541 + 555)
        dcx = cx * 16 + rng.randint(0, 15)
        dcz = cz * 16 + rng.randint(0, 15)
        r = rng.randint(2, 5)
        for z in range(max(0, dcz - r + 32), min(32, dcz + r + 1 + 32)):
            for x in range(max(0, dcx - r + 32), min(32, dcx + r + 1 + 32)):
                if (x - 32 - dcx)**2 + (z - 32 - dcz)**2 <= r*r:
                    grid[z][x] = 'g'

print("Simulated Disk Pattern:")
for z in range(10, 25):
    print(f"Z={z-32:3d}: " + "".join(grid[z][10:25]))
