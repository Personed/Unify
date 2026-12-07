#!/usr/bin/env python3
"""Prepare a makepkg source bundle pinned to one Unify Git commit."""

import argparse
import hashlib
import re
import subprocess
import tempfile
import tomllib
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]


def prepare(repo: Path, ref: str, output: Path) -> None:
    def git(*args: str) -> str:
        return subprocess.check_output(["git", "-C", str(repo), *args], text=True)

    commit = git("rev-parse", "--verify", "--end-of-options", f"{ref}^{{commit}}").strip()
    manifest = tomllib.loads(git("show", f"{commit}:Cargo.toml"))
    version = manifest["workspace"]["package"]["version"]
    if not isinstance(version, str) or not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise ValueError(f"Versão do workspace sem mapeamento para pkgver: {version}")
    template = git("show", f"{commit}:packaging/arch/PKGBUILD.in")
    if output.exists():
        raise FileExistsError(f"O destino já existe: {output}")

    with tempfile.TemporaryDirectory(dir=output.parent, prefix=".unify-arch-") as work:
        bundle = Path(work)
        archive = bundle / f"unify-{commit}.tar.gz"
        with archive.open("wb") as source:
            subprocess.run(
                [
                    "git", "-C", str(repo), "archive", "--format=tar.gz",
                    f"--prefix=unify-{commit}/", commit,
                ],
                stdout=source,
                check=True,
            )
        with archive.open("rb") as source:
            digest = hashlib.file_digest(source, "sha256").hexdigest()
        recipe = (
            template.replace("@VERSION@", version)
            .replace("@COMMIT@", commit)
            .replace("@SHA256@", digest)
        )
        (bundle / "PKGBUILD").write_text(recipe, encoding="utf-8")
        bundle.rename(output)
    print(f"Unify {version} · {commit} · SHA-256 {digest}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ref", help="revisão Git que será empacotada")
    parser.add_argument("output", type=Path, help="caminho novo para o PKGBUILD e as fontes")
    args = parser.parse_args()
    try:
        prepare(ROOT, args.ref, args.output)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
