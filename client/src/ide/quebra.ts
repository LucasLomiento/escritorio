// Quebra de linha automática do editor (ligada por padrão): guardada neste navegador e compartilhada entre a IDE
// (botão no rodapé, Alt+Z como no Zed com o teclado do VSCode) e as Configurações.
const CHAVE = 'escritorio:quebra-linha';

function ler(): boolean {
  try {
    return localStorage.getItem(CHAVE) !== '0';
  } catch {
    return true;
  }
}

let ligada = ler();
const ouvintes = new Set<(ligada: boolean) => void>();

export const quebraDeLinha = {
  get ligada(): boolean {
    return ligada;
  },
  definir(valor: boolean): void {
    if (valor === ligada) return;
    ligada = valor;
    try {
      localStorage.setItem(CHAVE, valor ? '1' : '0');
    } catch {
      /* sem armazenamento: vale só nesta sessão */
    }
    for (const f of ouvintes) f(valor);
  },
  alternar(): void {
    this.definir(!ligada);
  },
  /** Avisa a cada mudança; devolve a função que cancela. */
  aoMudar(f: (ligada: boolean) => void): () => void {
    ouvintes.add(f);
    return () => ouvintes.delete(f);
  },
};
