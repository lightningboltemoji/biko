"""Make an OCI image archive (from `container image save`) loadable by Docker
before 25, which needs a docker-save style manifest.json at its root. Newer
Docker reads either. Used by `make image`.

usage: python3 scripts/oci-to-docker.py <in.tar> <out.tar> <repo:tag> [arch]
"""

import io
import json
import sys
import tarfile

src, dst, tag = sys.argv[1:4]
arch = sys.argv[4] if len(sys.argv) > 4 else "amd64"


def blob_path(digest):
    algo, hexd = digest.split(":")
    return f"blobs/{algo}/{hexd}"


with tarfile.open(src) as t:
    # index.json -> (nested indexes) -> the manifest for linux/<arch>.
    node = json.load(t.extractfile("index.json"))
    while "manifests" in node:
        matches = [
            m for m in node["manifests"]
            if m.get("platform", {}).get("architecture", arch) == arch
            and m.get("platform", {}).get("os", "linux") == "linux"
        ]
        if not matches:
            sys.exit(f"{src}: no linux/{arch} image")
        node = json.load(t.extractfile(blob_path(matches[0]["digest"])))

    manifest = json.dumps([{
        "Config": blob_path(node["config"]["digest"]),
        "RepoTags": [tag],
        "Layers": [blob_path(layer["digest"]) for layer in node["layers"]],
    }]).encode()

    with tarfile.open(dst, "w") as out:
        for m in t.getmembers():
            if m.name.lstrip("./") != "manifest.json":
                out.addfile(m, t.extractfile(m) if m.isfile() else None)
        info = tarfile.TarInfo("manifest.json")
        info.size = len(manifest)
        info.mode = 0o644
        out.addfile(info, io.BytesIO(manifest))
