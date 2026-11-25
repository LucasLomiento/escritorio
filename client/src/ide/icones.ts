// Ícones da árvore e das abas, no espírito do tema de ícones padrão do Zed ("Zed (Default)"): pasta fechada/aberta,
// {} para JSON, livro para Markdown, </> para HTML/XML, imagem, banco de dados para CSV/SQL, terminal para shell...
// Os desenhos são do Lucide (ISC), embutidos no app.
import arquivo from 'lucide-static/icons/file.svg?raw';
import arquivoCodigo from 'lucide-static/icons/file-code.svg?raw';
import arquivoTexto from 'lucide-static/icons/file-text.svg?raw';
import bancoDados from 'lucide-static/icons/database.svg?raw';
import chaves from 'lucide-static/icons/braces.svg?raw';
import codigoXml from 'lucide-static/icons/code-xml.svg?raw';
import cadeado from 'lucide-static/icons/lock.svg?raw';
import engrenagem from 'lucide-static/icons/settings.svg?raw';
import git from 'lucide-static/icons/git-branch.svg?raw';
import imagem from 'lucide-static/icons/image.svg?raw';
import livro from 'lucide-static/icons/book-open.svg?raw';
import pacote from 'lucide-static/icons/package.svg?raw';
import pasta from 'lucide-static/icons/folder.svg?raw';
import pastaAberta from 'lucide-static/icons/folder-open.svg?raw';
import terminal from 'lucide-static/icons/square-terminal.svg?raw';
import tipoFonte from 'lucide-static/icons/file-type.svg?raw';

/** Tira o comentário de licença e ajusta tamanho e traço ao da árvore do Zed. */
function limpar(svg: string): string {
  return svg
    .replace(/<!--[\s\S]*?-->\s*/, '')
    .replace(/width="24"/, 'width="16"')
    .replace(/height="24"/, 'height="16"')
    .replace(/stroke-width="2"/, 'stroke-width="1.6"')
    .replace(/\s+/g, ' ')
    .trim();
}

const I = {
  pasta: limpar(pasta),
  pastaAberta: limpar(pastaAberta),
  arquivo: limpar(arquivo),
  codigo: limpar(arquivoCodigo),
  texto: limpar(arquivoTexto),
  dados: limpar(bancoDados),
  json: limpar(chaves),
  xml: limpar(codigoXml),
  trava: limpar(cadeado),
  config: limpar(engrenagem),
  git: limpar(git),
  imagem: limpar(imagem),
  markdown: limpar(livro),
  pacote: limpar(pacote),
  shell: limpar(terminal),
  fonte: limpar(tipoFonte),
};

const POR_NOME: Record<string, string> = {
  'package.json': I.pacote,
  'package-lock.json': I.trava,
  'pnpm-lock.yaml': I.trava,
  'yarn.lock': I.trava,
  'bun.lockb': I.trava,
  'Cargo.lock': I.trava,
  'Cargo.toml': I.pacote,
  '.gitignore': I.git,
  '.gitattributes': I.git,
  '.gitmodules': I.git,
  Dockerfile: I.config,
  Makefile: I.shell,
};

const POR_EXT: Record<string, string> = {
  json: I.json, jsonc: I.json, json5: I.json,
  md: I.markdown, mdx: I.markdown, markdown: I.markdown,
  html: I.xml, htm: I.xml, xml: I.xml, svg: I.xml, vue: I.xml, svelte: I.xml, astro: I.xml,
  png: I.imagem, jpg: I.imagem, jpeg: I.imagem, gif: I.imagem, webp: I.imagem, ico: I.imagem, bmp: I.imagem, avif: I.imagem,
  csv: I.dados, tsv: I.dados, sql: I.dados, db: I.dados, sqlite: I.dados, parquet: I.dados,
  sh: I.shell, bash: I.shell, zsh: I.shell, fish: I.shell, ps1: I.shell,
  toml: I.config, yaml: I.config, yml: I.config, ini: I.config, conf: I.config, cfg: I.config, env: I.config, lua: I.codigo,
  lock: I.trava,
  ts: I.codigo, tsx: I.codigo, js: I.codigo, jsx: I.codigo, mjs: I.codigo, cjs: I.codigo, py: I.codigo, rs: I.codigo, go: I.codigo,
  rb: I.codigo, php: I.codigo, java: I.codigo, kt: I.codigo, c: I.codigo, h: I.codigo, cpp: I.codigo, hpp: I.codigo, cs: I.codigo,
  swift: I.codigo, zig: I.codigo, css: I.codigo, scss: I.codigo, sass: I.codigo, less: I.codigo, qml: I.codigo, gd: I.codigo,
  txt: I.texto, log: I.texto, rst: I.texto, pdf: I.texto,
  ttf: I.fonte, otf: I.fonte, woff: I.fonte, woff2: I.fonte,
};

export function iconeDoArquivo(nome: string): string {
  if (POR_NOME[nome]) return POR_NOME[nome];
  if (nome.startsWith('.env')) return I.config;
  const ext = nome.includes('.') ? nome.slice(nome.lastIndexOf('.') + 1).toLowerCase() : '';
  return POR_EXT[ext] ?? I.arquivo;
}

export function iconeDaPasta(aberta: boolean): string {
  return aberta ? I.pastaAberta : I.pasta;
}
