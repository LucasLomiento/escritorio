// Ícones da interface em pixel art (mapas de pixels -> SVG com bordas nítidas), coerentes com o escritório.
// Cada '#' é um pixel pintado com currentColor; renderizados a 2 px de tela por pixel.
// Por padrão a interface usa a versão de traço (Lucide) de cada um, a mesma família de ícones da IDE (ICONES_DE_LINHA).
import l_overview from 'lucide-static/icons/scan.svg?raw';
import l_zoomIn from 'lucide-static/icons/zoom-in.svg?raw';
import l_zoomOut from 'lucide-static/icons/zoom-out.svg?raw';
import l_sidebar from 'lucide-static/icons/panel-left.svg?raw';
import l_feed from 'lucide-static/icons/panel-bottom.svg?raw';
import l_settings from 'lucide-static/icons/settings.svg?raw';
import l_help from 'lucide-static/icons/circle-help.svg?raw';
import l_maximize from 'lucide-static/icons/maximize-2.svg?raw';
import l_restore from 'lucide-static/icons/minimize-2.svg?raw';
import l_pencil from 'lucide-static/icons/pencil.svg?raw';
import l_close from 'lucide-static/icons/x.svg?raw';
import l_search from 'lucide-static/icons/search.svg?raw';
import l_copy from 'lucide-static/icons/copy.svg?raw';
import l_check from 'lucide-static/icons/check.svg?raw';
import l_follow from 'lucide-static/icons/locate.svg?raw';
import l_center from 'lucide-static/icons/crosshair.svg?raw';
import l_hand from 'lucide-static/icons/hand.svg?raw';
import l_warn from 'lucide-static/icons/triangle-alert.svg?raw';
import l_clock from 'lucide-static/icons/history.svg?raw';
import l_hourglass from 'lucide-static/icons/hourglass.svg?raw';
import l_terminal from 'lucide-static/icons/square-terminal.svg?raw';
import l_newAgent from 'lucide-static/icons/user-plus.svg?raw';
import l_delivery from 'lucide-static/icons/package.svg?raw';
import l_chevronLeft from 'lucide-static/icons/chevron-left.svg?raw';
import l_chevronRight from 'lucide-static/icons/chevron-right.svg?raw';
import l_mic from 'lucide-static/icons/mic.svg?raw';
import l_stopRec from 'lucide-static/icons/square.svg?raw';
import l_attach from 'lucide-static/icons/paperclip.svg?raw';
import l_lock from 'lucide-static/icons/lock.svg?raw';
import l_chevronDown from 'lucide-static/icons/chevron-down.svg?raw';
import l_chevronUp from 'lucide-static/icons/chevron-up.svg?raw';
import l_arrowDown from 'lucide-static/icons/arrow-down.svg?raw';
import l_city from 'lucide-static/icons/building-2.svg?raw';
import l_office from 'lucide-static/icons/building.svg?raw';

function pixelPaths(rows: readonly string[], palette: Readonly<Record<string, string>>): string {
  let out = '';
  for (const [ch, color] of Object.entries(palette)) {
    let d = '';
    rows.forEach((row, y) => {
      // Agrupa pixels consecutivos da linha num único retângulo.
      let x = 0;
      while (x < row.length) {
        if (row[x] !== ch) {
          x++;
          continue;
        }
        let run = 1;
        while (row[x + run] === ch) run++;
        d += `M${x} ${y}h${run}v1h-${run}z`;
        x += run;
      }
    });
    if (d) out += `<path fill="${color}" d="${d}"/>`;
  }
  return out;
}

export function pixelIcon(rows: readonly string[], palette: Readonly<Record<string, string>> = { '#': 'currentColor' }, cls = 'ui-px-icon'): string {
  const h = rows.length;
  const w = Math.max(...rows.map((r) => r.length));
  return `<svg class="${cls}" width="${w * 2}" height="${h * 2}" viewBox="0 0 ${w} ${h}" shape-rendering="crispEdges" aria-hidden="true" focusable="false">${pixelPaths(rows, palette)}</svg>`;
}

