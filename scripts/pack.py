"""Writes manifest.json and CHECKSUMS into an app folder and zips it as the
package named <id>-<version>-<target>-<tier>.gzl beside it.

Adapted from Overeaten (https://github.com/gizlet/overeaten) and Models Viewer
(https://github.com/gizlet/models-viewer), MIT License.
"""

import hashlib
import json
from pathlib import Path
import shutil
import sys
import tomllib
import zipfile


app = Path(sys.argv[1])
target = sys.argv[2]
spec = tomllib.loads(Path("gizlet.toml").read_text(encoding="utf-8"))
packages = [p for p in spec["packages"] if p["target"] == target]
if len(packages) != 1:
    sys.exit(f"gizlet.toml declares no single package for {target}")
(package,) = packages
if not (app / package["entry"]).is_file():
    sys.exit(f"{package['entry']} is not in {app}")

manifest = {"schema": 1}
for key in ("id", "name", "names", "version", "category", "description", "descriptions", "runtime", "color"):
    if key in spec:
        manifest[key] = spec[key]
for key in ("target", "tier", "entry"):
    manifest[key] = package[key]
manifest["icon"] = "icon.png"
shutil.copyfile(spec["icon"], app / manifest["icon"])
(app / "manifest.json").write_text(
    json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n"
)

output = app.parent / "{id}-{version}-{target}-{tier}.gzl".format(**manifest)
checksum_path = app / "CHECKSUMS"
paths = sorted(path for path in app.rglob("*") if path.is_file() and path != checksum_path)
checksums = []
for path in paths:
    with path.open("rb") as source:
        digest = hashlib.file_digest(source, "sha256").hexdigest()
    checksums.append(f"{digest}  {path.relative_to(app).as_posix()}\n")
checksum_path.write_text("".join(checksums), encoding="utf-8", newline="\n")
with zipfile.ZipFile(output, "w", zipfile.ZIP_DEFLATED, allowZip64=False) as archive:
    for path in [*paths, checksum_path]:
        info = zipfile.ZipInfo.from_file(path, path.relative_to(app).as_posix())
        info.compress_type = zipfile.ZIP_DEFLATED
        with path.open("rb") as source:
            archive.writestr(info, source.read())
print(output)
