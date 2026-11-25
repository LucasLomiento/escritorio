// Ponte mínima entre a página do Escritório e a janela do app: levar arquivos da IDE para outros programas.
// A página só passa a sala e os caminhos relativos; quem resolve o caminho de verdade (e recusa o que estiver fora da
// pasta da sala) é o servidor, consultado pelo processo principal (main.cjs).
const { contextBridge, ipcRenderer, webUtils } = require('electron');

contextBridge.exposeInMainWorld('escritorioApp', {
  /** Arrasta os arquivos para fora da janela (Slack, Nautilus...). Chamar no dragstart, com o botão ainda apertado. */
  arrastar: (room, paths) => ipcRenderer.send('ide:arrastar', { room, paths }),
  /** Põe os arquivos na área de transferência (text/uri-list), para colar como arquivo em outro programa. */
  copiarArquivos: (room, paths) => ipcRenderer.invoke('ide:copiar', { room, paths }),
  /** Abre o gerenciador de arquivos com o item selecionado. */
  mostrarNaPasta: (room, path) => ipcRenderer.invoke('ide:mostrar', { room, path }),
  /** Caminho no disco de um arquivo solto na janela (vindo do Nautilus ou da árvore da IDE). */
  caminhoDoArquivo: (file) => {
    try {
      return webUtils.getPathForFile(file) || '';
    } catch {
      return '';
    }
  },
});