const PIXEL = {
  overview: pixelIcon([
    '###....###',
    '#........#',
    '#........#',
    '...####...',
    '...#..#...',
    '...#..#...',
    '...####...',
    '#........#',
    '#........#',
    '###....###',
  ]),
  zoomIn: pixelIcon([
    '..........',
    '....##....',
    '....##....',
    '....##....',
    '.########.',
    '.########.',
    '....##....',
    '....##....',
    '....##....',
    '..........',
  ]),
  zoomOut: pixelIcon([
    '..........',
    '..........',
    '..........',
    '..........',
    '.########.',
    '.########.',
    '..........',
    '..........',
    '..........',
    '..........',
  ]),
  sidebar: pixelIcon([
    '##########',
    '#..#.....#',
    '#..#.....#',
    '#..#.....#',
    '#..#.....#',
    '#..#.....#',
    '#..#.....#',
    '#..#.....#',
    '#..#.....#',
    '##########',
  ]),
  feed: pixelIcon([
    '##########',
    '#........#',
    '#........#',
    '#........#',
    '##########',
    '#.##.###.#',
    '#........#',
    '#.##.##..#',
    '#........#',
    '##########',
  ]),
  settings: pixelIcon([
    '....##....',
    '.#.####.#.',
    '..######..',
    '.###..###.',
    '####..####',
    '####..####',
    '.###..###.',
    '..######..',
    '.#.####.#.',
    '....##....',
  ]),
  help: pixelIcon([
    '..######..',
    '.##....##.',
    '.##....##.',
    '......##..',
    '.....##...',
    '....##....',
    '....##....',
    '..........',
    '....##....',
    '....##....',
  ]),
  maximize: pixelIcon([
    '..........',
    '.####.....',
    '.##.......',
    '.#.#......',
    '.#........',
    '........#.',
    '......#.#.',
    '.......##.',
    '.....####.',
    '..........',
  ]),
  restore: pixelIcon([
    '..........',
    '...#......',
    '...#......',
    '.###......',
    '..........',
    '..........',
    '......###.',
    '......#...',
    '......#...',
    '..........',
  ]),
  pencil: pixelIcon([
    '.......##.',
    '......#..#',
    '.....#..#.',
    '....#..#..',
    '...#..#...',
    '..#..#....',
    '.#..#.....',
    '.#.#......',
    '.##.......',
    '..........',
  ]),
  close: pixelIcon([
    '..........',
    '.##....##.',
    '.###..###.',
    '..######..',
    '...####...',
    '...####...',
    '..######..',
    '.###..###.',
    '.##....##.',
    '..........',
  ]),
  search: pixelIcon([
    '.####.....',
    '#....#....',
    '#....#....',
    '#....#....',
    '#....#....',
    '.####.....',
    '.....##...',
    '......##..',
    '.......##.',
    '........#.',
  ]),
  copy: pixelIcon([
    '...#######',
    '...#.....#',
    '...#.....#',
    '#######..#',
    '#.....#..#',
    '#.....#..#',
    '#.....####',
    '#.....#...',
    '#.....#...',
    '#######...',
  ]),
  check: pixelIcon([
    '..........',
    '.........#',
    '........##',
    '.......##.',
    '#.....##..',
    '##...##...',
    '.##.##....',
    '..###.....',
    '...#......',
    '..........',
  ]),
  follow: pixelIcon([
    '....##....',
    '....##....',
    '..######..',
    '.#......#.',
    '##..##..##',
    '##..##..##',
    '.#......#.',
    '..######..',
    '....##....',
    '....##....',
  ]),
  center: pixelIcon([
    '###....###',
    '#........#',
    '#........#',
    '....##....',
    '...####...',
    '...####...',
    '....##....',
    '#........#',
    '#........#',
    '###....###',
  ]),
  hand: pixelIcon([
    '...#.#....',
    '..#.#.#...',
    '..#.#.#.#.',
    '..#.#.#.#.',
    '..#######.',
    '#.#######.',
    '##.######.',
    '.########.',
    '..######..',
    '...####...',
  ]),
  warn: pixelIcon([
    '....##....',
    '...####...',
    '...#..#...',
    '..##..##..',
    '..##..##..',
    '.###..###.',
    '.########.',
    '####..####',
    '##########',
    '..........',
  ]),
  clock: pixelIcon([
    '..######..',
    '.#......#.',
    '#....#...#',
    '#....#...#',
    '#....###.#',
    '#........#',
    '#........#',
    '.#......#.',
    '..######..',
    '..........',
  ]),
  // Ampulheta (esperando o shell): moldura na cor do texto e areia âmbar caindo.
  hourglass: pixelIcon(
    [
      '#########',
      '.#sssss#.',
      '.#sssss#.',
      '..#sss#..',
      '...#s#...',
      '...#s#...',
      '..#.s.#..',
      '.#..s..#.',
      '.#.sss.#.',
      '#########',
    ],
    { '#': 'currentColor', s: '#f7c76b' },
  ),
  // Janela de terminal com o prompt ">_".
  terminal: pixelIcon([
    '##########',
    '#........#',
    '#.#......#',
    '#..#.....#',
    '#...#....#',
    '#..#.....#',
    '#.#..###.#',
    '#........#',
    '##########',
  ]),
  /** Pessoa com um +: novo agente (o + sozinho já é o "aproximar" da câmera). */
  newAgent: pixelIcon(['..##......', '.####.....', '.####...#.', '..##...###', '........#.', '.####.....', '######....', '######....']),
  delivery: pixelIcon(['...####...', '..#....#..', '.#......#.', '##########', '#....#...#', '#...###..#', '#....#...#', '#........#', '##########']),
  chevronLeft: pixelIcon(['....##', '...##.', '..##..', '.##...', '..##..', '...##.', '....##']),
  chevronRight: pixelIcon(['##....', '.##...', '..##..', '...##.', '..##..', '.##...', '##....']),
  mic: pixelIcon(['...##...', '..####..', '..####..', '..####..', '#.####.#', '#..##..#', '.#....#.', '..####..', '...##...', '..####..']),
  stopRec: pixelIcon(['........', '.######.', '.######.', '.######.', '.######.', '.######.', '.######.', '........']),
  attach: pixelIcon(['...###..', '..#...#.', '..#.#.#.', '..#.#.#.', '..#.#.#.', '..#.#.#.', '..#...#.', '...###..']),
  lock: pixelIcon(['..####..', '.##..##.', '.#....#.', '.#....#.', '########', '###..###', '###..###', '########', '########']),
  chevronDown: pixelIcon(['#......#', '##....##', '.##..##.', '..####..', '...##...']),
  chevronUp: pixelIcon(['...##...', '..####..', '.##..##.', '##....##', '#......#']),
  arrowDown: pixelIcon(['...##...', '...##...', '...##...', '#######.', '.#####..', '..###...', '...#....'].map((r) => r.padEnd(8, '.'))),
  /** Cidade do Escritório World (botão Mundo): prédios de alturas diferentes. */
  city: pixelIcon(['......##..', '..##..##..', '..##.####.', '####.#..#.', '#..#.####.', '####.#..#.', '#..#.####.', '####.#..#.', '##########']),
  /** O escritório (botão de volta da cidade): um prédio com porta. */
  office: pixelIcon(['..######..', '..#.##.#..', '..######..', '..#.##.#..', '..######..', '..#.##.#..', '..##..##..', '..##..##..', '##########']),
} as const;

