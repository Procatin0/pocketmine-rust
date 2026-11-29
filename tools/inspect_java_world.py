import os
import gzip
import zlib
import struct
import json

LEVEL_DAT = r"C:\Users\matic\AppData\Roaming\.minecraft\saves\Mundo nuevo (2)\level.dat"
REGION_DIR = r"C:\Users\matic\AppData\Roaming\.minecraft\saves\Mundo nuevo (2)\dimensions\minecraft\overworld\region"

TAG_END = 0
TAG_BYTE = 1
TAG_SHORT = 2
TAG_INT = 3
TAG_LONG = 4
TAG_FLOAT = 5
TAG_DOUBLE = 6
TAG_BYTE_ARRAY = 7
TAG_STRING = 8
TAG_LIST = 9
TAG_COMPOUND = 10
TAG_INT_ARRAY = 11
TAG_LONG_ARRAY = 12

class NbtReader:
    def __init__(self, data):
        self.data = data
        self.offset = 0

    def read_byte(self):
        val = self.data[self.offset]
        self.offset += 1
        return val

    def read_short(self):
        val = struct.unpack_from(">h", self.data, self.offset)[0]
        self.offset += 2
        return val

    def read_int(self):
        val = struct.unpack_from(">i", self.data, self.offset)[0]
        self.offset += 4
        return val

    def read_long(self):
        val = struct.unpack_from(">q", self.data, self.offset)[0]
        self.offset += 8
        return val

    def read_float(self):
        val = struct.unpack_from(">f", self.data, self.offset)[0]
        self.offset += 4
        return val

    def read_double(self):
        val = struct.unpack_from(">d", self.data, self.offset)[0]
        self.offset += 8
        return val

    def read_string(self):
        length = self.read_short()
        val = self.data[self.offset:self.offset+length].decode('utf-8', errors='replace')
        self.offset += length
        return val

    def read_tag(self, tag_type):
        if tag_type == TAG_BYTE:
            return self.read_byte()
        elif tag_type == TAG_SHORT:
            return self.read_short()
        elif tag_type == TAG_INT:
            return self.read_int()
        elif tag_type == TAG_LONG:
            return self.read_long()
        elif tag_type == TAG_FLOAT:
            return self.read_float()
        elif tag_type == TAG_DOUBLE:
            return self.read_double()
        elif tag_type == TAG_BYTE_ARRAY:
            length = self.read_int()
            val = self.data[self.offset:self.offset+length]
            self.offset += length
            return val
        elif tag_type == TAG_STRING:
            return self.read_string()
        elif tag_type == TAG_LIST:
            elem_type = self.read_byte()
            length = self.read_int()
            return [self.read_tag(elem_type) for _ in range(length)]
        elif tag_type == TAG_COMPOUND:
            result = {}
            while True:
                tt = self.read_byte()
                if tt == TAG_END:
                    break
                name = self.read_string()
                val = self.read_tag(tt)
                result[name] = val
            return result
        elif tag_type == TAG_INT_ARRAY:
            length = self.read_int()
            val = struct.unpack_from(f">{length}i", self.data, self.offset)
            self.offset += length * 4
            return list(val)
        elif tag_type == TAG_LONG_ARRAY:
            length = self.read_int()
            val = struct.unpack_from(f">{length}q", self.data, self.offset)
            self.offset += length * 8
            return list(val)
        else:
            raise ValueError(f"Unknown tag type {tag_type} at offset {self.offset}")

    def parse(self):
        root_tag = self.read_byte()
        if root_tag != TAG_COMPOUND:
            raise ValueError(f"Root tag is not compound: {root_tag}")
        root_name = self.read_string()
        return self.read_tag(TAG_COMPOUND)

def read_level_dat():
    with gzip.open(LEVEL_DAT, "rb") as f:
        data = f.read()
    reader = NbtReader(data)
    nbt = reader.parse()
    data_tag = nbt.get("Data", {})
    print("=== LEVEL.DAT ===")
    print("LevelName:", data_tag.get("LevelName"))
    print("Version:", data_tag.get("Version"))
    print("DataVersion:", data_tag.get("DataVersion"))
    world_gen = data_tag.get("WorldGenSettings", {})
    print("Seed:", world_gen.get("seed"))
    print("GenerateFeatures:", world_gen.get("generate_features"))
    print("Spawn:", data_tag.get("SpawnX"), data_tag.get("SpawnY"), data_tag.get("SpawnZ"))

def read_chunk_from_mca(mca_path, chunk_x, chunk_z):
    # chunk_x and chunk_z are world chunk coords.
    # Local coords within region (0..31):
    rx = chunk_x % 32
    rz = chunk_z % 32
    entry_idx = rx + rz * 32
    with open(mca_path, "rb") as f:
        f.seek(entry_idx * 4)
        header = f.read(4)
        offset = (header[0] << 16) | (header[1] << 8) | header[2]
        sector_count = header[3]
        if offset == 0:
            return None
        f.seek(offset * 4096)
        chunk_len = struct.unpack(">i", f.read(4))[0]
        comp_type = f.read(1)[0]
        comp_data = f.read(chunk_len - 1)
        if comp_type == 2:
            data = zlib.decompress(comp_data)
        elif comp_type == 1:
            data = gzip.decompress(comp_data)
        else:
            raise ValueError(f"Unknown compression type: {comp_type}")
        reader = NbtReader(data)
        return reader.parse()

def inspect_chunk(cx, cz):
    reg_x = cx >> 5
    reg_z = cz >> 5
    mca_path = os.path.join(REGION_DIR, f"r.{reg_x}.{reg_z}.mca")
    if not os.path.exists(mca_path):
        print(f"Region file {mca_path} not found")
        return None
    chunk_nbt = read_chunk_from_mca(mca_path, cx, cz)
    if not chunk_nbt:
        print(f"Chunk {cx}, {cz} not present in {mca_path}")
        return None
    return chunk_nbt

if __name__ == "__main__":
    read_level_dat()
    chunk_0_0 = inspect_chunk(0, 0)
    if chunk_0_0:
        print("\n=== CHUNK (0, 0) FOUND ===")
        print("Keys:", list(chunk_0_0.keys()))
        sections = chunk_0_0.get("sections", [])
        print("Number of sections:", len(sections))
        for sec in sections:
            y = sec.get("Y")
            block_states = sec.get("block_states", {})
            palette = [p if isinstance(p, str) else p.get("Name") for p in block_states.get("palette", [])]
            if palette and palette != ["minecraft:air"]:
                print(f"Section Y={y:2d}: {palette}")

