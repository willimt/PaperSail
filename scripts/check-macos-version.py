"""Check the deployment targets of both binaries in a single-architecture macOS bundle."""

import argparse
import plistlib
import re
import struct
from pathlib import Path


CPU_TYPES = {"x64": 0x01000007, "arm64": 0x0100000C}
MH_MAGIC_64 = 0xFEEDFACF
LC_VERSION_MIN_MACOSX = 0x24
LC_BUILD_VERSION = 0x32
PLATFORM_MACOS = 1
SYSTEM_VERSION = re.compile(r"([0-9]+)\.([0-9]+)(?:\.([0-9]+))?")


def deployment_target(path, arch):
    # mach-o/loader.h: both targets use little-endian mach_header_64.
    with path.open("rb") as binary:
        magic, cpu, _, _, count, size, _, _ = struct.unpack("<8I", binary.read(32))
        if magic != MH_MAGIC_64 or cpu != CPU_TYPES[arch]:
            raise ValueError(f"{path}: expected a single {arch} Mach-O binary")
        if size > path.stat().st_size - 32:
            raise ValueError(f"{path}: truncated Mach-O load commands")
        commands = binary.read(size)
    offset = 0
    targets = []
    for _ in range(count):
        cmd, length = struct.unpack_from("<II", commands, offset)
        if length < 8 or length % 8 or offset + length > len(commands):
            raise ValueError(f"{path}: invalid Mach-O load command")
        if cmd == LC_VERSION_MIN_MACOSX:
            version, _sdk = struct.unpack("<II", commands[offset + 8:offset + length])
            targets.append(version)
        elif cmd == LC_BUILD_VERSION:
            if length < 24:
                raise ValueError(f"{path}: truncated LC_BUILD_VERSION")
            platform, minos, _sdk, tools = struct.unpack_from("<4I", commands, offset + 8)
            if length != 24 + tools * 8:
                raise ValueError(f"{path}: invalid LC_BUILD_VERSION size")
            if platform != PLATFORM_MACOS:
                raise ValueError(f"{path}: expected a macOS deployment target")
            targets.append(minos)
        offset += length
    if offset != size or not targets or not all(targets):
        raise ValueError(f"{path}: missing or invalid macOS deployment target")
    # Version fields pack the major, minor and patch numbers into 16, 8 and 8 bits.
    version = max(targets)
    return version >> 16, (version >> 8) & 255, version & 255


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("arch", choices=CPU_TYPES)
    parser.add_argument("app", type=Path)
    args = parser.parse_args()
    contents = args.app / "Contents"
    info = plistlib.loads((contents / "Info.plist").read_bytes())
    minimum = info.get("LSMinimumSystemVersion")
    parts = SYSTEM_VERSION.fullmatch(minimum) if isinstance(minimum, str) else None
    if not parts:
        parser.error("Missing or invalid LSMinimumSystemVersion in Info.plist")
    declared = tuple(map(int, parts.groups("0")))
    for path in (contents / "MacOS/papersail", contents / "Frameworks/libpdfium.dylib"):
        try:
            target = deployment_target(path, args.arch)
        except (OSError, ValueError, struct.error) as error:
            parser.error(f"Cannot check {path.name}: {error}")
        actual = ".".join(map(str, target))
        print(f"{args.arch} {path.name}: macOS {actual}, LSMinimumSystemVersion {minimum}")
        if target > declared:
            parser.error(f"{path.name} requires macOS {actual}, above the declared {minimum}")


if __name__ == "__main__":
    main()
