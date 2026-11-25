// Pedido para abrir um caminho na IDE do centro, vindo de fora dela (ex.: clique num caminho no terminal interativo,
// ui/ptylinks.ts). Um evento no document, para o terminal não precisar conhecer a IDE.
export interface PedidoAbrir {
  room: string;
  /** Relativo à pasta da sala ('' = a própria pasta). */
  path: string;
  tipo: 'file' | 'dir';
  linha?: number;
  coluna?: number;
}

export const EVENTO_ABRIR = 'escritorio:abrir-na-ide';

export function pedirAbertura(pedido: PedidoAbrir): void {
  document.dispatchEvent(new CustomEvent<PedidoAbrir>(EVENTO_ABRIR, { detail: pedido }));
}

/** Mandar um trecho do editor para o terminal interativo da sessão do projeto (ex.: @src/app.ts#L12-20). */
export interface PedidoMencao {
  room: string;
  /** Relativo à pasta da sala. */
  path: string;
  linhaIni?: number;
  linhaFim?: number;
  /** Quem atende marca true; se ninguém marcar, a IDE avisa que não há terminal aberto no projeto. */
  atendido?: boolean;
}

export const EVENTO_MENCIONAR = 'escritorio:mencionar';

/** Devolve true se algum terminal pegou o pedido. */
export function pedirMencao(pedido: PedidoMencao): boolean {
  const detail = { ...pedido, atendido: false };
  document.dispatchEvent(new CustomEvent<PedidoMencao>(EVENTO_MENCIONAR, { detail }));
  return detail.atendido;
}

/** Como o Claude Code entende uma menção de arquivo com linhas (o mesmo formato da extensão do VS Code). */
export function textoDaMencao(caminho: string, linhaIni?: number, linhaFim?: number): string {
  const c = /\s/.test(caminho) ? `"${caminho}"` : caminho;
  if (!linhaIni) return `@${c}`;
  return `@${c}#L${linhaIni}${linhaFim && linhaFim !== linhaIni ? `-${linhaFim}` : ''}`;
}
