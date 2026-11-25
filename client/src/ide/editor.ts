// Visualizador de código da IDE (CodeMirror 6, só leitura) com o visual do Zed desta máquina: cores, sintaxe, diff,
// fonte e altura de linha vêm das variáveis --z-* (ide/zed.ts), com o One Dark como reserva. Linguagem carregada sob
// demanda pelo nome do arquivo; numeração, dobrar blocos, busca (Ctrl+F), quebra de linha que mantém o recuo e diff
// lado a lado ou numa coluna só.
import { Compartment, countColumn, EditorState, RangeSet, RangeSetBuilder, StateEffect, StateField, Text, type Extension } from '@codemirror/state';
import {
  Decoration,
  drawSelection,
  EditorView,
  gutter,
  GutterMarker,
  highlightActiveLine,
  highlightActiveLineGutter,
  highlightSpecialChars,
  keymap,
  lineNumbers,
  ViewPlugin,
  type DecorationSet,
  type ViewUpdate,
} from '@codemirror/view';
import { bracketMatching, foldGutter, foldKeymap, HighlightStyle, LanguageDescription, syntaxHighlighting } from '@codemirror/language';
import { highlightSelectionMatches, search, searchKeymap } from '@codemirror/search';
import { defaultKeymap } from '@codemirror/commands';
import { tags as t } from '@lezer/highlight';
import { languages } from '@codemirror/language-data';
import { Chunk, MergeView, unifiedMergeView } from '@codemirror/merge';
import { indentationMarkers } from '@replit/codemirror-indentation-markers';
import { quebraDeLinha } from './quebra';

/** Cor de um token do Zed (variável --z-syn-*), com a reserva do One Dark. */
const syn = (k: string, reserva: string) => `var(--z-syn-${k}, ${reserva})`;
const estilo = (k: string) => `var(--z-syn-${k}-style, normal)`;
const peso = (k: string, reserva = 'normal') => `var(--z-syn-${k}-weight, ${reserva})`;
const tok = (k: string, reserva: string) => ({ color: syn(k, reserva), fontStyle: estilo(k), fontWeight: peso(k) });

const destaqueZed = HighlightStyle.define([
  { tag: [t.keyword, t.controlKeyword, t.definitionKeyword, t.moduleKeyword, t.operatorKeyword, t.modifier], ...tok('keyword', '#c678dd') },
  { tag: [t.self, t.special(t.variableName)], ...tok('variable-special', '#e06c75') },
  { tag: [t.string, t.docString, t.character, t.attributeValue], ...tok('string', '#98c379') },
  { tag: t.special(t.string), ...tok('string-special', '#98c379') },
  { tag: t.regexp, ...tok('string-regex', '#56b6c2') },
  { tag: t.escape, ...tok('string-escape', '#56b6c2') },
  { tag: [t.comment, t.lineComment, t.blockComment, t.quote], ...tok('comment', '#7f848e') },
  { tag: t.docComment, ...tok('comment-doc', '#7f848e') },
  { tag: [t.number, t.integer, t.float], ...tok('number', '#d19a66') },
  { tag: t.bool, ...tok('boolean', '#d19a66') },
  { tag: [t.null, t.atom, t.constant(t.variableName), t.standard(t.variableName)], ...tok('constant', '#d19a66') },
  { tag: [t.function(t.variableName), t.function(t.propertyName), t.function(t.definition(t.variableName)), t.macroName], ...tok('function', '#61afef') },
  { tag: [t.typeName, t.className, t.namespace, t.definition(t.typeName)], ...tok('type', '#e5c07b') },
  { tag: [t.propertyName, t.definition(t.propertyName)], ...tok('property', '#e06c75') },
  { tag: t.attributeName, ...tok('attribute', '#d19a66') },
  { tag: t.tagName, ...tok('tag', '#e06c75') },
  { tag: [t.operator, t.arithmeticOperator, t.logicOperator, t.bitwiseOperator, t.compareOperator, t.updateOperator, t.definitionOperator, t.typeOperator, t.controlOperator], ...tok('operator', '#56b6c2') },
  { tag: [t.punctuation, t.separator, t.derefOperator], ...tok('punctuation-delimiter', '#abb2bf') },
  { tag: [t.bracket, t.paren, t.brace, t.squareBracket, t.angleBracket], ...tok('punctuation-bracket', '#abb2bf') },
  { tag: [t.variableName, t.definition(t.variableName)], ...tok('variable', 'inherit') },
  { tag: t.labelName, ...tok('label', '#61afef') },
  { tag: [t.heading, t.heading1, t.heading2, t.heading3, t.heading4, t.heading5, t.heading6], color: syn('title', '#e06c75'), fontWeight: peso('title', 'bold'), fontStyle: estilo('title') },
  { tag: t.link, ...tok('link-text', '#61afef') },
  { tag: t.url, ...tok('link-uri', '#56b6c2'), textDecoration: 'underline' },
  { tag: t.emphasis, color: syn('emphasis', 'inherit'), fontStyle: 'italic' },
  { tag: t.strong, color: syn('emphasis-strong', 'inherit'), fontWeight: 'bold' },
  { tag: t.strikethrough, textDecoration: 'line-through' },
  { tag: t.monospace, ...tok('text-literal', '#98c379') },
  { tag: t.list, ...tok('punctuation-list-marker', '#e06c75') },
  { tag: [t.meta, t.processingInstruction, t.annotation], ...tok('preproc', '#c678dd') },
  { tag: t.inserted, color: 'var(--z-created, #98c379)' },
  { tag: t.deleted, color: 'var(--z-deleted, #e06c75)' },
  { tag: t.changed, color: 'var(--z-modified, #e5c07b)' },
  { tag: t.invalid, color: 'var(--z-error, #ff6b6b)' },
]);

