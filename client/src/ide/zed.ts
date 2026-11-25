// O visual do Zed desta máquina (GET /api/zed) aplicado como variáveis CSS (--z-*) na raiz da interface: o editor,
// a árvore, as abas, o diff e a barra de status leem só essas variáveis, então trocar o tema não reconstrói nada.
// No app (janela própria, ?app=1), o fundo da janela é o do tema do Zed, com a transparência dele (o blur vem do
// Hyprland); no navegador, que não deixa a janela transparente, o fundo fica opaco.
import '@fontsource/lilex/400.css';
import '@fontsource/lilex/400-italic.css';
import '@fontsource/lilex/700.css';
import '@fontsource/ibm-plex-sans/400.css';
import '@fontsource/ibm-plex-sans/500.css';
import '@fontsource/ibm-plex-sans/600.css';

export interface VisualZed {
  tema: Record<string, unknown> | null;
  nomeTema: string | null;
  aparencia: 'dark' | 'light';
  fontes: { editor: string; editorTamanho: number; ui: string; uiTamanho: number; alturaLinha: number };
}

type Estilo = { color?: string | null; font_style?: string | null; font_weight?: number | null };

/** Cores da interface: variável CSS -> chave do tema do Zed (a primeira que existir). */
const CORES: Record<string, string[]> = {
  background: ['background'],
  surface: ['surface.background'],
  elevated: ['elevated_surface.background'],
  panel: ['panel.background'],
  'editor-bg': ['editor.background'],
  'editor-fg': ['editor.foreground', 'text'],
  text: ['text'],
  muted: ['text.muted'],
  placeholder: ['text.placeholder', 'text.muted'],
  accent: ['text.accent', 'icon.accent'],
  icon: ['icon'],
  'icon-muted': ['icon.muted'],
  border: ['border'],
  'border-variant': ['border.variant'],
  'border-focused': ['border.focused'],
  hover: ['ghost_element.hover'],
  selected: ['ghost_element.selected'],
  'element-bg': ['element.background'],
  'element-hover': ['element.hover'],
  tabbar: ['tab_bar.background'],
  'tab-active': ['tab.active_background'],
  'tab-inactive': ['tab.inactive_background'],
  status: ['status_bar.background'],
  title: ['title_bar.background'],
  toolbar: ['toolbar.background'],
  created: ['created', 'version_control.added'],
  modified: ['modified', 'version_control.modified'],
  deleted: ['deleted', 'version_control.deleted'],
  renamed: ['renamed', 'version_control.renamed'],
  conflict: ['conflict', 'version_control.conflict'],
  ignored: ['ignored', 'version_control.ignored'],
  hidden: ['hidden'],
  error: ['error'],
  success: ['success', 'created'],
  warning: ['warning', 'modified'],
  info: ['info', 'text.accent'],
  'vc-added': ['version_control.added', 'created'],
  'vc-modified': ['version_control.modified', 'modified'],
  'vc-deleted': ['version_control.deleted', 'deleted'],
  'vc-added-bg': ['version_control.added_background', 'created.background'],
  'vc-deleted-bg': ['version_control.deleted_background', 'deleted.background'],
  'vc-modified-bg': ['version_control.modified_background', 'modified.background'],
  'vc-word-added': ['version_control.word_added'],
  'vc-word-deleted': ['version_control.word_deleted'],
  'line-number': ['editor.line_number'],
  'active-line-number': ['editor.active_line_number'],
  'active-line': ['editor.active_line.background'],
  'doc-highlight': ['editor.document_highlight.read_background'],
  'search-match': ['search.match_background'],
  'scroll-thumb': ['scrollbar.thumb.background'],
  'scroll-thumb-hover': ['scrollbar.thumb.hover_background', 'scrollbar.thumb.background'],
  'indent-guide': ['editor.indent_guide', 'border.variant'],
  'indent-guide-active': ['editor.indent_guide_active', 'border'],
  'wrap-guide': ['editor.wrap_guide'],
  invisible: ['editor.invisible'],
};

