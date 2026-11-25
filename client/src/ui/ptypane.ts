// Tela do terminal interativo (xterm.js) ligada a um pty do servidor (server/pty/manager.ts): saída pelo SSE
// GET /api/pty/:id/stream (reset | data | exit) e teclas/tamanho por POST. Carregado sob demanda (import
// dinâmico em ui/pty.ts): o xterm só entra quando alguém abre um terminal interativo.
import { FitAddon } from '@xterm/addon-fit';
import { Unicode11Addon } from '@xterm/addon-unicode11';
import { WebglAddon } from '@xterm/addon-webgl';
import { WebLinksAddon } from '@xterm/addon-web-links';
import { Terminal, type ITheme } from '@xterm/xterm';
import '@xterm/xterm/css/xterm.css';
import { postPty } from './ptyapi';
import { provedorDeCaminhos, type Alvo, type ContextoCaminhos } from './ptylinks';
import { ponte } from '../ide/fora';
import { textoDaMencao } from '../ide/abrir';
import { tr } from '../../../shared/i18n';

const RESIZE_DEBOUNCE_MS = 120;
/** No rodapé da conversa, o terminal fica com esta altura (o Claude desenha normal) e só a parte de baixo aparece. */
const LINHAS_RODAPE = 40;

/** Parte de baixo da tela que o rodapé mostra (a caixa de digitar do Claude e o que vem com ela). */
export interface Regiao {
  /** Primeira linha (da tela visível) a mostrar. */
  inicio: number;
  linhas: number;
  /** Altura de uma linha, em px. */
  altura: number;
  /** O Claude está numa tela cheia (tela alternativa: /config, seletores): mostrar o terminal inteiro. */
  cheia: boolean;
}

// Visual integrado ao app (como o terminal do Zed): a fonte do editor (Lilex), o mesmo tamanho da conversa, fundo
// transparente (aparece o da janela), cursor e seleção do tema do Zed. As cores do texto continuam as do foot (a paleta
// do Omarchy, a mesma do terminal do Zed) e as teclas também (foot.ini). A Nerd Font fica de reserva para os símbolos.
const TAMANHO = 13;
const ALTURA_LINHA = 1.2;
const RESERVA = "'JetBrainsMono Nerd Font', 'JetBrainsMono NF', 'JetBrains Mono', ui-monospace, Menlo, monospace";
const FONTE = `'Lilex', ${RESERVA}`;
const SHIFT_ENTER = '\x1b[13;2u';
const ALT_SHIFT_ENTER = '\x1b[13;4u';
const TEMA_PADRAO: ITheme = { background: '#0a0c12', foreground: '#d5dceb', cursor: '#ffb547', selectionBackground: '#3a4a6b' };
let temaOmarchy: Promise<ITheme | null> | null = null;
/** Cores do foot (GET /api/tema), lidas uma vez por página. */
function temaDoFoot(): Promise<ITheme | null> {
  temaOmarchy ??= fetch('/api/tema', { cache: 'no-store' })
    .then((r) => r.json() as Promise<{ terminal?: ITheme | null }>)
    .then((j) => j.terminal ?? null)
    .catch(() => null);
  return temaOmarchy;
}

export class PtyPane {
  readonly el: HTMLElement;
  private term: Terminal;
  private fit: FitAddon;
  private es: EventSource | null = null;
  private id: string | null = null;
  private exited = false;
  /** Entrada ainda não enviada e a fila de envio (mantém a ordem das teclas). */
  private pending = '';
  private sending: Promise<void> = Promise.resolve();
  private resizeTimer: ReturnType<typeof setTimeout> | null = null;
  private ro: ResizeObserver;
  /** Sala e pasta da sessão aberta, para os caminhos clicáveis (ui/ptylinks.ts). */
  contexto: (() => ContextoCaminhos | null) | null = null;
  /** Clique num caminho que existe na sala. */
  onAbrirCaminho: ((ctx: ContextoCaminhos, alvo: Alvo, tipo: 'file' | 'dir') => void) | null = null;

  /** Rodapé da conversa: avisado quando a parte de baixo muda de tamanho. */
  onRegiao: ((r: Regiao) => void) | null = null;
  private quadroRegiao = 0;