const temaZed = EditorView.theme(
  {
    '&': { height: '100%', color: 'var(--z-editor-fg, #abb2bf)', backgroundColor: 'transparent', fontSize: 'var(--z-font-editor-size, 15px)' },
    '.cm-scroller': { fontFamily: "var(--z-font-editor, 'Lilex', monospace)", lineHeight: 'var(--z-line-height, 1.618)' },
    '.cm-content': { caretColor: 'var(--z-cursor, #528bff)', paddingBottom: '40vh' },
    '.cm-cursor, .cm-dropCursor': { borderLeft: '2px solid var(--z-cursor, #528bff)' },
    '&.cm-focused': { outline: 'none' },
    '&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection': { backgroundColor: 'var(--z-selection, #3e4451) !important' },
    '.cm-activeLine': { backgroundColor: 'var(--z-active-line, #2c313c)' },
    '.cm-gutters': { backgroundColor: 'transparent', color: 'var(--z-line-number, #4b5263)', border: 'none' },
    '.cm-lineNumbers .cm-gutterElement': { padding: '0 10px 0 18px' },
    '.cm-activeLineGutter': { backgroundColor: 'transparent', color: 'var(--z-active-line-number, #abb2bf)' },
    '.cm-foldGutter .cm-gutterElement': { color: 'var(--z-muted, #7f848e)' },
    '.cm-foldPlaceholder': { backgroundColor: 'var(--z-element-bg, #3e4451)', border: 'none', color: 'var(--z-muted)' },
    '.cm-searchMatch': { backgroundColor: 'var(--z-search-match, #72a1ff59)' },
    '.cm-searchMatch.cm-searchMatch-selected': { backgroundColor: 'var(--z-search-match, #6199ff2f)', outline: '1px solid var(--z-border-focused, #528bff)' },
    '.cm-selectionMatch, .cm-matchingBracket': { backgroundColor: 'var(--z-doc-highlight, #ffffff12)', outline: 'none' },
    '.cm-specialChar, .cm-trailingSpace': { color: 'var(--z-invisible, #545862)' },
    '.cm-panels': { backgroundColor: 'var(--z-elevated, #21252b)', color: 'var(--z-text, #abb2bf)', fontFamily: 'var(--z-font-ui)' },
    '.cm-panels.cm-panels-top': { borderBottom: '1px solid var(--z-border, #181a1f)' },
    '.cm-panel input, .cm-panel button': { fontFamily: 'var(--z-font-ui)' },
    '.cm-tooltip': { backgroundColor: 'var(--z-elevated, #21252b)', border: '1px solid var(--z-border)', color: 'var(--z-text)' },
    // diff (cores de version_control do Zed)
    '&.cm-merge-a .cm-changedLine, .cm-deletedChunk': { backgroundColor: 'var(--z-vc-deleted-bg, #e06c7526)' },
    '&.cm-merge-b .cm-changedLine': { backgroundColor: 'var(--z-vc-added-bg, #98c37926)' },
    '&.cm-merge-a .cm-changedText, .cm-deletedChunk .cm-deletedText': { background: 'var(--z-vc-word-deleted, #e06c7566)' },
    '&.cm-merge-b .cm-changedText': { background: 'var(--z-vc-word-added, #98c37966)' },
    '.cm-changeGutter': { width: '3px', paddingLeft: '0' },
    '&.cm-merge-a .cm-changedLineGutter, .cm-deletedLineGutter': { background: 'var(--z-vc-deleted, #e06c75)' },
    '&.cm-merge-b .cm-changedLineGutter': { background: 'var(--z-vc-added, #98c379)' },
    '.cm-collapsedLines': { color: 'var(--z-muted)', background: 'var(--z-hover, #ffffff0a)', fontFamily: 'var(--z-font-ui)' },
    '.cm-git-gutter': { width: '4px' },
    '.cm-git-gutter .cm-gutterElement': { padding: '0' },
    '.cm-git-add, .cm-git-mod': { width: '3px', height: '100%' },
    '.cm-git-add': { background: 'var(--z-vc-added, #98c379)' },
    '.cm-git-mod': { background: 'var(--z-vc-modified, #e5c07b)' },
    '.cm-git-del': { width: '0', height: '0', borderTop: '4px solid transparent', borderBottom: '4px solid transparent', borderLeft: '5px solid var(--z-vc-deleted, #e06c75)', transform: 'translateY(-4px)' },
  },
  { dark: true },
);