/** Tokens de sintaxe que o editor usa (ver editor.ts). */
export const SINTAXE = [
  'attribute', 'boolean', 'comment', 'comment.doc', 'constant', 'constructor', 'embedded', 'emphasis', 'emphasis.strong', 'enum', 'function',
  'keyword', 'label', 'link_text', 'link_uri', 'number', 'operator', 'preproc', 'property', 'punctuation', 'punctuation.bracket',
  'punctuation.delimiter', 'punctuation.list_marker', 'punctuation.special', 'string', 'string.escape', 'string.regex', 'string.special',
  'tag', 'text.literal', 'title', 'type', 'variable', 'variable.special', 'variant',
];

const nomeVar = (k: string) => k.replace(/[._]/g, '-');

let carregado: Promise<VisualZed | null> | null = null;

export function carregarZed(forcar = false): Promise<VisualZed | null> {
  if (!carregado || forcar) {
    carregado = fetch('/api/zed', { cache: 'no-store' })
      .then((r) => (r.ok ? (r.json() as Promise<VisualZed>) : null))
      .catch(() => null);
  }
  return carregado;
}

/** Põe as variáveis do tema na raiz (e na interface toda, para a barra lateral combinar). */
export function aplicarZed(v: VisualZed, raiz: HTMLElement): void {
  const s = raiz.style;
  const f = v.fontes;
  s.setProperty('--z-font-editor', `'${f.editor}', 'Lilex', ui-monospace, monospace`);
  s.setProperty('--z-font-editor-size', `${f.editorTamanho}px`);
  s.setProperty('--z-font-ui', `'${f.ui}', 'IBM Plex Sans', system-ui, sans-serif`);
  s.setProperty('--z-font-ui-size', `${f.uiTamanho}px`);
  s.setProperty('--z-line-height', String(f.alturaLinha));
  const t = v.tema;
  if (!t) return;
  const cor = (chaves: string[]) => {
    for (const k of chaves) {
      const c = t[k];
      if (typeof c === 'string' && c) return c;
    }
    return undefined;
  };
  for (const [nome, chaves] of Object.entries(CORES)) {
    const c = cor(chaves);
    if (c) s.setProperty(`--z-${nome}`, c);
  }
  const jogador = (t.players as { cursor?: string; selection?: string }[] | undefined)?.[0];
  if (jogador?.cursor) s.setProperty('--z-cursor', jogador.cursor);
  if (jogador?.selection) s.setProperty('--z-selection', jogador.selection);
  const sintaxe = (t.syntax ?? {}) as Record<string, Estilo>;
  for (const k of SINTAXE) {
    const e = sintaxe[k];
    if (!e) continue;
    const n = nomeVar(k);
    if (e.color) s.setProperty(`--z-syn-${n}`, e.color);
    if (e.font_style) s.setProperty(`--z-syn-${n}-style`, e.font_style);
    if (e.font_weight) s.setProperty(`--z-syn-${n}-weight`, String(e.font_weight));
  }
  // A interface (barra lateral, gaveta, barra de cima) com a mesma paleta.
  const ui: Record<string, string[]> = {
    '--ui-text': ['text'],
    '--ui-muted': ['text.muted'],
    '--ui-faint': ['text.placeholder', 'text.muted'],
    '--ui-accent': ['text.accent'],
    '--ui-line': ['border.variant'],
    '--ui-line-strong': ['border'],
    '--ui-bg-hover': ['ghost_element.hover'],
    '--ui-bg-solid': ['elevated_surface.background'],
  };
  for (const [nome, chaves] of Object.entries(ui)) {
    const c = cor(chaves);
    if (c) s.setProperty(nome, c);
  }
  const titulo = cor(['title_bar.background', 'elevated_surface.background']);
  if (titulo) s.setProperty('--ui-bg', titulo);
  const realce = cor(['ghost_element.selected', 'element.selected']);
  if (realce) s.setProperty('--ui-accent-soft', realce);
}

/** Janela do app: fundo do tema (com a transparência dele) em vez do fundo opaco da página. */
export function fundoDoApp(v: VisualZed | null): void {
  const app = new URLSearchParams(location.search).has('app');
  document.documentElement.classList.toggle('is-app', app);
  const fundo = v?.tema && typeof v.tema.background === 'string' ? v.tema.background : null;
  if (app && fundo) document.documentElement.style.setProperty('--z-window', fundo);
}