/** Ícone de traço (Lucide, ISC) no tamanho e no traço dos da IDE; mantém a classe ui-px-icon por causa das regras de tamanho. */
export function linha(svg: string): string {
  return svg
    .replace(/<!--[\s\S]*?-->\s*/, '')
    .replace(/class="[^"]*"/, 'class="ui-px-icon ui-ico-linha" aria-hidden="true" focusable="false"')
    .replace(/width="24"/, 'width="16"')
    .replace(/height="24"/, 'height="16"')
    .replace(/stroke-width="2"/, 'stroke-width="1.75"')
    .replace(/\s+/g, ' ')
    .trim();
}

const LINHA: Record<keyof typeof PIXEL, string> = {
  overview: linha(l_overview),
  zoomIn: linha(l_zoomIn),
  zoomOut: linha(l_zoomOut),
  sidebar: linha(l_sidebar),
  feed: linha(l_feed),
  settings: linha(l_settings),
  help: linha(l_help),
  maximize: linha(l_maximize),
  restore: linha(l_restore),
  pencil: linha(l_pencil),
  close: linha(l_close),
  search: linha(l_search),
  copy: linha(l_copy),
  check: linha(l_check),
  follow: linha(l_follow),
  center: linha(l_center),
  hand: linha(l_hand),
  warn: linha(l_warn),
  clock: linha(l_clock),
  hourglass: linha(l_hourglass),
  terminal: linha(l_terminal),
  newAgent: linha(l_newAgent),
  delivery: linha(l_delivery),
  chevronLeft: linha(l_chevronLeft),
  chevronRight: linha(l_chevronRight),
  mic: linha(l_mic),
  stopRec: linha(l_stopRec),
  attach: linha(l_attach),
  lock: linha(l_lock),
  chevronDown: linha(l_chevronDown),
  chevronUp: linha(l_chevronUp),
  arrowDown: linha(l_arrowDown),
  city: linha(l_city),
  office: linha(l_office),
};

