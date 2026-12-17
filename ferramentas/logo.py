#!/usr/bin/env python3
"""Gera o logo do Office (a tela do terminal com o prompt `>_`, sem pé, centralizada na altura; pixel art numa grade
de 16x16) em crates/app/assets/brand/.

Os arquivos, ampliados por vizinho mais próximo, com fundo transparente:
  - icon-512.png (32x): o ícone do programa no Linux (o atalho do instalador) e a imagem do README;
  - logo-mark.png (2x, 32 px) e logo-mark@4x.png (8x, 128 px): a marca da barra de cima e o ícone da bandeja;
  - escritorio.ico: o ícone do executável, da janela e do instalador no Windows, com cada tamanho desenhado célula a
    célula (16, 32, 48, 64, 128 e 256 nítidos; o 24 vai com a grade em 16 px e margem de 4).

Nada é baixado: só o Pillow (`pip install pillow`, ou o pacote python-pillow do sistema).
Uso: python3 ferramentas/logo.py
"""
from pathlib import Path

from PIL import Image

# '.' = transparente
GRADE = [
    "................",
    "................",
    "..FFFFFFFFFFFF..",
    ".FSSSSSSSSSSSSF.",
    ".FSSSSSSSSSSSSF.",
    ".FSSPSSSSSSSSSF.",
    ".FSSSPSSSSSSSSF.",
    ".FSSSSPSSSSSSSF.",
    ".FSSSPSSSSSSSSF.",
    ".FSSPSSWWWWSSSF.",
    ".FSSSSSSSSSSSSF.",
    ".FSSSSSSSSSSSSF.",
    ".FSSSSSSSSSSSSF.",
    "..FFFFFFFFFFFF..",
    "................",
    "................",
]

CORES = {
    "F": (0x56, 0x62, 0x85),  # a moldura
    "S": (0x0F, 0x14, 0x20),  # a tela
    "P": (0x5F, 0xD3, 0x8D),  # o >
    "W": (0xE6, 0xE9, 0xEF),  # o _
}

DESTINO = Path(__file__).resolve().parent.parent / "crates" / "app" / "assets" / "brand"


def desenhar(celula: int, lado: int | None = None) -> Image.Image:
    """A grade com cada célula num quadrado de `celula` pixels, centralizada numa imagem de `lado` (padrão: 16 células)."""
    lado = lado or 16 * celula
    margem = (lado - 16 * celula) // 2
    img = Image.new("RGBA", (lado, lado), (0, 0, 0, 0))
    px = img.load()
    for y, linha in enumerate(GRADE):
        assert len(linha) == 16, (y, linha)
        for x, c in enumerate(linha):
            if c == ".":
                continue
            r, g, b = CORES[c]
            for dy in range(celula):
                for dx in range(celula):
                    px[margem + x * celula + dx, margem + y * celula + dy] = (r, g, b, 255)
    return img


def main() -> None:
    assert len(GRADE) == 16
    DESTINO.mkdir(parents=True, exist_ok=True)
    desenhar(32).save(DESTINO / "icon-512.png")
    desenhar(2).save(DESTINO / "logo-mark.png")
    desenhar(8).save(DESTINO / "logo-mark@4x.png")
    tamanhos = [16, 24, 32, 48, 64, 128, 256]
    imagens = [desenhar(max(1, t // 16), t) for t in tamanhos]
    imagens[-1].save(DESTINO / "escritorio.ico", sizes=[(t, t) for t in tamanhos], append_images=imagens[:-1])
    print("ok:", DESTINO)


if __name__ == "__main__":
    main()
