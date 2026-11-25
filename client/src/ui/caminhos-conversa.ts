// Caminhos clicáveis na conversa (Tudo / Só prompts / Sem ferramentas): como no terminal interativo, um caminho de
// arquivo ou pasta do projeto vira link ao passar o mouse e abre na IDE do centro. Não mexe no texto da conversa
// (a busca usa as posições dele): o sublinhado é um destaque do navegador (CSS Custom Highlight) sobre o trecho.
import { alvoDe, candidatos, tipoNaSala, type Alvo, type ContextoCaminhos } from './ptylinks';

const DESTAQUE = 'escritorio-caminho';

type Achado = { range: Range; ctx: ContextoCaminhos; alvo: Alvo; tipo: 'file' | 'dir' };

/** Texto e posição sob o ponteiro (nada se não for texto dentro da área). */
function textoNoPonto(area: HTMLElement, x: number, y: number): { no: Text; offset: number } | null {
  const d = document as Document & { caretPositionFromPoint?: (x: number, y: number) => { offsetNode: Node; offset: number } | null };
  let no: Node | null = null;
  let offset = 0;
  const pos = d.caretPositionFromPoint?.(x, y);
  if (pos) {
    no = pos.offsetNode;
    offset = pos.offset;
  } else {
    const r = document.caretRangeFromPoint?.(x, y);
    if (r) {
      no = r.startContainer;
      offset = r.startOffset;
    }
  }
  if (!no || no.nodeType !== Node.TEXT_NODE || !area.contains(no)) return null;
  return { no: no as Text, offset };
}

const sobre = (range: Range, x: number, y: number) =>
  [...range.getClientRects()].some((r) => x >= r.left - 1 && x <= r.right + 1 && y >= r.top - 1 && y <= r.bottom + 1);

export function ligarCaminhosNaConversa(
  area: HTMLElement,
  contexto: () => ContextoCaminhos | null,
  abrir: (ctx: ContextoCaminhos, alvo: Alvo, tipo: 'file' | 'dir') => void,
): void {
  let atual: Achado | null = null;
  let pedido = 0;
  let quadro = 0;
  const temDestaque = typeof Highlight === 'function' && 'highlights' in CSS;

  const limpar = () => {
    atual = null;
    if (temDestaque) CSS.highlights.delete(DESTAQUE);
    area.classList.remove('tem-caminho');
  };

  const examinar = (x: number, y: number) => {
    const ctx = contexto();
    const p = ctx ? textoNoPonto(area, x, y) : null;
    if (!ctx || !p) return limpar();
    const c = candidatos(p.no.data).find((k) => p.offset >= k.inicio && p.offset <= k.fim);
    if (!c) return limpar();
    if (atual && atual.range.startContainer === p.no && atual.range.startOffset === c.inicio && sobre(atual.range, x, y)) return;
    const range = document.createRange();
    range.setStart(p.no, c.inicio);
    range.setEnd(p.no, c.fim);
    // o ponto de texto mais próximo também aparece no vazio depois do fim da linha: só vale em cima do caminho
    if (!sobre(range, x, y)) return limpar();
    const alvo = alvoDe(c.texto, ctx);
    if (!alvo) return limpar();
    const n = ++pedido;
    void tipoNaSala(ctx.room, alvo.rel).then((tipo) => {
      if (n !== pedido) return;
      if (!tipo) return limpar();
      atual = { range, ctx, alvo, tipo };
      if (temDestaque) CSS.highlights.set(DESTAQUE, new Highlight(range));
      area.classList.add('tem-caminho');
    });
  };

  area.addEventListener('mousemove', (e) => {
    cancelAnimationFrame(quadro);
    const { clientX: x, clientY: y } = e;
    quadro = requestAnimationFrame(() => examinar(x, y));
  });
  const parar = () => {
    cancelAnimationFrame(quadro);
    pedido++;
    limpar();
  };
  area.addEventListener('mouseleave', parar);
  area.addEventListener('scroll', parar, { passive: true });
  area.addEventListener(
    'click',
    (e) => {
      if (!atual || e.button !== 0) return;
      // arrastando para selecionar texto: não é clique no link
      const sel = getSelection();
      if (sel && !sel.isCollapsed) return;
      if (!atual.range.startContainer.isConnected || !sobre(atual.range, e.clientX, e.clientY)) return;
      e.preventDefault();
      e.stopPropagation();
      abrir(atual.ctx, atual.alvo, atual.tipo);
    },
    true,
  );
}