/** Diff numa coluna: a linha nova ganha o verde do Zed (no lado a lado, quem pinta é a regra do merge-b acima). */
const temaColuna = EditorView.theme({
  '.cm-changedLine': { backgroundColor: 'var(--z-vc-added-bg, #98c37926)' },
  '.cm-changedText': { background: 'var(--z-vc-word-added, #98c37966)' },
  '.cm-changedLineGutter': { background: 'var(--z-vc-added, #98c379)' },
});

// ---------------------------------------------------------------- marcas do git na margem (como no Zed)

class MarcaGit extends GutterMarker {
  constructor(readonly tipo: 'add' | 'mod' | 'del') {
    super();
  }
  override eq(o: MarcaGit): boolean {
    return o.tipo === this.tipo;
  }
  override toDOM(): HTMLElement {
    const d = document.createElement('div');
    d.className = `cm-git-${this.tipo}`;
    return d;
  }
}

const definirOriginal = StateEffect.define<string | null>();

/** Linhas novas, alteradas e onde algo foi apagado, comparando com a versão do último commit. */
function marcasGit(original: string | null, doc: Text): RangeSet<GutterMarker> {
  if (original === null) return RangeSet.empty;
  const marcas = [];
  for (const c of Chunk.build(Text.of(original.split('\n')), doc)) {
    if (c.fromB === c.toB) {
      marcas.push(new MarcaGit('del').range(doc.lineAt(Math.min(c.fromB, doc.length)).from));
      continue;
    }
    const tipo = c.fromA === c.toA ? 'add' : 'mod';
    const fim = Math.min(c.endB, doc.length);
    for (let pos = c.fromB; pos <= fim; ) {
      const linha = doc.lineAt(pos);
      marcas.push(new MarcaGit(tipo).range(linha.from));
      pos = linha.to + 1;
    }
  }
  return RangeSet.of(marcas, true);
}

