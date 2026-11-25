import { mkdirSync, utimesSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterAll, describe, expect, it } from 'vitest';
import { tempDir } from '../test/fixtures';
import { pastaDoProjeto, ultimaConversa } from './ultima';

describe('continuar conversa: a última da pasta', () => {
  const tmp = tempDir();
  afterAll(() => tmp.cleanup());
  const conta = join(tmp.dir, '.claude-x');
  const cwd = '/home/eu/Work/meu.projeto';
  const dir = join(conta, 'projects', pastaDoProjeto(cwd));
  const a = '11111111-1111-4111-8111-111111111111';
  const b = '22222222-2222-4222-8222-222222222222';
  const c = '33333333-3333-4333-8333-333333333333';

  it('codifica a pasta como o Claude Code', () => {
    expect(pastaDoProjeto(cwd)).toBe('-home-eu-Work-meu-projeto');
  });

  it('pega a mais recente, pula vazias, subagentes, nomes estranhos e as abertas agora', () => {
    expect(ultimaConversa(conta, cwd)).toBeNull();
    mkdirSync(join(dir, a, 'subagents'), { recursive: true });
    writeFileSync(join(dir, `${a}.jsonl`), '{"type":"user"}\n');
    writeFileSync(join(dir, `${b}.jsonl`), '{"type":"user"}\n');
    writeFileSync(join(dir, `${c}.jsonl`), '');
    writeFileSync(join(dir, 'notas.jsonl'), '{}\n');
    writeFileSync(join(dir, a, 'subagents', 'agent-x.jsonl'), '{}\n');
    utimesSync(join(dir, `${a}.jsonl`), new Date(1000), new Date(1000));
    utimesSync(join(dir, `${b}.jsonl`), new Date(2000), new Date(2000));
    utimesSync(join(dir, `${c}.jsonl`), new Date(9000), new Date(9000));
    expect(ultimaConversa(conta, cwd)?.sessionId).toBe(b);
    expect(ultimaConversa(conta, cwd, new Set([b]))?.sessionId).toBe(a);
    expect(ultimaConversa(conta, '/outra/pasta')).toBeNull();
  });
});