  constructor(
    private onExit: () => void,
    private readonly rodape = false,
  ) {
    this.el = document.createElement('div');
    this.el.className = 'ui-pty__screen';
    this.term = new Terminal({
      cursorBlink: false,
      cursorStyle: 'block',
      fontFamily: FONTE,
      fontSize: TAMANHO,
      lineHeight: ALTURA_LINHA,
      allowTransparency: true,
      scrollback: 10000,
      scrollSensitivity: 2.3, // foot: multiplier=7.0
      drawBoldTextInBrightColors: false,
      minimumContrastRatio: 1,
      allowProposedApi: true,
      customGlyphs: true,
      rescaleOverlappingGlyphs: true,
      theme: TEMA_PADRAO,
    });
    this.fit = new FitAddon();
    this.term.loadAddon(this.fit);
    const unicode = new Unicode11Addon();
    this.term.loadAddon(unicode);
    this.term.unicode.activeVersion = '11';
    // Link clicável abre fora (no app, o Electron manda para o navegador).
    this.term.loadAddon(new WebLinksAddon((_e, uri) => window.open(uri, '_blank', 'noopener')));
    // Caminho de arquivo ou pasta do projeto: abre na IDE do centro.
    this.term.registerLinkProvider(provedorDeCaminhos(this.term, () => this.contexto?.() ?? null, (ctx, alvo, tipo) => this.onAbrirCaminho?.(ctx, alvo, tipo)));
    this.term.open(this.el);
    // No rodapé da conversa, o texto é desenhado pelo navegador (como o resto da página), não pelo WebGL.
    if (!rodape) try {
      const webgl = new WebglAddon();
      webgl.onContextLoss(() => webgl.dispose());
      this.term.loadAddon(webgl);
    } catch {
      // sem WebGL: fica o desenho comum do xterm
    }
    void temaDoFoot().then((t) => this.aplicarTema(t));
    // A Lilex vem do pacote do app; o xterm mede as células na abertura, então mede de novo quando ela carrega.
    void document.fonts?.load(`${TAMANHO}px Lilex`).then(() => {
      this.term.options.fontFamily = FONTE;
      this.refit(true);
    });
    this.term.attachCustomKeyEventHandler((e) => this.tecla(e));
    // Botão do meio não cola (foot: primary-paste=none).
    for (const ev of ['mousedown', 'mouseup', 'auxclick'] as const) {
      this.el.addEventListener(ev, (e) => {
        if (e.button === 1) {
          e.preventDefault();
          e.stopPropagation();
        }
      }, true);
    }
    // Arquivo solto no terminal (do Nautilus ou da árvore da IDE): escreve o caminho, como o foot; dentro do projeto
    // vira menção (@caminho) e imagem vai com o caminho completo, que o Claude Code anexa como imagem.
    this.el.dataset.dica = tr('Solte para mandar o caminho ao Claude');
    this.el.addEventListener('dragover', (e) => {
      if (!temArquivos(e)) return;
      e.preventDefault();
      if (e.dataTransfer) e.dataTransfer.dropEffect = 'copy';
      this.el.classList.add('is-soltando');
    });
    this.el.addEventListener('dragleave', (e) => {
      if (!this.el.contains(e.relatedTarget as Node | null)) this.el.classList.remove('is-soltando');
    });
    this.el.addEventListener('drop', (e) => {
      this.el.classList.remove('is-soltando');
      if (!temArquivos(e)) return;
      e.preventDefault();
      const caminhos = caminhosSoltos(e);
      if (!caminhos.length) return;
      this.colar(caminhos.map((c) => this.paraOClaude(c)).join(' ') + ' ');
    });
    this.term.onData((d) => this.send(d));
    if (rodape) this.term.onRender(() => this.agendarRegiao());
    this.term.onResize(({ cols, rows }) => this.scheduleResize(cols, rows));
    this.ro = new ResizeObserver(() => this.refit());
    this.ro.observe(this.el);
  }

  /** Cores do foot com o fundo, o texto, o cursor e a seleção do tema do Zed (variáveis --z-*, ide/zed.ts). */
  private aplicarTema(foot: ITheme | null): void {
    const raiz = this.el.closest('.ui-root') ?? document.querySelector('.ui-root');
    const v = (nome: string) => (raiz ? getComputedStyle(raiz).getPropertyValue(nome).trim() : '') || undefined;
    this.term.options.theme = {
      ...TEMA_PADRAO,
      ...(foot ?? {}),
      background: '#00000000',
      foreground: v('--z-text') ?? foot?.foreground ?? TEMA_PADRAO.foreground,
      cursor: v('--z-cursor') ?? foot?.cursor ?? TEMA_PADRAO.cursor,
      selectionBackground: v('--z-selection') ?? foot?.selectionBackground ?? TEMA_PADRAO.selectionBackground,
      scrollbarSliderBackground: v('--z-scroll-thumb'),
      scrollbarSliderHoverBackground: v('--z-scroll-thumb-hover'),
      scrollbarSliderActiveBackground: v('--z-scroll-thumb-hover'),
    };
  }

