"""Self-written input-reading test cartridges (no third-party content).

Each cart polls player-1's pad once per frame, keeps a 16-bit "player X" in work RAM
(+1 while Right is held, -1 while Left is held), stores the decoded buttons byte next to
it, and paints the backdrop blue while the main face button is held (red otherwise).
RAM layout (see jotato/senses/*.json):
  genesis  $FF0000 u16be player_x, $FF0002 u8 buttons (SACBRLDU, active high)
  snes     $7E0000 u16le player_x, $7E0002 u8 buttons ($4219: B Y Sel Start U D L R)

Usage: python3 test_carts.py genesis|snes > cart.bin
"""

import sys


def _link(items: list) -> bytes:
    """items: bytes, ("label", name) or ("b8", opcode_byte, name) short branches,
    ("b16", opcode_word, name) 68k word branches, ("abs16", opcode_byte, name) 65816 JMP."""
    labels, pc = {}, 0
    for it in items:
        if isinstance(it, bytes):
            pc += len(it)
        elif it[0] == "label":
            labels[it[1]] = pc
        else:
            pc += {"b8": 2, "b16": 4, "abs16": 3}[it[0]]
    out, pc = bytearray(), 0
    for it in items:
        if isinstance(it, bytes):
            out += it
            pc += len(it)
        elif it[0] == "b8":
            d = labels[it[2]] - (pc + 2)
            assert -128 <= d <= 127 and d != 0, d
            out += bytes([it[1], d & 0xFF])
            pc += 2
        elif it[0] == "b16":
            d = labels[it[2]] - (pc + 2)
            out += it[1].to_bytes(2, "big") + (d & 0xFFFF).to_bytes(2, "big")
            pc += 4
        elif it[0] == "abs16":
            out += bytes([it[1]]) + (_link.base + labels[it[2]]).to_bytes(2, "little")
            pc += 3
    return bytes(out)


_link.base = 0
H = bytes.fromhex


def genesis_input_cart() -> bytes:
    code = _link([
        H("103900A10001"), H("0200000F"), H("670A"),  # TMSS check (as make_test_rom.py)
        H("23FC5345474100A14000"),
        H("33FC800400C00004"),          # reg0
        H("33FC814400C00004"),          # reg1: mode 5, display on
        H("33FC870000C00004"),          # reg7: backdrop = CRAM 0
        H("13FC004000A10009"),          # move.b #$40,($A10009) ; port 1 TH = output
        H("427900FF0000"),              # clr.w ($FF0000)       ; player_x = 0
        ("label", "loop"),
        ("label", "vb_off"),
        H("303900C00004"), H("08000003"), ("b8", 0x66, "vb_off"),  # wait VB=0
        ("label", "vb_on"),
        H("303900C00004"), H("08000003"), ("b8", 0x67, "vb_on"),   # wait VB=1
        H("13FC004000A10003"), H("4E714E71"),  # TH=1
        H("123900A10003"),              # move.b ($A10003),d1 ; ?1CBRLDU
        H("13FC000000A10003"), H("4E714E71"),  # TH=0
        H("143900A10003"),              # move.b ($A10003),d2 ; ?0SA00DU
        H("0201003F"), H("02020030"),   # andi.b #$3F,d1 ; andi.b #$30,d2
        H("E50A"), H("8202"), H("4601"),  # lsl.b #2,d2 ; or.b d2,d1 ; not.b d1
        H("13C100FF0002"),              # move.b d1,($FF0002) ; buttons SACBRLDU
        H("08010003"), ("b8", 0x67, "no_r"),  # btst #3 (Right)
        H("527900FF0000"),              # addq.w #1,($FF0000)
        ("label", "no_r"),
        H("08010002"), ("b8", 0x67, "no_l"),  # btst #2 (Left)
        H("537900FF0000"),              # subq.w #1,($FF0000)
        ("label", "no_l"),
        H("23FCC000000000C00004"),      # CRAM write @0
        H("08010006"), ("b8", 0x67, "no_a"),  # btst #6 (A)
        H("33FC0E0000C00000"),          # blue
        ("b8", 0x60, "done"),
        ("label", "no_a"),
        H("33FC000E00C00000"),          # red
        ("label", "done"),
        ("b16", 0x6000, "loop"),
    ])
    rom = bytearray(0x10000)
    spin = 0x200 + len(code)
    rom[0:4] = (0x00FFFE00).to_bytes(4, "big")
    rom[4:8] = (0x200).to_bytes(4, "big")
    for v in range(2, 64):
        rom[v * 4 : v * 4 + 4] = spin.to_bytes(4, "big")
    rom[0x100:0x110] = b"SEGA MEGA DRIVE "
    rom[0x120:0x130] = b"JOTATO INPUT    "
    rom[0x190:0x191] = b"J"
    rom[0x1A0:0x1A8] = H("000000000000FFFF")
    rom[0x1A8:0x1B0] = H("00FF000000FFFFFF")
    rom[0x1F0:0x1F3] = b"JUE"
    rom[0x200 : 0x200 + len(code)] = code
    rom[spin : spin + 2] = H("60FE")  # exceptions -> bra.s *
    return bytes(rom)


def snes_input_cart() -> bytes:
    _link.base = 0x8000
    code = _link([
        H("78"), H("18FB"),            # SEI; CLC; XCE (native, 8-bit A/X)
        H("A98F8D0021"),               # forced blank
        H("A9018D0042"),               # $4200 = $01: auto-joypad on, no NMI
        H("9C0000"), H("9C0100"),      # player_x = 0
        H("9C2121"), H("A91F8D2221"), H("9C2221"),  # backdrop red
        H("A90F8D0021"),               # screen on
        ("label", "loop"),
        ("label", "vb_off"), H("AD1242"), ("b8", 0x30, "vb_off"),  # wait !vblank
        ("label", "vb_on"), H("AD1242"), ("b8", 0x10, "vb_on"),    # wait vblank
        ("label", "busy"), H("AD1242"), H("2901"), ("b8", 0xD0, "busy"),  # auto-read done
        H("AD1942"), H("8D0200"),      # buttons = $4219
        H("4A"), ("b8", 0x90, "no_r"),  # LSR -> C = Right
        H("C220"), H("EE0000"), H("E220"),  # REP #$20; INC $0000; SEP #$20
        ("label", "no_r"),
        H("AD0200"), H("2902"), ("b8", 0xF0, "no_l"),  # Left
        H("C220"), H("CE0000"), H("E220"),  # DEC $0000
        ("label", "no_l"),
        H("9C2121"),
        H("AD0200"), ("b8", 0x30, "is_b"),  # bit7 = B
        H("A91F8D2221"), H("9C2221"), ("b8", 0x80, "done"),  # red $001F
        ("label", "is_b"),
        H("9C2221"), H("A97C8D2221"),  # blue $7C00
        ("label", "done"),
        ("abs16", 0x4C, "loop"),
    ])
    _link.base = 0
    rom = bytearray(0x8000)
    rom[: len(code)] = code
    hdr = 0x7FC0
    rom[hdr : hdr + 21] = b"JOTATO INPUT".ljust(21)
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


CARTS = {"genesis": genesis_input_cart, "snes": snes_input_cart}

if __name__ == "__main__":
    which = sys.argv[1] if len(sys.argv) > 1 else "genesis"
    sys.stdout.buffer.write(CARTS[which]())
