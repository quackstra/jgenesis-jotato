"""A self-written NES test cartridge (no third-party content): sets the backdrop to palette
colour $16 (red) and spins. Lets the e2e prove a core really booted by reading pixels."""

import sys


def nes_red_screen() -> bytes:
    org = 0xC000
    code = bytes([
        0x78, 0xD8,                    # SEI, CLD
        0xA2, 0x40, 0x8E, 0x17, 0x40,  # LDX #$40, STX $4017  (APU frame IRQ off)
        0xA2, 0xFF, 0x9A,              # LDX #$FF, TXS
        0x2C, 0x02, 0x20, 0x10, 0xFB,  # vblank 1: BIT $2002, BPL -5
        0x2C, 0x02, 0x20, 0x10, 0xFB,  # vblank 2
        0xA9, 0x3F, 0x8D, 0x06, 0x20,  # PPUADDR = $3F00
        0xA9, 0x00, 0x8D, 0x06, 0x20,
        0xA9, 0x16, 0x8D, 0x07, 0x20,  # backdrop = $16 red
        0xA9, 0x00, 0x8D, 0x06, 0x20, 0x8D, 0x06, 0x20,  # PPUADDR = 0
        0x8D, 0x05, 0x20, 0x8D, 0x05, 0x20,              # scroll 0,0
        0xA9, 0x0A, 0x8D, 0x01, 0x20,  # PPUMASK: show background
    ])
    here = org + len(code)
    code += bytes([0x4C, here & 0xFF, here >> 8])  # JMP here
    prg = bytearray(16384)
    prg[: len(code)] = code
    for vec in (0x3FFA, 0x3FFC, 0x3FFE):  # NMI, RESET, IRQ -> $C000
        prg[vec], prg[vec + 1] = org & 0xFF, org >> 8
    header = b"NES\x1a" + bytes([1, 1, 0, 0]) + bytes(8)
    return header + bytes(prg) + bytes(8192)


def genesis_red_screen() -> bytes:
    """68000: unlock TMSS, VDP mode 5, CRAM colour 0 = red, display on, spin."""
    code = bytes.fromhex(
        "103900A10001"          # move.b ($A10001).l,d0   ; hardware version
        "0200000F"              # andi.b #$0F,d0
        "670A"                  # beq.s +10               ; TMSS-less model: skip
        "23FC5345474100A14000"  # move.l #'SEGA',($A14000).l
        "33FC800400C00004"      # move.w #$8004,VDP ctrl  ; reg0
        "33FC810400C00004"      # move.w #$8104           ; reg1: mode 5, display off
        "33FC870000C00004"      # move.w #$8700           ; reg7: backdrop = CRAM 0
        "23FCC000000000C00004"  # move.l #$C0000000,ctrl  ; CRAM write @0
        "33FC000E00C00000"      # move.w #$000E,VDP data  ; red
        "33FC814400C00004"      # move.w #$8144           ; display on
        "60FE"                  # bra.s *
    )
    loop = 0x200 + len(code) - 2  # the bra.s
    rom = bytearray(0x10000)
    rom[0:4] = (0x00FFFE00).to_bytes(4, "big")  # initial SSP
    rom[4:8] = (0x200).to_bytes(4, "big")       # reset PC
    for v in range(2, 64):
        rom[v * 4 : v * 4 + 4] = loop.to_bytes(4, "big")  # every exception -> spin
    rom[0x100:0x110] = b"SEGA MEGA DRIVE "
    rom[0x120:0x130] = b"PADSHELL TEST   "
    rom[0x1A0:0x1A8] = bytes.fromhex("000000000000FFFF")
    rom[0x1A8:0x1B0] = bytes.fromhex("00FF000000FFFFFF")
    rom[0x1F0:0x1F3] = b"JUE"
    rom[0x200 : 0x200 + len(code)] = code
    return bytes(rom)


def snes_red_screen() -> bytes:
    """65816 LoROM: forced blank, CGRAM colour 0 = red (BGR555 $001F), screen on, spin."""
    code = bytes.fromhex(
        "78" "18FB"        # SEI; CLC; XCE (native mode, 8-bit A/X)
        "A98F8D0021"       # LDA #$8F; STA $2100  (forced blank)
        "9C2121"           # STZ $2121            (CGRAM address 0)
        "A91F8D2221"       # LDA #$1F; STA $2122  (low byte: red)
        "9C2221"           # STZ $2122            (high byte)
        "A90F8D0021"       # LDA #$0F; STA $2100  (screen on, full brightness)
        "80FE"             # BRA *
    )
    rom = bytearray(0x8000)
    rom[: len(code)] = code
    hdr = 0x7FC0
    rom[hdr : hdr + 21] = b"PADSHELL TEST".ljust(21)
    rom[hdr + 0x15] = 0x20  # LoROM, slow
    rom[hdr + 0x16] = 0x00  # ROM only
    rom[hdr + 0x17] = 0x05  # 32 KiB
    rom[hdr + 0x18] = 0x00  # no SRAM
    rom[hdr + 0x19] = 0x01  # North America
    rom[hdr + 0x1A] = 0x33
    for vec in range(0x7FE4, 0x8000, 2):  # every vector -> $8000
        rom[vec], rom[vec + 1] = 0x00, 0x80
    rom[hdr + 0x1C : hdr + 0x20] = bytes([0xFF, 0xFF, 0x00, 0x00])  # checksum placeholder
    total = sum(rom) & 0xFFFF
    rom[hdr + 0x1C : hdr + 0x1E] = (total ^ 0xFFFF).to_bytes(2, "little")
    rom[hdr + 0x1E : hdr + 0x20] = total.to_bytes(2, "little")
    return bytes(rom)


if __name__ == "__main__":
    which = sys.argv[1] if len(sys.argv) > 1 else "nes"
    sys.stdout.buffer.write({"nes": nes_red_screen, "genesis": genesis_red_screen, "snes": snes_red_screen}[which]())
