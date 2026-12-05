import os
import zipfile

path = r"rust/core/tests/fixtures/webui/webui-fixture.zip"
entries = {
    "revision": b"r42\n",
    "index.html": b"<html><head><title>t</title></head><body>hello</body></html>",
    "assets/app.js": b"console.log('hi');",
    "assets/empty.txt": b"",
    "unicod\u00e9/\u65e5\u672c\u8a9e.txt": "caf\u00e9 \U0001f600".encode("utf-8"),
}
os.makedirs(os.path.dirname(path), exist_ok=True)
with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
    for name, data in entries.items():
        info = zipfile.ZipInfo(name, date_time=(2020, 1, 1, 0, 0, 0))
        info.compress_type = zipfile.ZIP_DEFLATED
        z.writestr(info, data)
print(path, os.path.getsize(path))
with zipfile.ZipFile(path) as z:
    print(sorted(z.namelist()))
