# Créditos e licenças de terceiros

O Office é licenciado sob a MIT (ver `LICENSE`). Ele inclui ou deriva de:

- **[Habblaud](https://github.com/marmottajr/habblaud)**, de Márcio Junior (MIT): o projeto original em TypeScript +
  Electron. A ideia, o desenho do escritório, os bonecos e a mobília em pixel art (aqui redesenhados por código, no
  crate `arte`), a marca e os plugins do Claude Code (`plugins/`) vêm dele.
- **IBM Plex Sans** (IBM Corp., SIL Open Font License 1.1): `crates/app/assets/fonts/LICENSE-IBMPlexSans`.
- **Lilex** (The Lilex Project Authors, SIL Open Font License 1.1): `crates/app/assets/fonts/LICENSE-Lilex`.
- **Noto Sans Symbols e Noto Sans Symbols 2** (The Noto Project Authors, SIL Open Font License 1.1):
  `crates/app/assets/fonts/LICENSE-Noto`.
- **Material Icon Theme** (Material Extensions, MIT): os ícones coloridos de arquivos e pastas da IDE (o estilo VS Code),
  um subconjunto copiado de [vscode-material-icon-theme](https://github.com/material-extensions/vscode-material-icon-theme)
  (commit `05e72024`) para `crates/app/assets/icones-arquivos` (licença em `LICENSE` lá). As pastas abertas, a pasta e o
  arquivo genéricos foram montados com os mesmos traços e cores do gerador do tema.
- **GPUI** (Zed Industries, Apache-2.0) e **gpui-component** (Longbridge, Apache-2.0), com os ícones **Lucide** (ISC), que
  também são os ícones de arquivos de uma cor só (o estilo Zed). Um tema de ícones do Zed escolhido pela pessoa é lido
  da instalação dela, não vem com o app.
- **alacritty_terminal** (Apache-2.0) e as demais dependências do Rust listadas no `Cargo.lock`, cada uma com a sua
  licença.

O Office não é afiliado à Anthropic. "Claude" e "Claude Code" são marcas da Anthropic.
