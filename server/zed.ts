// O visual do Zed desta máquina, para a IDE do centro ficar igual a ele: o tema escolhido em ~/.config/zed/settings.json
// (com os theme_overrides), procurado nos temas de ~/.config/zed/themes, e as fontes e a altura de linha. Lido a cada
// pedido (o omazed regera o tema quando o Omarchy troca de tema). Sem Zed ou com tema embutido (não está em arquivo),
// devolve tema null e a página fica com as cores dela.
import { readdirSync, readFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

const PASTA = join(homedir(), '.config/zed');

/** JSON com comentários (// e /* *\/) e vírgula sobrando, como o settings.json do Zed. */
export function lerJsonc(texto: string): unknown {
  let out = '';
  let i = 0;
  let str = false;
  while (i < texto.length) {
    const c = texto[i];
    if (str) {
      out += c;
      if (c === '\\') {
        out += texto[i + 1] ?? '';
        i += 2;
        continue;
      }
      if (c === '"') str = false;
      i++;
      continue;
    }
    if (c === '"') {
      str = true;
      out += c;
      i++;
    } else if (c === '/' && texto[i + 1] === '/') {
      while (i < texto.length && texto[i] !== '\n') i++;
    } else if (c === '/' && texto[i + 1] === '*') {
      i += 2;
      while (i < texto.length && !(texto[i] === '*' && texto[i + 1] === '/')) i++;
      i += 2;
    } else {
      out += c;
      i++;
    }
  }
  return JSON.parse(out.replace(/,(\s*[}\]])/g, '$1'));
}

/** Fontes embutidas do Zed com o nome do pacote equivalente que a página carrega. */
const FONTES: Record<string, string> = {
  '.ZedMono': 'Lilex',
  'Zed Mono': 'Lilex',
  Lilex: 'Lilex',
  '.ZedSans': 'IBM Plex Sans',
  'Zed Sans': 'IBM Plex Sans',
  'Zed Plex Sans': 'IBM Plex Sans',
  'Zed Plex Mono': 'Lilex',
  '.SystemUIFont': 'system-ui',
};

export interface VisualZed {
  tema: Record<string, unknown> | null;
  nomeTema: string | null;
  aparencia: 'dark' | 'light';
  fontes: { editor: string; editorTamanho: number; ui: string; uiTamanho: number; alturaLinha: number };
}

function alturaDeLinha(v: unknown): number {
  if (v === 'standard') return 1.3;
  if (v && typeof v === 'object' && typeof (v as { custom?: unknown }).custom === 'number') return (v as { custom: number }).custom;
  return 1.618; // "comfortable", o padrão do Zed
}

function modoDoOmarchy(): 'dark' | 'light' | null {
  try {
    const cores = readFileSync(join(homedir(), '.local/state/omarchy/current/theme/colors.toml'), 'utf8');
    return /^\s*mode\s*=\s*"light"/m.test(cores) ? 'light' : 'dark';
  } catch {
    return null;
  }
}

export function lerVisualZed(pasta = PASTA): VisualZed {
  let cfg: Record<string, unknown> = {};
  try {
    cfg = (lerJsonc(readFileSync(join(pasta, 'settings.json'), 'utf8')) as Record<string, unknown>) ?? {};
  } catch {
    /* sem Zed ou settings ilegível: padrões */
  }
  const num = (v: unknown, d: number) => (typeof v === 'number' && v > 4 && v < 64 ? v : d);
  const fonte = (v: unknown, d: string) => (typeof v === 'string' && v.trim() ? (FONTES[v.trim()] ?? v.trim()) : d);
  const fontes = {
    editor: fonte(cfg.buffer_font_family, 'Lilex'),
    editorTamanho: num(cfg.buffer_font_size, 15),
    ui: fonte(cfg.ui_font_family, 'IBM Plex Sans'),
    uiTamanho: num(cfg.ui_font_size, 16),
    alturaLinha: alturaDeLinha(cfg.buffer_line_height),
  };

  // Tema: nome direto ou { mode, light, dark } (no "system", o modo do Omarchy).
  const t = cfg.theme;
  let aparencia: 'dark' | 'light' = modoDoOmarchy() ?? 'dark';
  let nome: string | null = null;
  if (typeof t === 'string') nome = t;
  else if (t && typeof t === 'object') {
    const o = t as { mode?: string; light?: string; dark?: string };
    if (o.mode === 'light' || o.mode === 'dark') aparencia = o.mode;
    nome = (aparencia === 'light' ? o.light : o.dark) ?? o.dark ?? o.light ?? null;
  }

  let tema: Record<string, unknown> | null = null;
  if (nome) {
    let arquivos: string[] = [];
    try {
      arquivos = readdirSync(join(pasta, 'themes')).filter((f) => f.endsWith('.json'));
    } catch {
      /* sem temas */
    }
    for (const f of arquivos) {
      try {
        const fam = JSON.parse(readFileSync(join(pasta, 'themes', f), 'utf8')) as { themes?: { name?: string; appearance?: string; style?: Record<string, unknown> }[] };
        const achado = fam.themes?.find((x) => x.name === nome);
        if (achado?.style) {
          tema = { ...achado.style };
          if (achado.appearance === 'light' || achado.appearance === 'dark') aparencia = achado.appearance;
          break;
        }
      } catch {
        /* tema ilegível: tenta o próximo */
      }
    }
    // theme_overrides (e o nome antigo experimental.theme_overrides) por tema
    const ov = (cfg.theme_overrides ?? cfg['experimental.theme_overrides']) as Record<string, Record<string, unknown>> | undefined;
    const extra = ov && (ov[nome] ?? (ov as Record<string, unknown>));
    if (tema && extra && typeof extra === 'object' && !Array.isArray(extra)) {
      for (const [k, v] of Object.entries(extra)) if (k !== 'syntax' && (typeof v === 'string' || v === null)) tema[k] = v;
    }
  }
  return { tema, nomeTema: tema ? nome : null, aparencia, fontes };
}
