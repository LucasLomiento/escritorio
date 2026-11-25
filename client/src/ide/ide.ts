// A IDE do centro (só leitura): o projeto da sala ou do agente escolhido na barra lateral, como no Zed. À esquerda,
// Arquivos, Alterações (git status com +/−) e Histórico (commits); no meio, abas com o código colorido ou o diff.
// Ctrl+P abre a busca rápida de arquivos. O git é relido a cada poucos segundos: quando um agente mexe nos arquivos,
// a árvore, as alterações e a aba aberta se atualizam sozinhas.
import './ide.css';
import type { OfficeStore } from '../net/store';
import type { RoomInfo } from '../../../shared/types';
import type { HeadlessWorld } from '../world/headless';
import { tr } from '../../../shared/i18n';
import { ideApi, type Change, type CommitInfo, type BranchInfo, type DirEntry, type GitStatus } from './api';
import { criarDiff, criarVisualizador, nomeDaLinguagem, type ModoDiff, type Visualizador } from './editor';
import { iconeDaPasta, iconeDoArquivo } from './icones';
import { quebraDeLinha } from './quebra';
import { abrirMenu, absoluto, intervalo, ponte, rotuloCopiar, type ItemMenu } from './fora';
import { EVENTO_ABRIR, pedirMencao, type PedidoAbrir } from './abrir';

const POLL_MS = 4000;
const MAX_ABAS = 14;

type Painel = 'arquivos' | 'alteracoes' | 'historico';

interface Aba {
  id: string;
  tipo: 'arquivo' | 'diff';
  path: string;
  /** Diff de um commit (sem ref: último commit x disco). */
  ref?: string;
  orig?: string;
  titulo: string;
  el?: HTMLElement;
  vis?: Visualizador;
  /** Precisa reler (o disco ou o git mudaram desde que abriu). */
  velha?: boolean;
  linhas?: number;
  info?: string;
  /** Posição do cursor (linha:coluna), como na barra de status do Zed. */
  cursor?: string;
  /** Linha (e coluna) para onde ir assim que o arquivo abrir (caminho clicado no terminal, ex.: app.ts:12). */
  irPara?: [number, number];
}


interface Projeto {
  room: string;
  painel: Painel;
  abas: Aba[];
  ativa: string | null;
  abertas: Set<string>;
  pastas: Map<string, DirEntry[]>;
  /** Itens selecionados na árvore (Ctrl+clique e Shift+clique juntam vários), para copiar ou arrastar. */
  selecao: Set<string>;
  ancora: string | null;
  /** Ordem dos itens como aparecem na árvore agora (para o Shift+clique). */
  ordem: string[];
  git: GitStatus | null;
  gitJson: string;
  historico: { branches: BranchInfo[]; commits: CommitInfo[] } | null;
  commitAberto: { sha: string; files: Change[] } | null;
  arquivos: string[] | null;
}

type Filho = Node | string | null | undefined | false;
function el<K extends keyof HTMLElementTagNameMap>(tag: K, attrs: Record<string, unknown> = {}, ...filhos: Filho[]): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === undefined || v === null || v === false) continue;
    if (k === 'class') e.className = String(v);
    else if (k === 'text') e.textContent = String(v);
    else if (k.startsWith('on') && typeof v === 'function') e.addEventListener(k.slice(2), v as EventListener);
    else e.setAttribute(k, v === true ? '' : String(v));
  }
  for (const f of filhos) if (f !== null && f !== undefined && f !== false) e.append(f);
  return e;
}

/** replaceChildren que ignora os vazios (null, false). */
function trocar(alvo: Element, ...filhos: Filho[]): void {
  alvo.replaceChildren(...(filhos.filter((f) => f !== null && f !== undefined && f !== false) as (Node | string)[]));
}

const ICONE = {
  branch: '<svg viewBox="0 0 16 16" width="13" height="13" aria-hidden="true"><g fill="none" stroke="currentColor" stroke-width="1.5"><circle cx="4.5" cy="3.5" r="1.6"/><circle cx="4.5" cy="12.5" r="1.6"/><circle cx="11.5" cy="5" r="1.6"/><path d="M4.5 5.1v5.8M11.5 6.6c0 3-7 2.2-7 4.3"/></g></svg>',
  quebra: '<svg viewBox="0 0 24 24" width="14" height="14" aria-hidden="true"><g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m16 16-3 3 3 3"/><path d="M3 12h14.5a1 1 0 0 1 0 7H13"/><path d="M3 19h6"/><path d="M3 5h18"/></g></svg>',
  reler: '<svg viewBox="0 0 16 16" width="13" height="13" aria-hidden="true"><path d="M13 8a5 5 0 1 1-1.5-3.6M13 2.5v3.2H9.8" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>',
};
function icone(svg: string, classe = 'ide-ico'): HTMLElement {
  const s = el('span', { class: classe });
  s.innerHTML = svg;
  return s;
}

const LETRA: Record<Change['kind'], string> = { modified: 'M', added: 'A', deleted: 'D', renamed: 'R', untracked: 'U', conflict: '!', typechange: 'T' };

function quando(at: number): string {
  const s = Math.max(0, (Date.now() - at) / 1000);
  if (s < 60) return tr('agora');
  if (s < 3600) return tr('há {0} min', [Math.floor(s / 60)]);
  if (s < 86400) return tr('há {0} h', [Math.floor(s / 3600)]);
  if (s < 86400 * 30) return tr('há {0} d', [Math.floor(s / 86400)]);
  return new Date(at).toLocaleDateString();
}

