// Cores do terminal a partir do tema atual do Omarchy (o mesmo foot.ini do terminal do sistema), para o terminal
// interativo ficar igual ao foot. Sem Omarchy (ou sem o arquivo), devolve null e a página usa as cores dela.
import { readFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

const PASTA = join(homedir(), '.local/state/omarchy/current/theme');
const NOMES = ['black', 'red', 'green', 'yellow', 'blue', 'magenta', 'cyan', 'white'] as const;

const hex = (v: string | undefined): string | undefined => (v && /^[0-9a-fA-F]{6}$/.test(v.trim()) ? `#${v.trim().toLowerCase()}` : undefined);

function ler(nome: string): string {
  try {
    return readFileSync(join(PASTA, nome), 'utf8');
  } catch {
    return '';
  }
}

/** foot.ini: seções [colors-dark]/[colors-light]/[colors] com chave=valor (comentário com # no fim da linha). */
export function lerFoot(texto: string, modo: 'dark' | 'light'): Record<string, string> {
  const secoes: Record<string, Record<string, string>> = {};
  let atual = '';
  for (const bruta of texto.split('\n')) {
    const linha = bruta.replace(/\s+#.*$/, '').trim();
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

export type TemaTerminal = Record<string, string>;

export function temaDoTerminal(): TemaTerminal | null {
  const cores = ler('colors.toml');
  const modo = /^\s*mode\s*=\s*"light"/m.test(cores) ? 'light' : 'dark';
  const foot = lerFoot(ler('foot.ini'), modo);
  const fg = hex(foot.foreground);
  const bg = hex(foot.background);
  if (!fg || !bg) return null;
  const t: TemaTerminal = { foreground: fg, background: bg };
  const sel = hex(foot['selection-background']);
  const selFg = hex(foot['selection-foreground']);
  if (sel) t.selectionBackground = sel;
  if (selFg) t.selectionForeground = selFg;
  // foot: "cursor=<cor do texto sob o cursor> <cor do cursor>"
  const [sob, cur] = (foot.cursor ?? '').split(/\s+/).map(hex);
  t.cursor = cur ?? fg;
  if (sob) t.cursorAccent = sob;
  NOMES.forEach((nome, i) => {
    const r = hex(foot[`regular${i}`]);
    const b = hex(foot[`bright${i}`]);
    if (r) t[nome] = r;
    if (b) t[`bright${nome[0].toUpperCase()}${nome.slice(1)}`] = b;
  });
  return t;
}