const campoGit = StateField.define<{ original: string | null; marcas: RangeSet<GutterMarker> }>({
  create: () => ({ original: null, marcas: RangeSet.empty }),
  update(v, tr) {
    let original = v.original;
    for (const e of tr.effects) if (e.is(definirOriginal)) original = e.value;
    if (original !== v.original || tr.docChanged) return { original, marcas: marcasGit(original, tr.state.doc) };
    return v;
  },
});

const margemGit = [
  campoGit,
  gutter({ class: 'cm-git-gutter', markers: (v) => v.state.field(campoGit).marcas, initialSpacer: () => new MarcaGit('add') }),
];

const guias = indentationMarkers({
  thickness: 1,
  highlightActiveBlock: true,
  markerType: 'fullScope',
  colors: { dark: 'var(--z-indent-guide, #3b4048)', activeDark: 'var(--z-indent-guide-active, #5c6370)', light: 'var(--z-indent-guide, #d0d0d0)', activeLight: 'var(--z-indent-guide-active, #a0a0a0)' },
});

// Quebra de linha: a continuação de uma linha quebrada fica alinhada ao recuo dela (como no Zed), e não na margem.
// O recuo vira padding da linha e o text-indent negativo devolve a primeira linha ao lugar; as guias de recuo, que
// são desenhadas no fundo da linha, não mudam de posição.
const recuos = new Map<number, Decoration>();
function recuoDe(colunas: number): Decoration {
  let d = recuos.get(colunas);
  if (!d) {
    d = Decoration.line({ attributes: { style: `text-indent:-${colunas}ch;padding-left:calc(${colunas}ch + 6px)` } });
    recuos.set(colunas, d);
  }
  return d;
}

const recuoNaQuebra = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    constructor(view: EditorView) {
      this.decorations = this.montar(view);
    }
    update(u: ViewUpdate) {
      if (u.docChanged || u.viewportChanged) this.decorations = this.montar(u.view);
    }
    montar(view: EditorView): DecorationSet {
      const b = new RangeSetBuilder<Decoration>();
      const { doc, tabSize } = view.state;
      let ultima = -1;
      for (const { from, to } of view.visibleRanges) {
        for (let pos = from; pos <= to; ) {
          const l = doc.lineAt(pos);
          pos = l.to + 1;
          if (l.from <= ultima) continue;
          ultima = l.from;
          const m = /^[ \t]+/.exec(l.text);
          if (m && m[0].length < l.length) b.add(l.from, l.from, recuoDe(countColumn(m[0], tabSize)));
        }
      }
      return b.finish();
    }
  },
  { decorations: (p) => p.decorations },
);

const compQuebra = new Compartment();
const quebra = (ligada: boolean): Extension => (ligada ? [EditorView.lineWrapping, recuoNaQuebra] : []);

function base(): Extension[] {
  return [
    compQuebra.of(quebra(quebraDeLinha.ligada)),
    lineNumbers(),
    margemGit,
    guias,
    highlightActiveLineGutter(),
    highlightSpecialChars(),
    foldGutter(),
    drawSelection(),
    highlightActiveLine(),
    bracketMatching(),
    highlightSelectionMatches(),
    search({ top: true }),
    keymap.of([...defaultKeymap, ...searchKeymap, ...foldKeymap]),
    EditorState.readOnly.of(true),
    EditorState.tabSize.of(4),
    temaZed,
    syntaxHighlighting(destaqueZed),
  ];
}

const cacheLinguagem = new Map<string, Promise<Extension | null>>();
/** Linguagem pelo nome do arquivo (carrega o pacote dela sob demanda). */
export function linguagemDe(path: string): Promise<Extension | null> {
  const nome = path.split('/').pop() ?? path;
  const d = LanguageDescription.matchFilename(languages, nome);
  if (!d) return Promise.resolve(null);
  let p = cacheLinguagem.get(d.name);
  if (!p) {
    p = d.load().catch(() => null);
    cacheLinguagem.set(d.name, p);
  }
  return p;
}

