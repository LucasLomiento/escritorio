import { describe, expect, it } from 'vitest';
import { alvoDe, candidatos } from './ptylinks';

const ctx = { room: 'sala', raiz: '/home/eu/Work/projeto', cwd: '/home/eu/Work/projeto' };
const textos = (s: string) => candidatos(s).map((c) => c.texto);

describe('caminhos clicáveis no terminal', () => {
  it('acha caminhos com extensão ou com barra, sem a pontuação do fim da frase', () => {
    expect(textos('- Painel do projeto: tracking/state.json, com commit local 9e7868e, sem push.')).toEqual(['tracking/state.json']);
    expect(textos('Editei src/app.ts:12:5 e o README.md.')).toEqual(['src/app.ts:12:5', 'README.md']);
    expect(textos('veja ./docs/ e ../outro/a.md')).toEqual(['./docs/', '../outro/a.md']);
    expect(textos('/home/eu/Work/projeto/src/a.ts')).toEqual(['/home/eu/Work/projeto/src/a.ts']);
  });

  it('endereços da web ficam para o outro link', () => {
    expect(textos('abra http://localhost:4323/pagina.html agora')).toEqual([]);
  });

  it('converte para relativo à sala, com linha e coluna', () => {
    expect(alvoDe('tracking/state.json', ctx)).toEqual({ rel: 'tracking/state.json', linha: undefined, coluna: undefined });
    expect(alvoDe('src/app.ts:12:5', ctx)).toEqual({ rel: 'src/app.ts', linha: 12, coluna: 5 });
    expect(alvoDe('./src/../README.md', ctx)?.rel).toBe('README.md');
    expect(alvoDe('/home/eu/Work/projeto/src/a.ts:3', ctx)).toEqual({ rel: 'src/a.ts', linha: 3, coluna: undefined });
    expect(alvoDe('~/Work/projeto/docs/', ctx)?.rel).toBe('docs');
    // sessão numa subpasta da sala
    expect(alvoDe('a.ts', { ...ctx, cwd: '/home/eu/Work/projeto/sub' })?.rel).toBe('sub/a.ts');
  });

  it('nada fora da pasta da sala', () => {
    expect(alvoDe('../segredo.txt', ctx)).toBeNull();
    expect(alvoDe('/etc/passwd', ctx)).toBeNull();
    expect(alvoDe('/home/eu/Work/projeto-irmao/a.ts', ctx)).toBeNull();
    expect(alvoDe('src/../../fora.md', ctx)).toBeNull();
  });
});
