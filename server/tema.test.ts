import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import { tempDir } from './test/fixtures';
import { cor, temaDoTerminal } from './tema';

const casas: { cleanup(): void }[] = [];
function casa(arquivos: Record<string, string>): string {
  const t = tempDir();
  casas.push(t);
  for (const [rel, texto] of Object.entries(arquivos)) {
    const p = join(t.dir, rel);
    mkdirSync(dirname(p), { recursive: true });
    writeFileSync(p, texto);
  }
  return t.dir;
}
afterEach(() => {
  while (casas.length) casas.pop()!.cleanup();
});

describe('cores do terminal de quem usa o app', () => {
  it('entende as formas de cor dos arquivos', () => {
    expect(cor('#1E1E2E')).toBe('#1e1e2e');
    expect(cor('1e1e2e')).toBe('#1e1e2e');
    expect(cor("'0x1e1e2e'")).toBe('#1e1e2e');
    expect(cor('35,38,39')).toBe('#232627');
    expect(cor('azul')).toBeUndefined();
  });

  it('o tema do Omarchy vem primeiro', () => {
    const h = casa({
      '.local/state/omarchy/current/theme/foot.ini': '[colors-dark]\nforeground=fafcfb\nbackground=0c0b0c\nregular1=c38b7b\n',
      '.config/kitty/kitty.conf': 'foreground #ffffff\nbackground #000000\n',
    });
    expect(temaDoTerminal(h, {})).toMatchObject({ foreground: '#fafcfb', background: '#0c0b0c', red: '#c38b7b' });
  });

  it('kitty, com o tema incluído', () => {
    const h = casa({
      '.config/kitty/kitty.conf': 'include current-theme.conf\nbackground #101010\n',
      '.config/kitty/current-theme.conf': 'foreground #cdd6f4\nbackground #1e1e2e\ncolor1 #f38ba8\ncolor9 #f38ba9\nselection_background #585b70\n',
    });
    expect(temaDoTerminal(h, {})).toMatchObject({ foreground: '#cdd6f4', background: '#101010', red: '#f38ba8', brightRed: '#f38ba9', selectionBackground: '#585b70' });
  });

  it('alacritty, com import', () => {
    const h = casa({
      '.config/alacritty/alacritty.toml': '[general]\nimport = ["~/.config/alacritty/tema.toml"]\n',
      '.config/alacritty/tema.toml': '[colors.primary]\nbackground = "#24273a"\nforeground = "0xcad3f5"\n[colors.normal]\ngreen = "#a6da95"\n[colors.bright]\ngreen = "#a6da96"\n',
    });
    expect(temaDoTerminal(h, {})).toMatchObject({ background: '#24273a', foreground: '#cad3f5', green: '#a6da95', brightGreen: '#a6da96' });
  });

  it('ghostty, com tema por nome e a paleta', () => {
    const h = casa({
      '.config/ghostty/config': 'theme = meu-tema\nbackground = 222222\npalette = 4=#89b4fa\n',
      '.config/ghostty/themes/meu-tema': 'foreground = #eeeeee\nbackground = #111111\npalette = 2=#a6e3a1\n',
    });
    expect(temaDoTerminal(h, {})).toMatchObject({ foreground: '#eeeeee', background: '#222222', green: '#a6e3a1', blue: '#89b4fa' });
  });

  it('konsole: o esquema do perfil padrão', () => {
    const h = casa({
      '.config/konsolerc': '[Desktop Entry]\nDefaultProfile=Meu.profile\n',
      '.local/share/konsole/Meu.profile': '[Appearance]\nColorScheme=Escuro\n',
      '.local/share/konsole/Escuro.colorscheme': '[Background]\nColor=35,38,39\n[Foreground]\nColor=252,252,252\n[Color1]\nColor=237,21,21\n[Color1Intense]\nColor=192,57,43\n',
    });
    expect(temaDoTerminal(h, {})).toMatchObject({ background: '#232627', foreground: '#fcfcfc', red: '#ed1515', brightRed: '#c0392b' });
  });

  it('$TERMINAL e ESCRITORIO_TERMINAL_TEMA escolhem entre vários', () => {
    const h = casa({
      '.config/kitty/kitty.conf': 'foreground #aaaaaa\nbackground #111111\n',
      '.config/foot/foot.ini': '[colors]\nforeground=bbbbbb\nbackground=222222\n',
    });
    expect(temaDoTerminal(h, {})?.foreground).toBe('#aaaaaa');
    expect(temaDoTerminal(h, { TERMINAL: '/usr/bin/foot' })?.foreground).toBe('#bbbbbb');
    expect(temaDoTerminal(h, { ESCRITORIO_TERMINAL_TEMA: 'foot' })?.foreground).toBe('#bbbbbb');
  });

  it('sem nada configurado: null (a página usa as cores dela)', () => {
    expect(temaDoTerminal(casa({ '.config/kitty/kitty.conf': 'font_size 12\n' }), {})).toBeNull();
  });
});