  /** Cola como se fosse colado no terminal (com a colagem "entre colchetes" que o Claude Code usa). */
  colar(texto: string): void {
    if (this.exited || !this.id) return;
    this.term.paste(texto);
    this.term.focus();
  }

  /** Caminho de um arquivo como o Claude entende melhor: imagem pelo caminho; dentro da sessão, @relativo. */
  private paraOClaude(abs: string): string {
    if (/\.(png|jpe?g|gif|webp|bmp)$/i.test(abs)) return abs.replace(/([\s'"\\])/g, '\\$1');
    const cwd = this.contexto?.()?.cwd?.replace(/\/+$/, '');
    if (cwd && abs.startsWith(cwd + '/')) return textoDaMencao(abs.slice(cwd.length + 1));
    return textoDaMencao(abs);
  }

  get ptyId(): string | null {
    return this.id;
  }

  /** Liga a tela a um pty do servidor (outro pty = tela nova). */
  attach(id: string): void {
    if (this.id === id && this.es) return;
    this.detach();
    this.id = id;
    this.exited = false;
    this.term.reset();
    const es = new EventSource(`/api/pty/${encodeURIComponent(id)}/stream`);
    this.es = es;
    es.addEventListener('reset', (e) => {
      this.term.reset();
      this.term.write(parse(e));
      this.refit(true);
    });
    es.addEventListener('data', (e) => this.term.write(parse(e)));
    es.addEventListener('exit', (e) => {
      this.exited = true;
      let code = 0;
      try {
        code = (JSON.parse((e as MessageEvent<string>).data) as { code?: number }).code ?? 0;
      } catch {
        // sem código
      }
      this.term.write(`\r\n\x1b[2m[${code ? tr('Claude Code encerrado (código {0})', [code]) : tr('Claude Code encerrado')}]\x1b[0m\r\n`);
      es.close();
      this.onExit();
    });
  }

  detach(): void {
    this.es?.close();
    this.es = null;
    this.id = null;
  }

  focus(): void {
    this.term.focus();
  }

  /** Reajusta colunas/linhas ao tamanho do elemento (`force` reenvia ao servidor mesmo sem mudança). */
  refit(force = false): void {
    if (this.rodape) return this.refitRodape(force);
    if (!this.el.isConnected || this.el.clientWidth < 40 || this.el.clientHeight < 40) return;
    const before = `${this.term.cols}x${this.term.rows}`;
    try {
      this.fit.fit();
    } catch {
      return;
    }
    if (force && before === `${this.term.cols}x${this.term.rows}`) this.scheduleResize(this.term.cols, this.term.rows);
  }

  /** Rodapé: a largura acompanha o espaço; a altura fica fixa (só a parte de baixo aparece). */
  private refitRodape(force: boolean): void {
    if (!this.el.isConnected || this.el.clientWidth < 40) return;
    const d = this.fit.proposeDimensions();
    if (!d || !Number.isFinite(d.cols) || d.cols < 20) return;
    if (d.cols !== this.term.cols || this.term.rows !== LINHAS_RODAPE) this.term.resize(d.cols, LINHAS_RODAPE);
    else if (force) this.scheduleResize(this.term.cols, this.term.rows);
    this.agendarRegiao();
  }

  private agendarRegiao(): void {
    if (!this.onRegiao || this.quadroRegiao) return;
    this.quadroRegiao = requestAnimationFrame(() => {
      this.quadroRegiao = 0;
      this.onRegiao?.(this.regiao());
    });
  }

  /**
   * Onde começa a parte "viva" da tela do Claude Code: a caixa de digitar fica entre duas réguas (────), com o rodapé
   * dele embaixo (modo, artefato) e os menus do / e do @ logo acima; um pedido de permissão começa numa régua. Sobe
   * mais um pouco para pegar o "pensando…" que fica logo acima.
   */
  regiao(): Regiao {
    const b = this.term.buffer.active;
    const rows = this.term.rows;
    const tela = this.el.querySelector<HTMLElement>('.xterm-screen');
    const altura = tela && rows ? tela.clientHeight / rows : 16;
    const linha = (y: number) => b.getLine(b.viewportY + y)?.translateToString(true) ?? '';
    const vazia = (t: string) => t.trim() === '';
    const regua = (t: string) => {
      const s = t.trim();
      return s.length >= Math.min(20, this.term.cols / 2) && /^[─━]+$/.test(s);
    };
    let fim = rows - 1;
    while (fim > 0 && vazia(linha(fim))) fim--;
    const reguas: number[] = [];
    for (let y = fim; y >= 0 && reguas.length < 2; y--) if (regua(linha(y))) reguas.push(y);
    // Sem nenhuma régua na tela: o Claude está num painel de tela cheia (/config, um seletor), sem a caixa de digitar.
    // Mostra o terminal inteiro enquanto isso. (A tela normal dele, que também usa a tela alternativa, sempre tem as
    // réguas da caixa.)
    if (!reguas.length) return { inicio: 0, linhas: Math.max(3, fim + 1), altura, cheia: true };
    let inicio = reguas[1] !== undefined && reguas[0] - reguas[1] <= 12 ? reguas[1] : reguas[0];
    // Colado na caixa, sem linha em branco no meio: o menu do / ou do @ (abre em cima dela) ou o começo de um pedido.
    // Com uma linha em branco antes: o "pensando…" (só uma ou duas linhas; o resto é a conversa, que já está em cima).
    if (!vazia(linha(inicio - 1))) {
      for (let n = 0; n < 16 && inicio > 0 && !vazia(linha(inicio - 1)); n++) inicio--;
    } else if (!vazia(linha(inicio - 2)) && vazia(linha(inicio - 4))) inicio -= vazia(linha(inicio - 3)) ? 2 : 3;
    // pedidos altos (o diff de uma edição) podem ocupar quase tudo; a conversa encolhe enquanto isso
    inicio = Math.max(0, Math.max(inicio, fim - Math.floor(rows * 0.85) + 1));
    return { inicio, linhas: Math.max(3, fim - inicio + 1), altura, cheia: false };
  }

  /** Teclas do foot.ini: Shift+Enter quebra linha no Claude, copiar e colar como no foot (e no Super+C/V do Omarchy). */
  private tecla(e: KeyboardEvent): boolean {
    if (e.type !== 'keydown') return !(e.key === 'Enter' && e.shiftKey);
    const ctrl = e.ctrlKey, shift = e.shiftKey, alt = e.altKey;
    if (e.key === 'Enter' && shift && !ctrl) {
      e.preventDefault();
      this.send(alt ? ALT_SHIFT_ENTER : SHIFT_ENTER);
      return false;
    }
    if ((ctrl && shift && e.code === 'KeyC') || (ctrl && !shift && e.key === 'Insert') || e.key === 'Copy') {
      e.preventDefault();
      if (this.term.hasSelection()) void navigator.clipboard?.writeText(this.term.getSelection()).catch(() => undefined);
      return false;
    }
    if ((ctrl && shift && e.code === 'KeyV') || (shift && !ctrl && e.key === 'Insert') || e.key === 'Paste') {
      e.preventDefault();
      void navigator.clipboard
        ?.readText()
        .then((t) => {
          if (t) this.term.paste(t);
        })
        .catch(() => undefined);
      return false;
    }
    return true;
  }

  private send(data: string): void {
    if (!this.id || this.exited) return;
    this.pending += data;
    const id = this.id;
    this.sending = this.sending.then(async () => {
      if (!this.pending) return;
      const chunk = this.pending;
      this.pending = '';
      await postPty(`/api/pty/${encodeURIComponent(id)}/input`, { data: chunk }).catch(() => undefined);
    });
  }

  private scheduleResize(cols: number, rows: number): void {
    if (this.resizeTimer) clearTimeout(this.resizeTimer);
    this.resizeTimer = setTimeout(() => {
      this.resizeTimer = null;
      if (this.id && !this.exited) void postPty(`/api/pty/${encodeURIComponent(this.id)}/resize`, { cols, rows }).catch(() => undefined);
    }, RESIZE_DEBOUNCE_MS);
  }
}

function parse(e: Event): string {
  try {
    const v = JSON.parse((e as MessageEvent<string>).data) as unknown;
    return typeof v === 'string' ? v : '';
  } catch {
    return '';
  }
}

function temArquivos(e: DragEvent): boolean {
  const tipos = e.dataTransfer?.types ?? [];
  return tipos.includes('Files') || tipos.includes('text/uri-list');
}

/** Caminhos no disco do que foi solto: pela ponte do app (arquivos) ou pela lista de URIs file://. */
function caminhosSoltos(e: DragEvent): string[] {
  const dt = e.dataTransfer;
  if (!dt) return [];
  const pelaPonte = [...dt.files].map((f) => ponte?.caminhoDoArquivo?.(f) ?? '').filter(Boolean);
  if (pelaPonte.length) return pelaPonte;
  return dt
    .getData('text/uri-list')
    .split(/\r?\n/)
    .filter((l) => l.startsWith('file://'))
    .map((l) => {
      try {
        return decodeURIComponent(new URL(l).pathname);
      } catch {
        return '';
      }
    })
    .filter(Boolean);
}
