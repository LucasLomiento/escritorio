// Cores do terminal interativo a partir do terminal que a pessoa usa, para ele ter as mesmas cores (o texto do Claude
// Code usa a paleta ANSI do terminal). Ordem: o tema atual do Omarchy (o foot.ini dele); senão o terminal pedido em
// ESCRITORIO_TERMINAL_TEMA ou o de $TERMINAL; senão o primeiro com configuração: ghostty, kitty, alacritty, foot,
// konsole. Nada encontrado: null, e a página usa as cores dela.
import { readFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { basename, isAbsolute, join } from 'node:path';

const NOMES = ['black', 'red', 'green', 'yellow', 'blue', 'magenta', 'cyan', 'white'] as const;
export const TERMINAIS = ['ghostty', 'kitty', 'alacritty', 'foot', 'konsole'] as const;
type Terminal = (typeof TERMINAIS)[number];

export type TemaTerminal = Record<string, string>;

/** Cor em qualquer das formas dos arquivos (#rrggbb, rrggbb, 0xrrggbb, "r,g,b"), como #rrggbb. */
export function cor(v: string | undefined): string | undefined {
  if (!v) return undefined;
  const s = v.trim().replace(/^["']|["']$/g, '');
  const h = /^(?:#|0x)?([0-9a-fA-F]{6})$/.exec(s);
  if (h) return `#${h[1].toLowerCase()}`;
  const rgb = /^(\d{1,3}),\s*(\d{1,3}),\s*(\d{1,3})$/.exec(s);
  if (rgb) return `#${[rgb[1], rgb[2], rgb[3]].map((n) => Math.min(255, Number(n)).toString(16).padStart(2, '0')).join('')}`;
  return undefined;
}

function ler(caminho: string): string {
  try {
    return readFileSync(caminho, 'utf8');
  } catch {
    return '';
  }
}

/** foot: comentário também no fim da linha (as cores dele não têm #). */
const semComentario = (l: string) => l.replace(/\s+#.*$/, '').trim();
/** kitty, ghostty, alacritty: só a linha inteira é comentário (as cores começam com #). */
const semLinhaDeComentario = (l: string) => (l.trim().startsWith('#') ? '' : l.trim());

/** Monta o tema do xterm a partir de fundo, texto, cursor, seleção e as 16 cores (índice 0-15). */
function montar(p: { fg?: string; bg?: string; cursor?: string; cursorTexto?: string; sel?: string; selTexto?: string; ansi: (string | undefined)[] }): TemaTerminal | null {
  if (!p.fg || !p.bg) return null;
  const t: TemaTerminal = { foreground: p.fg, background: p.bg, cursor: p.cursor ?? p.fg };
  if (p.cursorTexto) t.cursorAccent = p.cursorTexto;
  if (p.sel) t.selectionBackground = p.sel;
  if (p.selTexto) t.selectionForeground = p.selTexto;
  NOMES.forEach((nome, i) => {
    if (p.ansi[i]) t[nome] = p.ansi[i]!;
    if (p.ansi[i + 8]) t[`bright${nome[0].toUpperCase()}${nome.slice(1)}`] = p.ansi[i + 8]!;
  });
  return t;
}

// ---------------------------------------------------------------- foot (e o tema do Omarchy, que é um foot.ini)

/** foot.ini: seções [colors-dark]/[colors-light]/[colors] com chave=valor (comentário com # no fim da linha). */
export function lerFoot(texto: string, modo: 'dark' | 'light'): Record<string, string> {
  const secoes: Record<string, Record<string, string>> = {};
  let atual = '';
  for (const bruta of texto.split('\n')) {
    const linha = semComentario(bruta);
    if (!linha || linha.startsWith('#')) continue;
    const s = /^\[(.+)\]$/.exec(linha);
    if (s) {
      atual = s[1];
      secoes[atual] ??= {};
      continue;
    }
    const kv = /^([\w-]+)\s*=\s*(.+)$/.exec(linha);
    if (kv && atual) secoes[atual][kv[1]] = kv[2].trim();
  }
  return { ...secoes.colors, ...secoes[modo === 'light' ? 'colors-light' : 'colors-dark'] };
}

function temaFoot(texto: string, modo: 'dark' | 'light'): TemaTerminal | null {
  const f = lerFoot(texto, modo);
  // foot: "cursor=<cor do texto sob o cursor> <cor do cursor>"
  const [sob, cur] = (f.cursor ?? '').split(/\s+/).map(cor);
  return montar({
    fg: cor(f.foreground),
    bg: cor(f.background),
    cursor: cur,
    cursorTexto: sob,
    sel: cor(f['selection-background']),
    selTexto: cor(f['selection-foreground']),
    ansi: [...Array(8)].map((_, i) => cor(f[`regular${i}`])).concat([...Array(8)].map((_, i) => cor(f[`bright${i}`]))),
  });
}

/** Junta os `include=` do foot (um nível) ao texto. */
function comIncludes(texto: string, pasta: string, casa: string, chave: RegExp): string {
  const extras: string[] = [];
  for (const l of texto.split('\n')) {
    const m = chave.exec(semLinhaDeComentario(l));
    if (!m) continue;
    let alvo = m[1].trim().replace(/^["']|["']$/g, '');
    if (alvo.startsWith('~/')) alvo = join(casa, alvo.slice(2));
    if (!isAbsolute(alvo)) alvo = join(pasta, alvo);
    extras.push(ler(alvo));
  }
  // os arquivos incluídos primeiro: o que vem no principal vale por cima
  return [...extras, texto].join('\n');
}

// ---------------------------------------------------------------- kitty

function temaKitty(casa: string): TemaTerminal | null {
  const pasta = join(casa, '.config/kitty');
  const texto = comIncludes(ler(join(pasta, 'kitty.conf')), pasta, casa, /^(?:include|globinclude)\s+(.+)$/);
  const v: Record<string, string> = {};
  for (const l of texto.split('\n')) {
    const m = /^(\w+)\s+(\S+)/.exec(semLinhaDeComentario(l));
    if (m) v[m[1]] = m[2];
  }
  return montar({
    fg: cor(v.foreground),
    bg: cor(v.background),
    cursor: cor(v.cursor),
    cursorTexto: cor(v.cursor_text_color),
    sel: cor(v.selection_background),
    selTexto: cor(v.selection_foreground),
    ansi: [...Array(16)].map((_, i) => cor(v[`color${i}`])),
  });
}

// ---------------------------------------------------------------- alacritty (TOML: só o que as cores precisam)

function temaAlacritty(casa: string): TemaTerminal | null {
  const pasta = join(casa, '.config/alacritty');
  const principal = ler(join(pasta, 'alacritty.toml'));
  // import = ["~/.config/alacritty/themes/x.toml"] (no topo ou em [general])
  const imports = [...principal.matchAll(/^\s*import\s*=\s*\[([^\]]*)\]/gm)].flatMap((m) => [...m[1].matchAll(/["']([^"']+)["']/g)].map((x) => x[1]));
  const textos = imports.map((a) => ler(a.startsWith('~/') ? join(casa, a.slice(2)) : isAbsolute(a) ? a : join(pasta, a)));
  const v: Record<string, string> = {};
  for (const texto of [...textos, principal]) {
    let secao = '';
    for (const l of texto.split('\n')) {
      const linha = semLinhaDeComentario(l);
      const s = /^\[([\w.]+)\]$/.exec(linha);
      if (s) {
        secao = s[1];
        continue;
      }
      const kv = /^(\w+)\s*=\s*["']?([#\w]+)["']?/.exec(linha);
      if (kv && secao.startsWith('colors')) v[`${secao}.${kv[1]}`] = kv[2];
    }
  }
  const nomes = ['black', 'red', 'green', 'yellow', 'blue', 'magenta', 'cyan', 'white'];
  return montar({
    fg: cor(v['colors.primary.foreground']),
    bg: cor(v['colors.primary.background']),
    cursor: cor(v['colors.cursor.cursor']),
    cursorTexto: cor(v['colors.cursor.text']),
    sel: cor(v['colors.selection.background']),
    selTexto: cor(v['colors.selection.text']),
    ansi: nomes.map((n) => cor(v[`colors.normal.${n}`])).concat(nomes.map((n) => cor(v[`colors.bright.${n}`]))),
  });
}

// ---------------------------------------------------------------- ghostty

function lerGhostty(texto: string, v: Record<string, string>, paleta: (string | undefined)[]): void {
  for (const l of texto.split('\n')) {
    const m = /^([\w-]+)\s*=\s*(.+)$/.exec(semLinhaDeComentario(l));
    if (!m) continue;
    const [, k, val] = m;
    if (k === 'palette') {
      const p = /^(\d{1,2})\s*=\s*(.+)$/.exec(val);
      if (p && Number(p[1]) < 16) paleta[Number(p[1])] = cor(p[2]);
    } else v[k] = val.trim();
  }
}

function temaGhostty(casa: string): TemaTerminal | null {
  const config = ler(join(casa, '.config/ghostty/config'));
  if (!config) return null;
  const v: Record<string, string> = {};
  const paleta: (string | undefined)[] = [];
  // o tema por nome (theme = X) vem primeiro; as linhas do config valem por cima
  const tema = /^\s*theme\s*=\s*(.+)$/m.exec(config)?.[1]?.trim().replace(/^["']|["']$/g, '');
  if (tema) {
    const nome = tema.split(',')[0].replace(/^(dark|light):/, '').trim();
    const arquivo = [join(casa, '.config/ghostty/themes', nome), join('/usr/share/ghostty/themes', nome)].map(ler).find(Boolean) ?? '';
    lerGhostty(arquivo, v, paleta);
  }
  lerGhostty(config, v, paleta);
  return montar({
    fg: cor(v.foreground),
    bg: cor(v.background),
    cursor: cor(v['cursor-color']),
    cursorTexto: cor(v['cursor-text']),
    sel: cor(v['selection-background']),
    selTexto: cor(v['selection-foreground']),
    ansi: paleta,
  });
}

// ---------------------------------------------------------------- konsole (KDE)

/** Arquivo INI simples: {seção: {chave: valor}}. */
function ini(texto: string): Record<string, Record<string, string>> {
  const out: Record<string, Record<string, string>> = {};
  let s = '';
  for (const l of texto.split('\n')) {
    const linha = l.trim();
    const h = /^\[(.+)\]$/.exec(linha);
    if (h) {
      s = h[1];
      out[s] ??= {};
      continue;
    }
    const kv = /^([^=]+)=(.*)$/.exec(linha);
    if (kv && s) out[s][kv[1].trim()] = kv[2].trim();
  }
  return out;
}

function temaKonsole(casa: string): TemaTerminal | null {
  const rc = ini(ler(join(casa, '.config/konsolerc')));
  const perfil = rc['Desktop Entry']?.DefaultProfile;
  const esquema = perfil ? ini(ler(join(casa, '.local/share/konsole', perfil))).Appearance?.ColorScheme : undefined;
  const nome = esquema || 'Breeze';
  const texto = [join(casa, '.local/share/konsole', `${nome}.colorscheme`), join('/usr/share/konsole', `${nome}.colorscheme`)].map(ler).find(Boolean);
  if (!texto) return null;
  const c = ini(texto);
  const de = (secao: string) => cor(c[secao]?.Color);
  return montar({
    fg: de('Foreground'),
    bg: de('Background'),
    ansi: [...Array(8)].map((_, i) => de(`Color${i}`)).concat([...Array(8)].map((_, i) => de(`Color${i}Intense`))),
  });
}

// ---------------------------------------------------------------- escolha

function doTerminal(t: Terminal, casa: string): TemaTerminal | null {
  if (t === 'ghostty') return temaGhostty(casa);
  if (t === 'kitty') return temaKitty(casa);
  if (t === 'alacritty') return temaAlacritty(casa);
  if (t === 'konsole') return temaKonsole(casa);
  const pasta = join(casa, '.config/foot');
  return temaFoot(comIncludes(ler(join(pasta, 'foot.ini')), pasta, casa, /^include\s*=\s*(.+)$/), 'dark');
}

export function temaDoTerminal(casa: string = homedir(), env: NodeJS.ProcessEnv = process.env): TemaTerminal | null {
  const omarchy = join(casa, '.local/state/omarchy/current/theme');
  const pedido = env.ESCRITORIO_TERMINAL_TEMA?.trim().toLowerCase();
  if (!pedido || pedido === 'omarchy') {
    const modo = /^\s*mode\s*=\s*"light"/m.test(ler(join(omarchy, 'colors.toml'))) ? 'light' : 'dark';
    const t = temaFoot(ler(join(omarchy, 'foot.ini')), modo);
    if (t) return t;
  }
  const preferido = (TERMINAIS as readonly string[]).includes(pedido ?? '') ? (pedido as Terminal) : (TERMINAIS as readonly string[]).find((t) => basename(env.TERMINAL ?? '').startsWith(t)) as Terminal | undefined;
  for (const t of preferido ? [preferido, ...TERMINAIS.filter((x) => x !== preferido)] : TERMINAIS) {
    const tema = doTerminal(t, casa);
    if (tema) return tema;
  }
  return null;
}
