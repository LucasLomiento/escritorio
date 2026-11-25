// Levar arquivos da IDE para outros programas sem abrir o gerenciador de arquivos: arrastar para fora da janela
// (Slack, Nautilus...), copiar o arquivo para colar lá, copiar o caminho e mostrar na pasta. Nada disso grava no
// projeto: a IDE continua só lendo.
//
// Arrastar e copiar o arquivo em si só existem no app (janela própria, app/preload.cjs): a página passa a sala e os
// caminhos relativos e o processo principal pergunta ao servidor o caminho de verdade, que recusa o que estiver fora da
// pasta da sala. No navegador, "Copiar" copia o caminho.
import { tr } from '../../../shared/i18n';

interface PonteApp {
  arrastar(room: string, paths: string[]): void;
  copiarArquivos(room: string, paths: string[]): Promise<{ ok: boolean; n?: number }>;
  mostrarNaPasta(room: string, path: string): Promise<boolean>;
  caminhoDoArquivo?(file: File): string;
}

/** A ponte do app (null no navegador). */
export const ponte: PonteApp | null = (globalThis as { escritorioApp?: PonteApp }).escritorioApp ?? null;

/** Caminho absoluto de um item da sala (para copiar como texto). */
export function absoluto(raiz: string, rel: string): string {
  const r = raiz.replace(/\/+$/, '');
  return rel ? `${r}/${rel}` : r;
}

/** Itens de uma seleção feita com Shift+clique: tudo entre a âncora e o alvo, na ordem em que aparecem na árvore. */
export function intervalo(ordem: readonly string[], ancora: string, alvo: string): string[] {
  const a = ordem.indexOf(ancora);
  const b = ordem.indexOf(alvo);
  if (a < 0 || b < 0) return [alvo];
  return ordem.slice(Math.min(a, b), Math.max(a, b) + 1);
}

export interface ItemMenu {
  rotulo: string;
  atalho?: string;
  acao: () => void;
  desativado?: boolean;
  dica?: string;
}

let aberto: { el: HTMLElement; fechar: () => void } | null = null;

export function fecharMenu(): void {
  aberto?.fechar();
}

/** Menu de contexto no estilo do Zed, dentro de `onde` (para herdar as cores do tema). */
export function abrirMenu(onde: HTMLElement, x: number, y: number, itens: (ItemMenu | '-')[]): void {
  fecharMenu();
  const menu = document.createElement('div');
  menu.className = 'ide-menu';
  menu.setAttribute('role', 'menu');
  const botoes: HTMLButtonElement[] = [];
  for (const it of itens) {
    if (it === '-') {
      const sep = document.createElement('div');
      sep.className = 'ide-menu__sep';
      sep.setAttribute('role', 'separator');
      menu.append(sep);
      continue;
    }
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'ide-menu__item';
    b.setAttribute('role', 'menuitem');
    b.disabled = Boolean(it.desativado);
    if (it.dica) b.title = it.dica;
    const rot = document.createElement('span');
    rot.textContent = it.rotulo;
    b.append(rot);
    if (it.atalho) {
      const k = document.createElement('kbd');
      k.textContent = it.atalho;
      b.append(k);
    }
    b.addEventListener('click', () => {
      fechar();
      it.acao();
    });
    botoes.push(b);
    menu.append(b);
  }
  menu.style.left = `${x}px`;
  menu.style.top = `${y}px`;
  onde.append(menu);
  // dentro da tela: abre para a esquerda/para cima quando não cabe
  const r = menu.getBoundingClientRect();
  if (r.right > innerWidth - 4) menu.style.left = `${Math.max(4, x - r.width)}px`;
  if (r.bottom > innerHeight - 4) menu.style.top = `${Math.max(4, y - r.height)}px`;

  const foraDele = (e: Event) => {
    if (!menu.contains(e.target as Node)) fechar();
  };
  const teclas = (e: KeyboardEvent) => {
    const ativos = botoes.filter((b) => !b.disabled);
    const i = ativos.indexOf(document.activeElement as HTMLButtonElement);
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      fechar();
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      e.stopPropagation();
      const n = ativos.length;
      if (n) ativos[(i + (e.key === 'ArrowDown' ? 1 : n - 1) + n) % n].focus();
    }
  };
  function fechar() {
    if (aberto?.el !== menu) return;
    aberto = null;
    menu.remove();
    document.removeEventListener('pointerdown', foraDele, true);
    document.removeEventListener('keydown', teclas, true);
    removeEventListener('blur', fechar);
    removeEventListener('resize', fechar);
    document.removeEventListener('scroll', fechar, true);
  }
  document.addEventListener('pointerdown', foraDele, true);
  document.addEventListener('keydown', teclas, true);
  addEventListener('blur', fechar);
  addEventListener('resize', fechar);
  document.addEventListener('scroll', fechar, true);
  aberto = { el: menu, fechar };
  botoes.find((b) => !b.disabled)?.focus({ preventScroll: true });
}

/** Rótulo do "Copiar" conforme a seleção. */
export function rotuloCopiar(n: number): string {
  return n > 1 ? tr('Copiar {0} itens', [n]) : tr('Copiar');
}
