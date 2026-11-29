import os
import sys
import subprocess

# Let's inspect Rust generator output for chunks (-2, -2), (-2, -1), (-1, -2), (-1, -1)
# Build dump_chunk_0_0 if needed
cmd = ["cargo", "build", "--release", "--example", "dump_chunk_0_0", "-p", "bedrock-world"]
subprocess.run(cmd, check=True)

# Now let's write a test script in rust to print floor blocks at (-28..-16, -26..-14)
