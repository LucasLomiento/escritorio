# Marca antiga (Escritório) — backup

Os arquivos do logo de antes do Bullpen (o retrato em pixel art), guardados para voltar se for preciso. O app não usa
nada desta pasta.

- `escritorio.ico`, `icon-512.png`, `logo-mark.png`, `logo-mark@4x.png`: iguais aos de `crates/app/assets/brand/` na
  versão 0.1.21.
- A tag git `escritorio-antes-bullpen` marca o último commit com o nome Escritório e o logo antigo (textos, instalador,
  README e personagens como eram).

Para voltar só o logo: copie estes quatro arquivos por cima dos de `crates/app/assets/brand/` e gere o instalador de
novo. Para voltar o nome também: compare com a tag (`git diff escritorio-antes-bullpen -- crates pacote README.md`) ou
reverta o merge da identidade (`git log --merges --grep "Junta identidade:"`).
