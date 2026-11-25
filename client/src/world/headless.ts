// O "mundo" sem desenho: o Escritório não tem mais a vista de cima do prédio, mas a interface (barra lateral, gaveta,
// atalhos) continua conversando com um WorldApi. Este guarda só a seleção e avisa quem ouve; câmera, zoom, sons e
// vida social não existem aqui. A área livre entre os painéis (setViewInsets) é repassada a quem quiser (a IDE).
import { DEFAULT_WORLD_OPTIONS, type Selection, type ViewInsets, type WorldApi, type WorldOptions } from './api';

export interface HeadlessWorld extends WorldApi {
  onInsets(cb: (insets: ViewInsets) => void): () => void;
}

export function createHeadlessWorld(): HeadlessWorld {
  let selection: Selection = null;
  let options: WorldOptions = { ...DEFAULT_WORLD_OPTIONS };
  let insets: ViewInsets = { top: 0, right: 0, bottom: 0, left: 0 };
  const onSel = new Set<(sel: Selection) => void>();
  const onIns = new Set<(i: ViewInsets) => void>();
  const same = (a: Selection, b: Selection) => (a === null || b === null ? a === b : a.type === b.type && a.id === b.id);

  return {
    select(sel) {
      if (same(sel, selection)) return;
      selection = sel;
      for (const cb of onSel) cb(sel);
    },
    getSelection: () => selection,
    onSelect(cb) {
      onSel.add(cb);
      return () => void onSel.delete(cb);
    },
    onHover: () => () => {},
    focusAgent() {},
    focusRoom() {},
    overview() {},
    zoomBy() {},
    getOptions: () => options,
    setOptions(o) {
      options = { ...options, ...o };
    },
    screenPositionOf: () => null,
    setViewInsets(i) {
      insets = { ...insets, ...i };
      for (const cb of onIns) cb(insets);
    },
    onInsets(cb) {
      onIns.add(cb);
      cb(insets);
      return () => void onIns.delete(cb);
    },
    destroy() {
      onSel.clear();
      onIns.clear();
    },
  };
}
