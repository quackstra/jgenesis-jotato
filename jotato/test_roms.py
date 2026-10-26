"""Self-written tap test cartridges (no third-party content): each increments one work-RAM
byte once per frame, so bus-tap tests can peek and watch a known counter.

  python3 jotato/test_roms.py genesis-counter > g.bin   # byte at $FF0000
  python3 jotato/test_roms.py snes-counter > s.sfc      # byte at $7E0000
"""

import sys


def genesis_counter() -> bytes:
    """68000: unlock TMSS, wait for each VDP vblank edge, addq.b #1,($FF0000)."""
    init = bytes.fromhex(
        "103900A10001"          # move.b ($A10001).l,d0
        "0200000F"              # andi.b #$0F,d0
        "670A"                  # beq.s +10  (no TMSS)
        "23FC5345474100A14000"  # move.l #'SEGA',($A14000).l
        "33FC800400C00004"      # VDP reg0
        "33FC814400C00004"      # VDP reg1: mode 5, display on
    )
    loop = bytes.fromhex(
        "303900C00004" "08000003" "66F4"  # L:    move.w VDP status,d0; btst #3; bne L
        "303900C00004" "08000003" "67F4"  # L+12: wait for VB set
        "523900FF0000"                    # addq.b #1,($FF0000).l
        "60E0"                            # bra.s L
        "60FE"                            # spin (exceptions)
    )
    code = init + loop
    spin = 0x200 + len(code) - 2
    rom = bytearray(0x10000)
    rom[0:4] = (0x00FFFE00).to_bytes(4, "big")
    rom[4:8] = (0x200).to_bytes(4, "big")
    for v in range(2, 64):
        rom[v * 4 : v * 4 + 4] = spin.to_bytes(4, "big")
    rom[0x100:0x110] = b"SEGA MEGA DRIVE "
    rom[0x120:0x130] = b"JOTATO TAP TEST "
    rom[0x1A0:0x1A8] = bytes.fromhex("000000000000FFFF")
    rom[0x1A8:0x1B0] = bytes.fromhex("00FF000000FFFFFF")
    rom[0x1F0:0x1F3] = b"JUE"
    rom[0x200 : 0x200 + len(code)] = code
    return bytes(rom)


def snes_counter() -> bytes:
    """65816 LoROM: poll RDNMI ($4210 bit 7) and INC $0000 (= $7E0000) once per vblank."""
    code = bytes.fromhex(
        "78" "18FB"      # $8000 SEI; CLC; XCE (native, 8-bit A/X)
        "AD1042" "10FB"  # $8003 L: LDA $4210; BPL L
        "EE0000"         # $8008 INC $0000 (DB=0 -> WRAM $7E0000)
        "80F6"           # $800B BRA L
    )
    rom = bytearray(0x8000)
    rom[: len(code)] = code
    hdr = 0x7FC0
    rom[hdr : hdr + 21] = b"JOTATO TAP TEST".ljust(21)
    rom[hdr + 0x15] = 0x20
    rom[hdr + 0x16] = 0x00
    rom[hdr + 0x17] = 0x05
    rom[hdr + 0x18] = 0x00
    rom[hdr + 0x19] = 0x01
    rom[hdr + 0x1A] = 0x33
    for vec in range(0x7FE4, 0x8000, 2):
        rom[vec], rom[vec + 1] = 0x00, 0x80
    rom[hdr + 0x1C : hdr + 0x20] = bytes([0xFF, 0xFF, 0x00, 0x00])
    total = sum(rom) & 0xFFFF
    rom[hdr + 0x1C : hdr + 0x1E] = (total ^ 0xFFFF).to_bytes(2, "little")
    rom[hdr + 0x1E : hdr + 0x20] = total.to_bytes(2, "little")
    return bytes(rom)


if __name__ == "__main__":
    roms = {"genesis-counter": genesis_counter, "snes-counter": snes_counter}
    sys.stdout.buffer.write(roms[sys.argv[1]]())
