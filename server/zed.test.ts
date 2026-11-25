import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterAll, describe, expect, it } from 'vitest';
import { tempDir } from './test/fixtures';
import { lerJsonc, lerVisualZed } from './zed';

describe('visual do Zed', () => {
  const tmp = tempDir();
  afterAll(() => tmp.cleanup());

  it('lê JSON com comentários e vírgula sobrando, sem estragar strings', () => {
    expect(lerJsonc('{\n // comentário\n "a": "http://x/y", /* bloco */ "b": [1, 2,],\n}')).toEqual({ a: 'http://x/y', b: [1, 2] });
  });

  it('tema do arquivo com theme_overrides, fontes do Zed e altura de linha', () => {
    const pasta = join(tmp.dir, 'zed');
    mkdirSync(join(pasta, 'themes'), { recursive: true });
    writeFileSync(join(pasta, 'themes', 'meu.json'), JSON.stringify({ themes: [{ name: 'Meu', appearance: 'dark', style: { background: '#000000bf', 'text.muted': '#111111', syntax: { keyword: { color: '#abcdef' } } } }] }));
    writeFileSync(join(pasta, 'settings.json'), '{\n  // tema\n  "theme": { "mode": "dark", "light": "Outro", "dark": "Meu" },\n  "theme_overrides": { "Meu": { "text.muted": "#222222" } },\n  "buffer_font_family": ".ZedMono",\n  "buffer_font_size": 14,\n  "buffer_line_height": "standard",\n}\n');
    const v = lerVisualZed(pasta);
    expect(v.nomeTema).toBe('Meu');
    expect(v.aparencia).toBe('dark');
    expect(v.tema?.['text.muted']).toBe('#222222');
    expect(v.tema?.background).toBe('#000000bf');
    expect(v.fontes).toEqual({ editor: 'Lilex', editorTamanho: 14, ui: 'IBM Plex Sans', uiTamanho: 16, alturaLinha: 1.3 });
  });

  it('sem Zed: padrões e tema null', () => {
    const v = lerVisualZed(join(tmp.dir, 'nada'));
    expect(v.tema).toBeNull();
    expect(v.fontes.editor).toBe('Lilex');
    expect(v.fontes.alturaLinha).toBe(1.618);
  });
});