export function nomeDaLinguagem(path: string): string {
  const nome = path.split('/').pop() ?? path;
  return LanguageDescription.matchFilename(languages, nome)?.name ?? 'Texto';
}

export interface Visualizador {
  destroy(): void;
  /** Troca o conteúdo mantendo a rolagem (arquivo mudou no disco). */
  atualizar?(texto: string): void;
  /** Versão do último commit, para as marcas do git na margem (null tira as marcas). */
  definirOriginal?(texto: string | null): void;
  /** Liga ou desliga a quebra de linha sem recriar o editor (o diff lado a lado é recriado pela IDE). */
  quebrar?(ligada: boolean): void;
  /** Leva o cursor à linha (e coluna), centralizando na tela. */
  irPara?(linha: number, coluna?: number): void;
  /** Primeira e última linha da seleção (a linha do cursor, sem seleção). */
  linhasSelecionadas?(): [number, number];
  focus(): void;
}

export async function criarVisualizador(parent: HTMLElement, path: string, texto: string, aoCursor?: (linha: number, coluna: number) => void): Promise<Visualizador> {
  const lang = await linguagemDe(path);
  const cursor = EditorView.updateListener.of((u) => {
    if (!aoCursor || !(u.selectionSet || u.docChanged)) return;
    const head = u.state.selection.main.head;
    const l = u.state.doc.lineAt(head);
    aoCursor(l.number, head - l.from + 1);
  });
  const view = new EditorView({ state: EditorState.create({ doc: texto, extensions: [...base(), cursor, lang ?? []] }), parent });
  return {
    destroy: () => view.destroy(),
    focus: () => view.focus(),
    definirOriginal: (original) => view.dispatch({ effects: definirOriginal.of(original) }),
    quebrar: (ligada) => view.dispatch({ effects: compQuebra.reconfigure(quebra(ligada)) }),
    linhasSelecionadas() {
      const { from, to, empty } = view.state.selection.main;
      const doc = view.state.doc;
      const ini = doc.lineAt(from);
      let fim = doc.lineAt(to);
      // seleção que termina no começo de uma linha (linhas inteiras selecionadas): essa linha não entra
      if (!empty && to === fim.from && fim.number > ini.number) fim = doc.line(fim.number - 1);
      return [ini.number, fim.number];
    },
    irPara(linha, coluna = 1) {
      const doc = view.state.doc;
      const l = doc.line(Math.min(Math.max(1, Math.floor(linha)), doc.lines));
      const pos = Math.min(l.from + Math.max(0, Math.floor(coluna) - 1), l.to);
      view.dispatch({ selection: { anchor: pos }, effects: EditorView.scrollIntoView(pos, { y: 'center' }) });
      view.focus();
    },
    atualizar(novo) {
      if (novo === view.state.doc.toString()) return;
      const topo = view.scrollDOM.scrollTop;
      view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: novo } });
      requestAnimationFrame(() => (view.scrollDOM.scrollTop = topo));
    },
  };
}

export type ModoDiff = 'lado' | 'coluna';

export async function criarDiff(parent: HTMLElement, path: string, antes: string, depois: string, modo: ModoDiff): Promise<Visualizador> {
  const lang = await linguagemDe(path);
  const ext = [...base(), lang ?? []];
  const recolher = { margin: 3, minSize: 8 };
  if (modo === 'lado') {
    const mv = new MergeView({
      a: { doc: antes, extensions: ext },
      b: { doc: depois, extensions: ext },
      parent,
      collapseUnchanged: recolher,
      highlightChanges: true,
      gutter: true,
    });
    return { destroy: () => mv.destroy(), focus: () => mv.b.focus() };
  }
  const view = new EditorView({
    state: EditorState.create({
      doc: depois,
      extensions: [...ext, temaColuna, unifiedMergeView({ original: antes, mergeControls: false, highlightChanges: true, gutter: true, collapseUnchanged: recolher })],
    }),
    parent,
  });
  return { destroy: () => view.destroy(), focus: () => view.focus() };
}