function tamanho(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / 1024 / 1024).toFixed(1)} MB`;
}

/** Busca aproximada: as letras na ordem; pontua sequência, começo de palavra e nome do arquivo. */
export function pontuar(alvo: string, q: string): number {
  if (!q) return 1;
  const a = alvo.toLowerCase();
  const nome = a.slice(a.lastIndexOf('/') + 1);
  let i = 0;
  let pontos = 0;
  let seguida = 0;
  for (const ch of q.toLowerCase()) {
    if (ch === ' ') continue;
    const j = a.indexOf(ch, i);
    if (j < 0) return 0;
    seguida = j === i ? seguida + 1 : 0;
    pontos += 1 + seguida * 2 + (j === 0 || '/._-'.includes(a[j - 1]) ? 3 : 0) + (j >= a.length - nome.length ? 1 : 0);
    i = j + 1;
  }
  if (nome.includes(q.toLowerCase())) pontos += 10;
  return pontos - a.length * 0.01;
}

export class Ide {
  readonly el: HTMLElement;
  private projetos = new Map<string, Projeto>();
  private atual: Projeto | null = null;
  private modoDiff: ModoDiff = 'lado';
  private poll: ReturnType<typeof setInterval> | null = null;

  private cab = el('div', { class: 'ide-cab' });
  private lado = el('div', { class: 'ide-lado' });
  private abasEl = el('div', { class: 'ide-abas', role: 'tablist' });
  private corpo = el('div', { class: 'ide-corpo' });
  /** Informações do arquivo aberto; o app põe na barra de status (app.ts). */
  readonly rodape = el('div', { class: 'ide-rodape' });
  private boasVindas = el('div', { class: 'ide-vazio' });
  private busca: HTMLElement | null = null;

  constructor(
    private readonly store: OfficeStore,
    private readonly world: HeadlessWorld,
    private readonly acoes: { abrirNoEditor?: (room: string) => void } = {},
  ) {
    const principal = el('div', { class: 'ide-principal' }, this.abasEl, this.corpo, this.rodape);
    const meio = el('div', { class: 'ide-meio' }, this.lado, el('div', { class: 'ide-divisor' }), principal);
    this.el = el('section', { class: 'ide', 'aria-label': tr('Projeto') }, this.cab, meio, this.boasVindas);
    world.onSelect(() => this.seguirSelecao());
    store.on('snapshot', () => {
      if (!this.atual) this.renderVazio();
      this.seguirSelecao();
    });
    document.addEventListener('keydown', (e) => this.teclas(e), true);
    document.addEventListener(EVENTO_ABRIR, (e) => void this.abrirCaminho((e as CustomEvent<PedidoAbrir>).detail));
    this.corpo.addEventListener('contextmenu', (e) => {
      if ((e.target as HTMLElement).closest('.cm-editor')) this.menuEditor(e);
    });
    quebraDeLinha.aoMudar((ligada) => this.aplicarQuebra(ligada));
    document.addEventListener('visibilitychange', () => {
      if (document.visibilityState === 'visible') void this.relerGit();
    });
    this.renderVazio();
  }

  // ---------------------------------------------------------------- seleção -> projeto

  private salas(): RoomInfo[] {
    return (this.store.snapshot?.rooms ?? []).filter((r) => !r.id.startsWith('demo'));
  }

  private seguirSelecao(): void {
    const sel = this.world.getSelection();
    let room: string | undefined;
    if (sel?.type === 'room') room = sel.id;
    else if (sel?.type === 'agent') room = this.store.agent(sel.id)?.roomId;
    if (room && this.salas().some((r) => r.id === room)) void this.abrirProjeto(room);
    else if (this.atual && !this.salas().some((r) => r.id === this.atual!.room)) this.fecharProjeto();
  }

  private sala(id: string): RoomInfo | undefined {
    return this.salas().find((r) => r.id === id);
  }

  private async abrirProjeto(room: string): Promise<void> {
    if (this.atual?.room === room) return;
    if (this.atual) this.esconderAbas(this.atual);
    let p = this.projetos.get(room);
    if (!p) {
      p = { room, painel: 'arquivos', abas: [], ativa: null, abertas: new Set(['']), pastas: new Map(), selecao: new Set(), ancora: null, ordem: [], git: null, gitJson: '', historico: null, commitAberto: null, arquivos: null };
      this.projetos.set(room, p);
    }
    this.atual = p;
    this.el.classList.add('com-projeto');
    this.renderCab();
    this.renderLado();
    this.renderAbas();
    void this.mostrarAba();
    void this.carregarPasta(p, '');
    await this.relerGit();
    if (!this.poll) this.poll = setInterval(() => void this.relerGit(), POLL_MS);
  }

  private fecharProjeto(): void {
    if (this.atual) this.esconderAbas(this.atual);
    this.atual = null;
    this.el.classList.remove('com-projeto');
    this.renderVazio();
  }

  private renderVazio(): void {
    const salas = this.salas();
    this.boasVindas.replaceChildren(
      el('div', { class: 'ide-vazio__titulo', text: tr('Escolha um projeto') }),
      el('p', { class: 'ide-vazio__texto', text: tr('Clique numa sala ou num agente na barra lateral para ver os arquivos, as alterações e o histórico do projeto.') }),
      el(
        'div',
        { class: 'ide-vazio__salas' },
        ...salas.map((r) =>
          el('button', { class: 'ide-vazio__sala', type: 'button', onclick: () => this.world.select({ type: 'room', id: r.id }) }, el('strong', { text: r.name }), el('span', { text: r.path.replace(/^\/home\/[^/]+/, '~') })),
        ),
      ),
    );
  }

  // ---------------------------------------------------------------- cabeçalho

  private renderCab(): void {
    const p = this.atual;
    if (!p) return;
    const sala = this.sala(p.room);
    const g = p.git;
    const branch = g?.repo ? (g.branch ?? (g.head ? tr('commit {0}', [g.head]) : tr('sem commits'))) : null;
    const sinc = g?.repo && (g.ahead || g.behind) ? ` ↑${g.ahead ?? 0} ↓${g.behind ?? 0}` : '';
    const painel = (id: Painel, rotulo: string, n?: number) =>
      el('button', { class: `ide-tab-lado${p.painel === id ? ' is-on' : ''}`, type: 'button', onclick: () => this.trocarPainel(id) }, rotulo, n ? el('span', { class: 'ide-contador', text: String(n) }) : null);
    const n = g?.repo ? g.changes.length : 0;
    trocar(this.cab, 
      el('div', { class: 'ide-cab__paineis' }, painel('arquivos', tr('Arquivos')), g?.repo ? painel('alteracoes', tr('Alterações'), n) : null, g?.repo ? painel('historico', tr('Histórico')) : null),
      el('div', { class: 'ide-cab__projeto' }, el('strong', { text: sala?.name ?? '' }), el('span', { class: 'ide-cab__pasta', text: (sala?.path ?? '').replace(/^\/home\/[^/]+/, '~') })),
      branch ? el('button', { class: 'ide-branch', type: 'button', title: tr('Branches e commits recentes'), onclick: () => this.trocarPainel('historico') }, icone(ICONE.branch, 'ide-branch__icone'), branch + sinc) : null,
      el(
        'div',
        { class: 'ide-cab__acoes' },
        el('button', { class: 'ide-btn', type: 'button', title: tr('Buscar arquivo (Ctrl+P)'), onclick: () => void this.abrirBusca() }, tr('Buscar arquivo'), el('kbd', { text: 'Ctrl P' })),
        el('button', { class: 'ide-btn', type: 'button', title: tr('Reler arquivos e git'), onclick: () => void this.recarregarTudo() }, icone(ICONE.reler)),
        this.acoes.abrirNoEditor && sala ? el('button', { class: 'ide-btn', type: 'button', title: tr('Abrir a pasta no Zed'), onclick: () => this.acoes.abrirNoEditor!(sala.id) }, 'Zed') : null,
      ),
    );
  }

  private trocarPainel(id: Painel): void {
    if (!this.atual) return;
    this.atual.painel = id;
    if (id === 'historico' && !this.atual.historico) void this.carregarHistorico();
    this.renderCab();
    this.renderLado();
  }

  // ---------------------------------------------------------------- painel da esquerda

  private renderLado(): void {
    const p = this.atual;
    if (!p) return;
    if (p.painel === 'arquivos') this.renderArvore(p);
    else if (p.painel === 'alteracoes') this.renderAlteracoes(p);
    else this.renderHistorico(p);
  }

  private mudancas(p: Projeto): Map<string, Change> {
    const m = new Map<string, Change>();
    if (p.git?.repo) for (const c of p.git.changes) m.set(c.path, c);
    return m;
  }

  private async carregarPasta(p: Projeto, dir: string): Promise<void> {
    try {
      const r = await ideApi.tree(p.room, dir);
      p.pastas.set(dir, r.entries);
    } catch (err) {
      p.pastas.set(dir, []);
      this.aviso((err as Error).message);
    }
    if (this.atual === p && p.painel === 'arquivos') this.renderArvore(p);
  }

  private renderArvore(p: Projeto): void {
    const mud = this.mudancas(p);
    const pastasMudadas = new Set<string>();
    for (const c of mud.keys()) {
      const partes = c.split('/');
      for (let i = 1; i < partes.length; i++) pastasMudadas.add(partes.slice(0, i).join('/'));
    }
    const linhas: HTMLElement[] = [];
    const ordem: string[] = [];
    const desenhar = (dir: string, nivel: number) => {
      const itens = p.pastas.get(dir);
      if (!itens) {
        linhas.push(el('div', { class: 'ide-arv__carregando', style: `--n:${nivel}`, text: '…' }));
        return;
      }
      for (const e of itens) {
        const aberta = e.type === 'dir' && p.abertas.has(e.path);
        const c = mud.get(e.path);
        ordem.push(e.path);
        const classe = ['ide-arv__item', `is-${e.type}`, e.heavy ? 'is-pesada' : '', e.ignored ? 'is-ignorado' : '', c ? `is-${c.kind}` : '', e.type === 'dir' && pastasMudadas.has(e.path) ? 'is-mudou' : '', p.ativa === `arquivo:${e.path}` ? 'is-ativa' : '', p.selecao.has(e.path) ? 'is-selecionado' : '']
          .filter(Boolean)
          .join(' ');
        linhas.push(
          el(
            'button',
            {
              class: classe,
              type: 'button',
              style: `--n:${nivel}`,
              title: e.path + (e.size !== undefined ? ` · ${tamanho(e.size)}` : ''),
              'data-path': e.path,
              // arrastar para fora (Slack, Nautilus...): só no app, que tem como entregar o arquivo de verdade
              draggable: ponte && e.type !== 'link' ? 'true' : undefined,
              ondragstart: (ev: DragEvent) => {
                ev.preventDefault();
                ponte?.arrastar(p.room, p.selecao.has(e.path) ? [...p.selecao] : [e.path]);
              },
              oncontextmenu: (ev: MouseEvent) => {
                ev.preventDefault();
                if (!p.selecao.has(e.path)) {
                  p.selecao = new Set([e.path]);
                  p.ancora = e.path;
                  this.renderArvore(p);
                }
                this.menuArquivos(p, [...p.selecao], ev.clientX, ev.clientY);
              },
              onclick: (ev: MouseEvent) => {
                // Ctrl+clique junta ou tira da seleção; Shift+clique seleciona o intervalo (sem abrir nada)
                if (ev.ctrlKey || ev.metaKey) {
                  if (p.selecao.has(e.path)) p.selecao.delete(e.path);
                  else p.selecao.add(e.path);
                  p.ancora = e.path;
                  this.renderArvore(p);
                  return;
                }
                if (ev.shiftKey && p.ancora) {
                  p.selecao = new Set(intervalo(p.ordem, p.ancora, e.path));
                  this.renderArvore(p);
                  return;
                }
                p.selecao = new Set([e.path]);
                p.ancora = e.path;
                if (e.type === 'dir') {
                  if (aberta) p.abertas.delete(e.path);
                  else {
                    p.abertas.add(e.path);
                    if (!p.pastas.has(e.path)) void this.carregarPasta(p, e.path);
                  }
                  this.renderArvore(p);
                } else if (e.type === 'file') {
                  this.abrirArquivo(e.path);
                  this.renderArvore(p);
                }
              },
            },
            icone(e.type === 'dir' ? iconeDaPasta(aberta) : iconeDoArquivo(e.name)),
            el('span', { class: 'ide-arv__nome', text: e.name }),
            c ? el('span', { class: 'ide-arv__letra', text: LETRA[c.kind] }) : null,
          ),
        );
        if (aberta) desenhar(e.path, nivel + 1);
      }
    };
    desenhar('', 0);
    // arquivos apagados não estão no disco: aparecem no fim da raiz para não sumirem da vista
    const apagados = [...mud.values()].filter((c) => c.kind === 'deleted');
    if (apagados.length) {
      linhas.push(el('div', { class: 'ide-arv__secao', text: tr('Apagados') }));
      for (const c of apagados) linhas.push(el('button', { class: 'ide-arv__item is-file is-deleted', type: 'button', style: '--n:0', onclick: () => this.abrirDiff(c) }, icone(iconeDoArquivo(c.path.split('/').pop() ?? c.path)), el('span', { class: 'ide-arv__nome', text: c.path }), el('span', { class: 'ide-arv__letra', text: 'D' })));
    }
    p.ordem = ordem;
    // redesenhar troca os botões: o foco volta para o mesmo item (Ctrl+C e as setas continuam valendo)
    const focado = (document.activeElement as HTMLElement | null)?.closest?.('.ide-arv__item')?.getAttribute('data-path');
    this.lado.replaceChildren(el('div', { class: 'ide-arv' }, ...linhas));
    if (focado != null) this.lado.querySelector<HTMLElement>(`.ide-arv__item[data-path="${CSS.escape(focado)}"]`)?.focus({ preventScroll: true });
  }

  private renderAlteracoes(p: Projeto): void {
    const g = p.git;
    if (!g?.repo) {
      this.lado.replaceChildren(el('div', { class: 'ide-lado__vazio', text: tr('Esta pasta não é um repositório git.') }));
      return;
    }
    if (!g.changes.length) {
      this.lado.replaceChildren(el('div', { class: 'ide-lado__vazio', text: tr('Nada mudou desde o último commit.') }));
      return;
    }
    const total = g.changes.reduce((s, c) => [s[0] + (c.added ?? 0), s[1] + (c.removed ?? 0)], [0, 0]);
    this.lado.replaceChildren(
      el('div', { class: 'ide-lado__resumo' }, tr('{0} arquivos', [g.changes.length]), el('span', { class: 'ide-mais', text: `+${total[0]}` }), el('span', { class: 'ide-menos', text: `−${total[1]}` })),
      el(
        'div',
        { class: 'ide-lista' },
        ...g.changes.map((c) => {
          const linha = this.linhaMudanca(c, () => this.abrirDiff(c), p.ativa === `diff:${c.path}`);
          if (c.kind !== 'deleted') {
            linha.dataset.path = c.path;
            linha.addEventListener('contextmenu', (ev) => {
              ev.preventDefault();
              this.menuArquivos(p, [c.path], ev.clientX, ev.clientY);
            });
            if (ponte) {
              linha.draggable = true;
              linha.addEventListener('dragstart', (ev) => {
                ev.preventDefault();
                ponte?.arrastar(p.room, [c.path]);
              });
            }
          }
          return linha;
        }),
      ),
    );
  }

  private linhaMudanca(c: Change, onclick: () => void, ativa: boolean): HTMLElement {
    const i = c.path.lastIndexOf('/');
    return el(
      'button',
      { class: `ide-mud is-${c.kind}${ativa ? ' is-ativa' : ''}`, type: 'button', title: c.orig ? `${c.orig} → ${c.path}` : c.path, onclick },
      el('span', { class: 'ide-mud__letra', text: LETRA[c.kind] }),
      el('span', { class: 'ide-mud__nome', text: c.path.slice(i + 1) }),
      el('span', { class: 'ide-mud__pasta', text: i > 0 ? c.path.slice(0, i) : '' }),
      c.added !== undefined ? el('span', { class: 'ide-mais', text: `+${c.added}` }) : null,
      c.removed !== undefined ? el('span', { class: 'ide-menos', text: `−${c.removed}` }) : null,
    );
  }

  private async carregarHistorico(): Promise<void> {
    const p = this.atual;
    if (!p) return;
    try {
      p.historico = await ideApi.branches(p.room);
    } catch (err) {
      this.aviso((err as Error).message);
      p.historico = { branches: [], commits: [] };
    }
    if (this.atual === p && p.painel === 'historico') this.renderHistorico(p);
  }

  private renderHistorico(p: Projeto): void {
    const h = p.historico;
    if (!h) {
      this.lado.replaceChildren(el('div', { class: 'ide-lado__vazio', text: '…' }));
      return;
    }
    const branches = el(
      'details',
      { class: 'ide-branches' },
      el('summary', {}, tr('Branches ({0})', [h.branches.length])),
      ...h.branches.map((b) => el('div', { class: `ide-branches__item${b.current ? ' is-atual' : ''}`, title: b.subject }, el('span', { class: 'ide-branches__nome', text: b.name }), el('span', { class: 'ide-branches__quando', text: quando(b.at) }))),
    );
    const commits = h.commits.map((c) => {
      const aberto = p.commitAberto?.sha === c.sha;
      return el(
        'div',
        { class: `ide-commit${aberto ? ' is-aberto' : ''}` },
        el(
          'button',
          { class: 'ide-commit__linha', type: 'button', title: `${c.short} · ${c.author}`, onclick: () => void this.alternarCommit(c.sha) },
          el('span', { class: 'ide-commit__msg', text: c.subject }),
          el('span', { class: 'ide-commit__meta', text: `${c.short} · ${c.author} · ${quando(c.at)}` }),
        ),
        aberto ? el('div', { class: 'ide-lista' }, ...p.commitAberto!.files.map((f) => this.linhaMudanca(f, () => this.abrirDiff(f, c.sha), p.ativa === `diff@${c.sha}:${f.path}`))) : null,
      );
    });
    this.lado.replaceChildren(el('div', { class: 'ide-hist' }, branches, el('div', { class: 'ide-lado__resumo', text: tr('Commits recentes') }), ...commits));
  }

  private async alternarCommit(sha: string): Promise<void> {
    const p = this.atual;
    if (!p) return;
    if (p.commitAberto?.sha === sha) p.commitAberto = null;
    else {
      try {
        p.commitAberto = await ideApi.commit(p.room, sha);
      } catch (err) {
        this.aviso((err as Error).message);
      }
    }
    this.renderHistorico(p);
  }

  // ---------------------------------------------------------------- abas

  private abrirArquivo(path: string, irPara?: [number, number]): void {
    const id = `arquivo:${path}`;
    const aberta = this.atual?.abas.find((a) => a.id === id);
    if (aberta && irPara) {
      if (aberta.vis?.irPara && !aberta.velha) aberta.vis.irPara(...irPara);
      else aberta.irPara = irPara;
    }
    this.abrirAba(aberta ?? { id, tipo: 'arquivo', path, titulo: path.split('/').pop() ?? path, irPara });
  }

  /**
   * Abre um caminho da sala: o projeto, as pastas até ele na árvore (selecionado, como o "revelar" do Zed) e, se for
   * arquivo, a aba dele na linha pedida. Se a sala não é a selecionada, seleciona (a IDE acompanha a seleção).
   */
  async abrirCaminho(pedido: PedidoAbrir): Promise<void> {
    const { room, path, tipo } = pedido;
    if (!this.salas().some((r) => r.id === room)) return;
    const sel = this.world.getSelection();
    const salaSel = sel?.type === 'room' ? sel.id : sel?.type === 'agent' ? this.store.agent(sel.id)?.roomId : undefined;
    if (salaSel !== room) this.world.select({ type: 'room', id: room });
    await this.abrirProjeto(room);
    const p = this.atual;
    if (!p || p.room !== room) return;
    const partes = path ? path.split('/') : [];
    const pastas = partes.slice(0, tipo === 'dir' ? partes.length : -1).map((_, i, a) => a.slice(0, i + 1).join('/'));
    for (const d of pastas) {
      p.abertas.add(d);
      if (!p.pastas.has(d)) await this.carregarPasta(p, d);
    }
    if (path) {
      p.selecao = new Set([path]);
      p.ancora = path;
    }
    if (p.painel !== 'arquivos') this.trocarPainel('arquivos');
    else this.renderArvore(p);
    if (tipo === 'file' && path) this.abrirArquivo(path, pedido.linha ? [pedido.linha, pedido.coluna ?? 1] : undefined);
    requestAnimationFrame(() => this.lado.querySelector<HTMLElement>(`.ide-arv__item[data-path="${CSS.escape(path)}"]`)?.scrollIntoView({ block: 'nearest' }));
  }

  private abrirDiff(c: Change, ref?: string): void {
    const nome = c.path.split('/').pop() ?? c.path;
    this.abrirAba({ id: ref ? `diff@${ref}:${c.path}` : `diff:${c.path}`, tipo: 'diff', path: c.path, ref, orig: c.orig, titulo: ref ? `${nome} @${ref.slice(0, 7)}` : `${nome} (${tr('alterações')})` });
  }

  private abrirAba(nova: Aba): void {
    const p = this.atual;
    if (!p) return;
    if (!p.abas.some((a) => a.id === nova.id)) {
      p.abas.push(nova);
      while (p.abas.length > MAX_ABAS) this.fecharAba(p.abas.find((a) => a.id !== nova.id)!.id);
    }
    p.ativa = nova.id;
    this.renderAbas();
    this.renderLado();
    void this.mostrarAba();
  }

  private fecharAba(id: string): void {
    const p = this.atual;
    if (!p) return;
    const i = p.abas.findIndex((a) => a.id === id);
    if (i < 0) return;
    const [a] = p.abas.splice(i, 1);
    a.vis?.destroy();
    a.el?.remove();
    if (p.ativa === id) p.ativa = p.abas[Math.min(i, p.abas.length - 1)]?.id ?? null;
    this.renderAbas();
    this.renderLado();
    void this.mostrarAba();
  }

  private esconderAbas(p: Projeto): void {
    for (const a of p.abas) if (a.el) a.el.hidden = true;
  }

  private renderAbas(): void {
    const p = this.atual;
    if (!p) return;
    trocar(this.abasEl, 
      ...p.abas.map((a) =>
        el(
          'div',
          { class: `ide-aba${p.ativa === a.id ? ' is-ativa' : ''}${a.tipo === 'diff' ? ' is-diff' : ''}`, role: 'tab', title: a.path, onclick: () => { p.ativa = a.id; this.renderAbas(); this.renderLado(); void this.mostrarAba(); }, onauxclick: (e: MouseEvent) => { if (e.button === 1) this.fecharAba(a.id); } },
          icone(iconeDoArquivo(a.path.split('/').pop() ?? a.path)),
          el('span', { class: 'ide-aba__nome', text: a.titulo }),
          el('button', { class: 'ide-aba__x', type: 'button', title: tr('Fechar'), onclick: (e: Event) => { e.stopPropagation(); this.fecharAba(a.id); } }, '×'),
        ),
      ),
      p.abas.some((a) => a.tipo === 'diff')
        ? el('button', { class: 'ide-btn ide-abas__modo', type: 'button', title: tr('Diff lado a lado ou numa coluna só'), onclick: () => this.trocarModoDiff() }, this.modoDiff === 'lado' ? tr('Lado a lado') : tr('Uma coluna'))
        : null,
    );
  }

  private trocarModoDiff(): void {
    this.modoDiff = this.modoDiff === 'lado' ? 'coluna' : 'lado';
    for (const p of this.projetos.values()) for (const a of p.abas) if (a.tipo === 'diff') a.velha = true;
    this.renderAbas();
    void this.mostrarAba();
  }

  private async mostrarAba(): Promise<void> {
    const p = this.atual;
    for (const proj of this.projetos.values()) for (const a of proj.abas) if (a.el) a.el.hidden = proj !== p || a.id !== p?.ativa;
    const a = p?.abas.find((x) => x.id === p.ativa);
    this.corpo.classList.toggle('is-vazio', !a);
    if (!p || !a) {
      this.rodape.replaceChildren();
      if (p) this.corpo.dataset.dica = tr('Abra um arquivo na árvore, uma alteração ou use Ctrl+P.');
      return;
    }
    if (!a.el) {
      a.el = el('div', { class: 'ide-vista' });
      this.corpo.append(a.el);
      await this.preencher(p, a);
    } else if (a.velha) await this.preencher(p, a);
    this.renderRodape(a);
  }

  private async preencher(p: Projeto, a: Aba): Promise<void> {
    const alvo = a.el!;
    a.velha = false;
    try {
      if (a.tipo === 'arquivo') {
        const f = await ideApi.file(p.room, a.path);
        if (f.kind === 'text') {
          a.linhas = f.text.split('\n').length;
          a.info = `${nomeDaLinguagem(a.path)} · ${tamanho(f.size)}`;
          if (a.vis?.atualizar) a.vis.atualizar(f.text);
          else {
            alvo.replaceChildren();
            a.vis = await criarVisualizador(alvo, a.path, f.text, (l, c) => {
              a.cursor = `${l}:${c}`;
              const el = this.rodape.querySelector('.ide-rodape__cursor');
              if (el && p.ativa === a.id) el.textContent = a.cursor;
            });
          }
          if (a.irPara && a.vis.irPara) {
            a.vis.irPara(...a.irPara);
            a.irPara = undefined;
          }
          // Marcas do git na margem: compara com o último commit quando o arquivo mudou.
          const mud = this.mudancas(p).get(a.path);
          if (!mud) a.vis.definirOriginal?.(null);
          else if (mud.kind === 'untracked' || mud.kind === 'added') a.vis.definirOriginal?.('');
          else {
            const d = await ideApi.diff(p.room, a.path, { orig: mud.orig }).catch(() => null);
            a.vis.definirOriginal?.(d?.kind === 'text' ? d.old : null);
          }
        } else {
          a.vis?.destroy();
          a.vis = undefined;
          a.info = tamanho(f.size);
          alvo.replaceChildren(
            f.kind === 'image'
              ? el('div', { class: 'ide-imagem' }, el('img', { src: ideApi.rawUrl(p.room, a.path), alt: a.path }))
              : el('div', { class: 'ide-aviso', text: f.kind === 'large' ? tr('Arquivo grande demais para mostrar ({0}).', [tamanho(f.size)]) : tr('Arquivo binário ({0}).', [tamanho(f.size)]) }),
          );
        }
      } else {
        const d = await ideApi.diff(p.room, a.path, { ref: a.ref, orig: a.orig });
        a.vis?.destroy();
        a.vis = undefined;
        alvo.replaceChildren();
        if (d.kind !== 'text') {
          alvo.append(el('div', { class: 'ide-aviso', text: d.kind === 'large' ? tr('Arquivo grande demais para comparar.') : tr('Arquivo binário: não dá para mostrar a diferença.') }));
          a.info = '';
        } else {
          const rotulo = el('div', { class: 'ide-diff__rotulos' }, el('span', { text: d.oldLabel }), el('span', { text: d.newLabel }));
          const area = el('div', { class: `ide-diff ide-diff--${this.modoDiff}` });
          alvo.append(this.modoDiff === 'lado' ? rotulo : el('span'), area);
          a.vis = await criarDiff(area, a.path, d.old, d.new, this.modoDiff);
          a.info = `${d.oldLabel} → ${d.newLabel} · ${nomeDaLinguagem(a.path)}`;
        }
      }
    } catch (err) {
      a.vis?.destroy();
      a.vis = undefined;
      alvo.replaceChildren(el('div', { class: 'ide-aviso', text: (err as Error).message }));
    }
  }

  private renderRodape(a: Aba): void {
    trocar(this.rodape, 
      el('span', { class: 'ide-rodape__caminho', text: a.path }),
      a.tipo === 'arquivo' ? el('span', { class: 'ide-rodape__cursor', text: a.cursor ?? '1:1' }) : null,
      a.linhas ? el('span', { text: tr('{0} linhas', [a.linhas]) }) : null,
      a.info ? el('span', { text: a.info }) : null,
      el('span', { class: 'ide-rodape__ro', text: tr('somente leitura') }),
      a.vis
        ? el(
            'button',
            {
              class: `ide-btn ide-rodape__quebra${quebraDeLinha.ligada ? ' is-ligado' : ''}`,
              type: 'button',
              'aria-pressed': String(quebraDeLinha.ligada),
              title: quebraDeLinha.ligada ? tr('Quebra de linha ligada (Alt+Z desliga)') : tr('Quebra de linha desligada (Alt+Z liga)'),
              onclick: () => quebraDeLinha.alternar(),
            },
            icone(ICONE.quebra),
          )
        : null,
    );
  }

  /** Liga ou desliga a quebra de linha nas abas abertas: arquivo muda na hora, diff é refeito. */
  private aplicarQuebra(ligada: boolean): void {
    for (const p of this.projetos.values())
      for (const a of p.abas) {
        if (a.tipo === 'arquivo') a.vis?.quebrar?.(ligada);
        else if (a.vis) a.velha = true;
      }
    void this.mostrarAba();
  }

  // ---------------------------------------------------------------- git ao vivo

  private async relerGit(): Promise<void> {
    const p = this.atual;
    if (!p || document.visibilityState !== 'visible') return;
    let g: GitStatus;
    try {
      g = await ideApi.git(p.room);
    } catch {
      return;
    }
    if (this.atual !== p) return;
    const json = JSON.stringify(g);
    if (json === p.gitJson) return;
    const primeira = !p.gitJson;
    p.git = g;
    p.gitJson = json;
    this.renderCab();
    this.renderLado();
    if (primeira) return;
    // algo mudou: a aba aberta (e as outras, quando forem abertas) relê; pastas abertas também
    for (const a of p.abas) if (!a.ref) a.velha = true;
    p.historico = null;
    p.arquivos = null;
    for (const dir of [...p.pastas.keys()]) if (dir === '' || p.abertas.has(dir)) void this.carregarPasta(p, dir);
    if (p.painel === 'historico') void this.carregarHistorico();
    void this.mostrarAba();
  }

  private async recarregarTudo(): Promise<void> {
    const p = this.atual;
    if (!p) return;
    p.gitJson = 'forçar';
    p.pastas.clear();
    await this.carregarPasta(p, '');
    for (const dir of p.abertas) if (dir) await this.carregarPasta(p, dir);
    await this.relerGit();
    for (const a of p.abas) a.velha = true;
    void this.mostrarAba();
  }

  // ---------------------------------------------------------------- busca rápida (Ctrl+P)

  private teclas(e: KeyboardEvent): void {
    if (!this.atual) return;
    // dentro de um terminal, Ctrl+P é do terminal
    const t = e.target as HTMLElement | null;
    if (t?.closest('.xterm, .ui-pty, .ui-term')) return;
    if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'p') {
      e.preventDefault();
      e.stopPropagation();
      void this.abrirBusca();
    } else if ((e.ctrlKey || e.metaKey) && e.code === 'KeyC' && t?.closest('.ide-arv, .ide-lista')) {
      // na árvore e nas Alterações: Ctrl+C copia o arquivo; com Alt, o caminho (e com Shift, o relativo), como no Zed
      const p = this.atual;
      const alvo = t.closest<HTMLElement>('[data-path]')?.dataset.path;
      // a seleção vale quando o item focado faz parte dela; senão, só o item focado
      const paths = p.painel === 'arquivos' && (alvo == null || p.selecao.has(alvo)) ? [...p.selecao] : alvo != null ? [alvo] : [];
      if (!paths.length) return;
      e.preventDefault();
      e.stopPropagation();
      if (e.altKey) void this.copiarCaminhos(p, paths, e.shiftKey);
      else if (!e.shiftKey) void this.copiarArquivos(p, paths);
    } else if ((e.ctrlKey || e.metaKey) && e.shiftKey && !e.altKey && e.code === 'Period' && t?.closest('.ide')) {
      // Ctrl+> (como o "adicionar ao contexto" do Zed): manda o trecho selecionado para o terminal da sessão
      e.preventDefault();
      e.stopPropagation();
      this.mencionarSelecao();
    } else if (e.altKey && !e.ctrlKey && !e.metaKey && !e.shiftKey && e.code === 'KeyZ') {
      // Alt+Z: quebra de linha, como no Zed com o teclado do VSCode
      e.preventDefault();
      e.stopPropagation();
      quebraDeLinha.alternar();
    }
  }

  private async abrirBusca(): Promise<void> {
    const p = this.atual;
    if (!p) return;
    this.busca?.remove();
    const input = el('input', { class: 'ide-busca__campo', type: 'text', placeholder: tr('Nome do arquivo…'), spellcheck: 'false', autocomplete: 'off' });
    const lista = el('div', { class: 'ide-busca__lista', role: 'listbox' });
    const caixa = el('div', { class: 'ide-busca' }, input, lista);
    const fundo = el('div', { class: 'ide-busca__fundo', onclick: (e: Event) => { if (e.target === fundo) fechar(); } }, caixa);
    this.busca = fundo;
    this.el.append(fundo);
    input.focus();
    const fechar = () => {
      fundo.remove();
      if (this.busca === fundo) this.busca = null;
    };
    if (!p.arquivos) {
      lista.replaceChildren(el('div', { class: 'ide-busca__vazio', text: '…' }));
      try {
        p.arquivos = (await ideApi.files(p.room)).files;
      } catch (err) {
        lista.replaceChildren(el('div', { class: 'ide-busca__vazio', text: (err as Error).message }));
        return;
      }
    }
    let sel = 0;
    let achados: string[] = [];
    const mud = this.mudancas(p);
    const desenhar = () => {
      const q = input.value.trim();
      achados = p
        .arquivos!.map((f) => [f, pontuar(f, q)] as const)
        .filter(([, s]) => s > 0)
        .sort((a, b) => b[1] - a[1])
        .slice(0, 60)
        .map(([f]) => f);
      sel = Math.min(sel, Math.max(0, achados.length - 1));
      lista.replaceChildren(
        ...(achados.length
          ? achados.map((f, i) => {
              const j = f.lastIndexOf('/');
              const c = mud.get(f);
              return el(
                'button',
                { class: `ide-busca__item${i === sel ? ' is-sel' : ''}${c ? ` is-${c.kind}` : ''}`, type: 'button', onclick: () => { fechar(); this.abrirArquivo(f); } },
                el('span', { class: 'ide-busca__nome', text: f.slice(j + 1) }),
                el('span', { class: 'ide-busca__pasta', text: j > 0 ? f.slice(0, j) : '' }),
              );
            })
          : [el('div', { class: 'ide-busca__vazio', text: tr('Nenhum arquivo com esse nome.') })]),
      );
      lista.children[sel]?.scrollIntoView({ block: 'nearest' });
    };
    input.addEventListener('input', () => {
      sel = 0;
      desenhar();
    });
    input.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        fechar();
      } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault();
        sel = Math.max(0, Math.min(achados.length - 1, sel + (e.key === 'ArrowDown' ? 1 : -1)));
        desenhar();
      } else if (e.key === 'Enter' && achados[sel]) {
        e.preventDefault();
        const f = achados[sel];
        fechar();
        this.abrirArquivo(f);
      }
    });
    desenhar();
  }

  // ---------------------------------------------------------------- avisos

  // ---------------------------------------------------------------- levar para outros programas (ide/fora.ts)

  private menuArquivos(p: Projeto, paths: string[], x: number, y: number): void {
    const um = paths.length === 1;
    const itens: (ItemMenu | '-')[] = [
      {
        rotulo: rotuloCopiar(paths.length),
        atalho: 'Ctrl+C',
        dica: ponte ? tr('Copia o arquivo para colar no Slack, no gerenciador de arquivos...') : tr('No navegador só dá para copiar o caminho; no app, copia o arquivo.'),
        acao: () => void this.copiarArquivos(p, paths),
      },
      { rotulo: tr('Copiar caminho'), atalho: 'Ctrl+Alt+C', acao: () => void this.copiarCaminhos(p, paths, false) },
      { rotulo: tr('Copiar caminho relativo'), atalho: 'Ctrl+Alt+Shift+C', acao: () => void this.copiarCaminhos(p, paths, true) },
    ];
    if (um) itens.push('-', { rotulo: tr('Mandar para o terminal'), dica: tr('Escreve @{0} no terminal interativo da sessão deste projeto', [paths[0]]), acao: () => this.mencionar(p, paths[0]) });
    if (ponte && um) itens.push({ rotulo: tr('Mostrar na pasta'), acao: () => void ponte?.mostrarNaPasta(p.room, paths[0]) });
    abrirMenu(this.el, x, y, itens);
  }

  /** Menção do arquivo (com as linhas, se houver) no terminal interativo da sessão do projeto. */
  private mencionar(p: Projeto, path: string, linhas?: [number, number]): void {
    if (!pedirMencao({ room: p.room, path, linhaIni: linhas?.[0], linhaFim: linhas?.[1] }))
      this.aviso(tr('Nenhum terminal interativo aberto neste projeto: abra um com Nova sessão ou Continuar conversa.'));
  }

  /** Trecho selecionado no editor (ou a linha do cursor) para o terminal. */
  private mencionarSelecao(): void {
    const p = this.atual;
    const a = p?.abas.find((x) => x.id === p.ativa);
    if (!p || !a || a.tipo !== 'arquivo' || !a.vis?.linhasSelecionadas) return this.aviso(tr('Abra um arquivo para mandar um trecho.'));
    this.mencionar(p, a.path, a.vis.linhasSelecionadas());
  }

  /** Botão direito no editor: mandar o trecho, copiar a referência (arquivo:linhas) ou o texto. */
  private menuEditor(ev: MouseEvent): void {
    const p = this.atual;
    const a = p?.abas.find((x) => x.id === p.ativa);
    if (!p || !a || a.tipo !== 'arquivo' || !a.vis?.linhasSelecionadas) return;
    ev.preventDefault();
    const [ini, fim] = a.vis.linhasSelecionadas();
    const ref = `${a.path}:${ini}${fim !== ini ? `-${fim}` : ''}`;
    const texto = getSelection()?.toString() ?? '';
    abrirMenu(this.el, ev.clientX, ev.clientY, [
      { rotulo: tr('Mandar para o terminal'), atalho: 'Ctrl+>', dica: tr('Escreve a menção do trecho no terminal interativo da sessão deste projeto'), acao: () => this.mencionar(p, a.path, [ini, fim]) },
      { rotulo: tr('Copiar referência'), dica: ref, acao: () => void navigator.clipboard.writeText(ref).then(() => this.nota(tr('Copiado: {0}', [ref]))) },
      '-',
      { rotulo: tr('Copiar'), atalho: 'Ctrl+C', desativado: !texto, acao: () => void navigator.clipboard.writeText(texto) },
    ]);
  }

  private async copiarArquivos(p: Projeto, paths: string[]): Promise<void> {
    if (!ponte) return this.copiarCaminhos(p, paths, false);
    const r = await ponte.copiarArquivos(p.room, paths).catch(() => ({ ok: false, n: 0 }));
    if (!r.ok) return this.aviso(tr('Não deu para copiar o arquivo.'));
    const nome = paths[0].split('/').pop() || paths[0];
    this.nota(paths.length > 1 ? tr('{0} itens copiados: cole no Slack ou no gerenciador de arquivos.', [paths.length]) : tr('{0} copiado: cole no Slack ou no gerenciador de arquivos.', [nome]));
  }

  private async copiarCaminhos(p: Projeto, paths: string[], relativo: boolean): Promise<void> {
    const raiz = this.sala(p.room)?.path ?? '';
    const texto = paths.map((x) => (relativo ? x || '.' : absoluto(raiz, x))).join('\n');
    try {
      await navigator.clipboard.writeText(texto);
      this.nota(paths.length > 1 ? tr('{0} caminhos copiados.', [paths.length]) : tr('Caminho copiado: {0}', [texto]));
    } catch {
      this.aviso(tr('Não deu para copiar o caminho.'));
    }
  }

  /** Aviso neutro e curto (o aviso() é para erros). */
  private nota(texto: string): void {
    const a = el('div', { class: 'ide-toast is-nota', role: 'status', text: texto });
    this.el.append(a);
    setTimeout(() => a.remove(), 2600);
  }

  private aviso(texto: string): void {
    const a = el('div', { class: 'ide-toast', text: texto });
    this.el.append(a);
    setTimeout(() => a.remove(), 4000);
  }
}