/** Visual da interface (item V7 da revisão de design): ícones de traço como os da IDE; false volta aos de pixel. */
export const ICONES_DE_LINHA = true;
export const ICONS: Record<keyof typeof PIXEL, string> = ICONES_DE_LINHA ? LINHA : PIXEL;

export type IconKey = keyof typeof PIXEL;

/** Marca do Escritório em pixels (usada quando /assets/brand/logo-mark.png não existe): prédio com janelas acesas. */
export const FALLBACK_MARK = pixelIcon(
  [
    '.....######.....',
    '.....#rrrr#.....',
    '..############..',
    '..#llllllllll#..',
    '..#lwwlwwlbbl#..',
    '..#lwwlwwlbbl#..',
    '..#llllllllll#..',
    '..#lbblwwlwwl#..',
    '..#lbblwwlwwl#..',
    '..#llllllllll#..',
    '..#lwwlddlbbl#..',
    '..#lwwlddlbbl#..',
    '..#llllddllll#..',
    '################',
  ],
  { '#': '#2b3550', l: '#dfe6f2', r: '#ff8a5b', w: '#ffd36b', b: '#7cc8ff', d: '#3a4566' },
  'ui-px-icon ui-mark',
);

/**
 * Logotipo "Escritório" em pixels (a Pixelify Sans não fica nítida nesse tamanho).
 * c = letras (creme), t = acento (âmbar), s = sombra de 1 px.
 */
export const WORDMARK_ROWS = [
  'cccc................c..c....t.......c.....',
  'csss................s..c...ts.......s.....',
  'c.....ccc..ccc.c.cc.c.ccc..cc..c.cc.c..cc.',
  'ccc..csss.csss.ccss.c.scs.cssc.ccss.c.cssc',
  'css..scc..c....cs...c..c..c..c.cs...c.c..c',
  'c.....ssc.c....c....c..c..c..c.c....c.c..c',
  'cccc.cccs.sccc.c....c..sc.sccs.c....c.sccs',
  'ssss.sss...sss.s....s...s..ss..s....s..ss.',
] as const;

export const WORDMARK = pixelIcon(WORDMARK_ROWS, { s: 'rgba(6, 8, 14, 0.62)', c: '#f4f1ea', t: '#fac665' }, 'ui-wordmark');
