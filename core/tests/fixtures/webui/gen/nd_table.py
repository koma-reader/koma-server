import unicodedata

zeros = []
for cp in range(0x110000):
    ch = chr(cp)
    if unicodedata.category(ch) == "Nd" and cp <= 0xFFFF:
        if unicodedata.digit(ch, None) == 0:
            zeros.append(cp)

# Verify each zero starts a run of 10 with digit values 0..9
for z in zeros:
    for i in range(10):
        assert unicodedata.digit(chr(z + i), None) == i, (hex(z), i)

print(len(zeros))
line = "    "
out = []
for z in zeros:
    token = f"0x{z:04X}, "
    if len(line) + len(token) > 96:
        out.append(line.rstrip())
        line = "    "
    line += token
out.append(line.rstrip())
print("\n".join(out))
