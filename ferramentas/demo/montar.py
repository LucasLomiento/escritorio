#!/usr/bin/env python3
"""Monta um mundo de demonstração para as fotos do README, sem nada de ninguém: uma casa falsa com projetos (com git),
duas contas do Claude Code ("Pessoal" e "Trabalho"), conversas com título, sessões vivas (processos `sleep` no lugar do
Claude), subagente, uso do plano e histórico do dia.

uso: montar.py <pasta> <casa>   (as duas vazias; imprime as variáveis de ambiente para abrir o app nelas)

Quem chama é o ferramentas/demo/rodar.sh, que põe a casa em /home/ana (os caminhos aparecem nas telas).
Os PIDs dos `sleep` ficam em <pasta>/pids: encerre só eles no fim."""
import json, os, subprocess, sys, time, uuid

D = os.path.abspath(sys.argv[1])
CASA = os.path.abspath(sys.argv[2])
AGORA = time.time()
MIN = 60


def iso(t):
    return time.strftime('%Y-%m-%dT%H:%M:%S', time.gmtime(t)) + f'.{int((t % 1) * 1000):03d}Z'


def escrever(caminho, texto):
    os.makedirs(os.path.dirname(caminho), exist_ok=True)
    with open(caminho, 'w') as f:
        f.write(texto)


# ---------------------------------------------------------------- projetos

PROJETOS = {
    'loja-virtual': {
        'package.json': '{\n  "name": "loja-virtual",\n  "version": "2.4.0",\n  "private": true,\n  "scripts": {\n    "dev": "next dev",\n    "build": "next build",\n    "test": "vitest run"\n  },\n  "dependencies": {\n    "next": "15.1.0",\n    "react": "19.0.0",\n    "zod": "3.24.1"\n  },\n  "devDependencies": {\n    "typescript": "5.7.2",\n    "vitest": "2.1.8"\n  }\n}\n',
        'README.md': '# Loja Virtual\n\nLoja de artesanato com carrinho, cupons e checkout (cartão e boleto).\n\n## Rodar\n\n```bash\nnpm install\nnpm run dev\n```\n\n## Estrutura\n\n- `src/carrinho`: itens, cupons e frete\n- `src/checkout`: provedores de pagamento\n- `src/api`: rotas e webhooks\n',
        'tsconfig.json': '{\n  "compilerOptions": {\n    "target": "ES2022",\n    "module": "esnext",\n    "strict": true,\n    "jsx": "preserve"\n  }\n}\n',
        'src/checkout/tipos.ts': "export interface Cobranca {\n  id: string\n  valor: number\n  status: 'pendente' | 'paga' | 'cancelada'\n}\n\nexport interface PaymentProvider {\n  nome: string\n  criar(pedidoId: string, valor: number): Promise<Cobranca>\n  confirmar(cobrancaId: string): Promise<boolean>\n}\n",
        'src/checkout/cartao.ts': "import { PaymentProvider } from './tipos'\nimport { gateway } from '../api/gateway'\n\nexport const cartao: PaymentProvider = {\n  nome: 'Cartão de crédito',\n  async criar(pedidoId, valor) {\n    const r = await gateway.post('/cobrancas', { pedidoId, valor, metodo: 'cartao' })\n    return { id: r.id, valor, status: 'pendente' }\n  },\n  async confirmar(id) {\n    const r = await gateway.get(`/cobrancas/${id}`)\n    return r.status === 'paga'\n  },\n}\n",
        'src/checkout/boleto.ts': "import { PaymentProvider } from './tipos'\nimport { gateway } from '../api/gateway'\n\nexport const boleto: PaymentProvider = {\n  nome: 'Boleto',\n  async criar(pedidoId, valor) {\n    const r = await gateway.post('/cobrancas', { pedidoId, valor, metodo: 'boleto', vencimentoDias: 3 })\n    return { id: r.id, valor, status: 'pendente' }\n  },\n  async confirmar(id) {\n    const r = await gateway.get(`/cobrancas/${id}`)\n    return r.status === 'paga'\n  },\n}\n",
        'src/checkout/index.ts': "import { PaymentProvider } from './tipos'\nimport { cartao } from './cartao'\nimport { boleto } from './boleto'\n\nexport const provedores = [cartao, boleto]\n\nexport function provedor(nome: string): PaymentProvider | undefined {\n  return provedores.find((p) => p.nome === nome)\n}\n",
        'src/carrinho/carrinho.ts': "export interface Item {\n  sku: string\n  nome: string\n  preco: number\n  quantidade: number\n}\n\nexport function subtotal(itens: Item[]): number {\n  return itens.reduce((soma, i) => soma + i.preco * i.quantidade, 0)\n}\n\nexport function adicionar(itens: Item[], novo: Item): Item[] {\n  const existente = itens.find((i) => i.sku === novo.sku)\n  if (!existente) return [...itens, novo]\n  return itens.map((i) => (i.sku === novo.sku ? { ...i, quantidade: i.quantidade + novo.quantidade } : i))\n}\n",
        'src/carrinho/frete.ts': "import { Item, subtotal } from './carrinho'\n\nconst TABELA = { sul: 18.9, sudeste: 14.9, centro: 22.5, nordeste: 27.9, norte: 32.0 }\n\nexport function frete(itens: Item[], regiao: keyof typeof TABELA): number {\n  if (subtotal(itens) >= 199) return 0\n  return TABELA[regiao]\n}\n",
        'src/carrinho/cupons.ts': "export interface Cupom {\n  codigo: string\n  desconto: number\n  minimo?: number\n}\n\nexport function aplicar(total: number, cupom?: Cupom): number {\n  if (!cupom || total < (cupom.minimo ?? 0)) return total\n  return Math.max(0, total - cupom.desconto)\n}\n",
        'src/api/gateway.ts': "const BASE = process.env.GATEWAY_URL ?? 'http://localhost:4000'\n\nasync function pedir(metodo: string, rota: string, corpo?: unknown) {\n  const r = await fetch(BASE + rota, { method: metodo, headers: { 'content-type': 'application/json' }, body: corpo ? JSON.stringify(corpo) : undefined })\n  if (!r.ok) throw new Error(`gateway ${r.status}`)\n  return r.json()\n}\n\nexport const gateway = {\n  get: (rota: string) => pedir('GET', rota),\n  post: (rota: string, corpo: unknown) => pedir('POST', rota, corpo),\n}\n",
        'tests/frete.test.ts': "import { describe, expect, it } from 'vitest'\nimport { frete } from '../src/carrinho/frete'\n\ndescribe('frete', () => {\n  it('é grátis acima de R$ 199', () => {\n    expect(frete([{ sku: 'a', nome: 'Vaso', preco: 210, quantidade: 1 }], 'sul')).toBe(0)\n  })\n  it('cobra pela região', () => {\n    expect(frete([{ sku: 'a', nome: 'Caneca', preco: 45, quantidade: 1 }], 'nordeste')).toBe(27.9)\n  })\n})\n",
    },
    'app-mobile': {
        'package.json': '{\n  "name": "app-mobile",\n  "version": "1.8.2",\n  "main": "App.tsx",\n  "dependencies": {\n    "expo": "52.0.0",\n    "react-native": "0.76.5",\n    "expo-local-authentication": "15.0.1"\n  }\n}\n',
        'App.tsx': "import { NavigationContainer } from '@react-navigation/native'\nimport { Rotas } from './src/rotas'\n\nexport default function App() {\n  return (\n    <NavigationContainer>\n      <Rotas />\n    </NavigationContainer>\n  )\n}\n",
        'src/rotas.tsx': "import { createNativeStackNavigator } from '@react-navigation/native-stack'\nimport { Login } from './telas/Login'\nimport { Inicio } from './telas/Inicio'\n\nconst Pilha = createNativeStackNavigator()\n\nexport function Rotas() {\n  return (\n    <Pilha.Navigator>\n      <Pilha.Screen name=\"Login\" component={Login} />\n      <Pilha.Screen name=\"Inicio\" component={Inicio} />\n    </Pilha.Navigator>\n  )\n}\n",
        'src/telas/Login.tsx': "import { useState } from 'react'\nimport { Button, TextInput, View } from 'react-native'\nimport { entrar } from '../servicos/auth'\n\nexport function Login({ navigation }) {\n  const [email, setEmail] = useState('')\n  const [senha, setSenha] = useState('')\n  return (\n    <View style={{ padding: 24, gap: 12 }}>\n      <TextInput placeholder=\"E-mail\" value={email} onChangeText={setEmail} />\n      <TextInput placeholder=\"Senha\" secureTextEntry value={senha} onChangeText={setSenha} />\n      <Button title=\"Entrar\" onPress={async () => (await entrar(email, senha)) && navigation.replace('Inicio')} />\n    </View>\n  )\n}\n",
        'src/telas/Inicio.tsx': "import { Text, View } from 'react-native'\n\nexport function Inicio() {\n  return (\n    <View style={{ padding: 24 }}>\n      <Text>Bem-vinda de volta!</Text>\n    </View>\n  )\n}\n",
        'src/servicos/auth.ts': "export async function entrar(email: string, senha: string): Promise<boolean> {\n  const r = await fetch('https://api.exemplo.invalid/login', { method: 'POST', body: JSON.stringify({ email, senha }) })\n  return r.ok\n}\n",
    },
    'api-pagamentos': {
        'go.mod': 'module exemplo.invalid/api-pagamentos\n\ngo 1.23\n',
        'cmd/api/main.go': 'package main\n\nimport (\n\t"log"\n\t"net/http"\n\n\t"exemplo.invalid/api-pagamentos/internal/webhook"\n)\n\nfunc main() {\n\thttp.HandleFunc("/webhooks/gateway", webhook.Receber)\n\tlog.Println("API de pagamentos em :8080")\n\tlog.Fatal(http.ListenAndServe(":8080", nil))\n}\n',
        'internal/webhook/handler.go': 'package webhook\n\nimport (\n\t"encoding/json"\n\t"net/http"\n)\n\ntype Evento struct {\n\tTipo      string `json:"tipo"`\n\tCobranca  string `json:"cobranca"`\n\tValor     int64  `json:"valor"`\n}\n\nfunc Receber(w http.ResponseWriter, r *http.Request) {\n\tvar e Evento\n\tif err := json.NewDecoder(r.Body).Decode(&e); err != nil {\n\t\thttp.Error(w, "evento inválido", http.StatusBadRequest)\n\t\treturn\n\t}\n\tswitch e.Tipo {\n\tcase "cobranca.paga":\n\t\tmarcarPaga(e.Cobranca)\n\t}\n\tw.WriteHeader(http.StatusNoContent)\n}\n',
        'internal/webhook/pagas.go': 'package webhook\n\nimport "sync"\n\nvar (\n\tmu    sync.Mutex\n\tpagas = map[string]bool{}\n)\n\nfunc marcarPaga(id string) {\n\tmu.Lock()\n\tdefer mu.Unlock()\n\tpagas[id] = true\n}\n',
        'README.md': '# API de pagamentos\n\nRecebe os webhooks do gateway e atualiza o estado das cobranças.\n',
    },
    'portfolio': {
        'index.html': '<!doctype html>\n<html lang="pt-BR">\n<head>\n  <meta charset="utf-8">\n  <title>Ana Souza · ilustração e design</title>\n  <link rel="stylesheet" href="estilos/tema.css">\n</head>\n<body>\n  <header>\n    <h1>Ana Souza</h1>\n    <p>Ilustração, identidade visual e um pouco de código.</p>\n  </header>\n  <main id="trabalhos"></main>\n  <script src="js/galeria.js"></script>\n</body>\n</html>\n',
        'estilos/tema.css': ':root {\n  --fundo: #fdfaf6;\n  --texto: #2b2622;\n  --destaque: #d9603b;\n}\n\nbody {\n  margin: 0 auto;\n  max-width: 960px;\n  font-family: "Inter", sans-serif;\n  background: var(--fundo);\n  color: var(--texto);\n}\n\nh1 {\n  color: var(--destaque);\n}\n',
        'js/galeria.js': "const trabalhos = [\n  { titulo: 'Capa do livro Maré', ano: 2026 },\n  { titulo: 'Marca da padaria Trigo Bom', ano: 2025 },\n  { titulo: 'Ilustrações do app Horta', ano: 2025 },\n]\n\nconst main = document.getElementById('trabalhos')\nfor (const t of trabalhos) {\n  const el = document.createElement('article')\n  el.innerHTML = `<h2>${t.titulo}</h2><small>${t.ano}</small>`\n  main.append(el)\n}\n",
    },
    'receitas': {
        'importar.py': '"""Importa as receitas do PDF escaneado para receitas/*.md."""\nimport pathlib\nimport re\n\nfrom pypdf import PdfReader\n\n\ndef receitas(pdf: str):\n    texto = "\\n".join(p.extract_text() for p in PdfReader(pdf).pages)\n    for bloco in re.split(r"\\n(?=[A-ZÁÉÍÓÚÇ ]{6,}\\n)", texto):\n        titulo, _, corpo = bloco.strip().partition("\\n")\n        yield titulo.title(), corpo\n\n\nif __name__ == "__main__":\n    destino = pathlib.Path("receitas")\n    destino.mkdir(exist_ok=True)\n    for titulo, corpo in receitas("caderno.pdf"):\n        (destino / f"{titulo.lower().replace(\' \', \'-\')}.md").write_text(f"# {titulo}\\n\\n{corpo}\\n")\n',
        'receitas/bolo-de-fuba.md': '# Bolo De Fubá\n\n- 3 ovos\n- 2 xícaras de fubá\n- 1 xícara de açúcar\n- 1 copo de leite\n\nBata tudo e asse por 40 minutos.\n',
        'receitas/pao-de-queijo.md': '# Pão De Queijo\n\n- 500 g de polvilho\n- 250 ml de leite\n- 2 ovos\n- 200 g de queijo meia cura\n',
        'requirements.txt': 'pypdf==5.1.0\n',
    },
    'jogo-da-cobrinha': {
        'index.html': '<!doctype html>\n<canvas id="tela" width="480" height="480"></canvas>\n<script src="jogo.js"></script>\n',
        'jogo.js': "const tela = document.getElementById('tela').getContext('2d')\nlet cobra = [{ x: 10, y: 10 }]\nlet direcao = { x: 1, y: 0 }\nlet comida = { x: 15, y: 15 }\n\nfunction passo() {\n  const cabeca = { x: cobra[0].x + direcao.x, y: cobra[0].y + direcao.y }\n  cobra.unshift(cabeca)\n  if (cabeca.x === comida.x && cabeca.y === comida.y) comida = sortear()\n  else cobra.pop()\n  desenhar()\n}\n\nsetInterval(passo, 120)\n",
    },
}

COMMITS = {
    'loja-virtual': [
        ('Primeira versão da loja', ['package.json', 'README.md', 'tsconfig.json', 'src/carrinho/carrinho.ts']),
        ('Frete por região', ['src/carrinho/frete.ts', 'tests/frete.test.ts']),
        ('Cupons de desconto', ['src/carrinho/cupons.ts']),
        ('Checkout com cartão', ['src/checkout/tipos.ts', 'src/checkout/cartao.ts', 'src/api/gateway.ts']),
        ('Checkout com boleto', ['src/checkout/boleto.ts', 'src/checkout/index.ts']),
    ],
}


def git(pasta, *args, quando=None):
    env = dict(os.environ, GIT_AUTHOR_NAME='Ana Souza', GIT_AUTHOR_EMAIL='ana@exemplo.invalid', GIT_COMMITTER_NAME='Ana Souza',
               GIT_COMMITTER_EMAIL='ana@exemplo.invalid', HOME=CASA, GIT_CONFIG_NOSYSTEM='1')
    if quando:
        env['GIT_AUTHOR_DATE'] = env['GIT_COMMITTER_DATE'] = f'@{int(quando)} -0300'
    subprocess.run(['git', *args], cwd=pasta, env=env, check=True, capture_output=True)


def montar_projetos():
    for nome, arquivos in PROJETOS.items():
        pasta = f'{CASA}/projetos/{nome}'
        git_init = True
        for rel, texto in arquivos.items():
            escrever(f'{pasta}/{rel}', texto)
        if git_init:
            git(pasta, 'init', '-q', '-b', 'main')
            commits = COMMITS.get(nome) or [('Primeira versão', list(arquivos))]
            for i, (msg, rels) in enumerate(commits):
                git(pasta, 'add', *rels)
                git(pasta, 'commit', '-q', '-m', msg, quando=AGORA - (len(commits) - i) * 86400 * 2)
            git(pasta, 'add', '-A')
            git(pasta, 'commit', '-q', '--allow-empty', '-m', 'Ajustes', quando=AGORA - 3 * 3600)
    # mudanças em andamento (as cores do git na árvore e a aba Alterações)
    loja = f'{CASA}/projetos/loja-virtual'
    escrever(f'{loja}/src/checkout/index.ts', PROJETOS['loja-virtual']['src/checkout/index.ts'].replace("import { boleto } from './boleto'\n", "import { boleto } from './boleto'\nimport { pix } from './pix'\n").replace('[cartao, boleto]', '[cartao, boleto, pix]'))
    escrever(f'{loja}/src/checkout/pix.ts', "import { PaymentProvider, Cobranca } from './tipos'\nimport { gateway } from '../api/gateway'\nimport { gerarQrCode } from '../util/qrcode'\n\n/** Pix: a cobrança nasce com o QR code (copia e cola) e expira em 30 minutos. */\nexport const pix: PaymentProvider = {\n  nome: 'Pix',\n  async criar(pedidoId, valor): Promise<Cobranca & { qrCode: string }> {\n    const r = await gateway.post('/cobrancas', { pedidoId, valor, metodo: 'pix', expiraEm: 30 * 60 })\n    return { id: r.id, valor, status: 'pendente', qrCode: await gerarQrCode(r.copiaECola) }\n  },\n  async confirmar(id) {\n    const r = await gateway.get(`/cobrancas/${id}`)\n    return r.status === 'paga'\n  },\n}\n")
    escrever(f'{loja}/src/api/webhooks/pix.ts', "import { pedidos } from '../pedidos'\n\n/** O gateway avisa aqui quando o Pix cai: o pedido é liberado na hora. */\nexport async function POST(req: Request) {\n  const evento = await req.json()\n  if (evento.tipo !== 'cobranca.paga') return new Response(null, { status: 204 })\n  await pedidos.liberar(evento.pedidoId)\n  return new Response(null, { status: 204 })\n}\n")
    escrever(f'{loja}/src/carrinho/frete.ts', PROJETOS['loja-virtual']['src/carrinho/frete.ts'].replace('if (subtotal(itens) >= 199) return 0', 'if (subtotal(itens) >= FRETE_GRATIS_A_PARTIR_DE) return 0').replace('const TABELA', 'export const FRETE_GRATIS_A_PARTIR_DE = 199\n\nconst TABELA'))
    os.remove(f'{loja}/src/carrinho/cupons.ts')
    escrever(f'{CASA}/projetos/portfolio/estilos/tema.css', PROJETOS['portfolio']['estilos/tema.css'] + '\n@media (prefers-color-scheme: dark) {\n  :root {\n    --fundo: #1c1917;\n    --texto: #f5efe6;\n  }\n}\n')


# ---------------------------------------------------------------- contas e conversas

CONTAS = {
    'Trabalho': f'{CASA}/.claude',
    'Pessoal': f'{CASA}/.claude-pessoal',
}
# ids fixos: os bonecos (sorteados pelo id) saem iguais em toda foto
SEMENTE = uuid.UUID('6f1c2a52-0d6e-4b8a-9a63-2f5e8c1b7d40')
pids = []


def codificar(cwd):
    return ''.join(c if c.isalnum() else '-' for c in cwd)


class Conversa:
    def __init__(self, conta, projeto, titulo, inicio_min):
        self.conf = CONTAS[conta]
        self.cwd = f'{CASA}/projetos/{projeto}'
        self.sid = str(uuid.uuid5(SEMENTE, titulo))
        self.t = AGORA - inicio_min * MIN
        self.linhas = [json.dumps({'type': 'ai-title', 'aiTitle': titulo, 'sessionId': self.sid})]
        self.pai = None
        self.n = 0
        self.caminho = f'{self.conf}/projects/{codificar(self.cwd)}/{self.sid}.jsonl'

    def _base(self, tipo, avanca=20):
        self.t += avanca
        u = str(uuid.uuid4())
        rec = {'parentUuid': self.pai, 'isSidechain': False, 'userType': 'external', 'cwd': self.cwd, 'sessionId': self.sid,
               'version': '2.1.332', 'gitBranch': 'main', 'type': tipo, 'uuid': u, 'timestamp': iso(self.t)}
        self.pai = u
        return rec

    def eu(self, texto, avanca=30):
        rec = self._base('user', avanca)
        rec['message'] = {'role': 'user', 'content': texto}
        self.linhas.append(json.dumps(rec, ensure_ascii=False))
        return self

    def claude(self, *blocos, avanca=25, fim=None, saida=900):
        rec = self._base('assistant', avanca)
        self.n += 1
        rec['requestId'] = f'req_demo{self.n:04d}{self.sid[:6]}'
        rec['message'] = {'id': f'msg_demo{self.n:04d}{self.sid[:6]}', 'type': 'message', 'role': 'assistant', 'model': 'claude-opus-5-5',
                          'content': list(blocos), 'stop_reason': fim,
                          'usage': {'input_tokens': 12, 'output_tokens': saida, 'cache_read_input_tokens': 42000, 'cache_creation_input_tokens': 1800}}
        self.linhas.append(json.dumps(rec, ensure_ascii=False))
        return self

    def texto(self, t, **kw):
        return self.claude({'type': 'text', 'text': t}, fim='end_turn', **kw)

    def ferramenta(self, nome, entrada, resultado=None, avanca=25):
        tid = f'toolu_{uuid.uuid4().hex[:20]}'
        self.claude({'type': 'tool_use', 'id': tid, 'name': nome, 'input': entrada}, fim='tool_use', avanca=avanca)
        if resultado is not None:
            rec = self._base('user', 8)
            rec['message'] = {'role': 'user', 'content': [{'type': 'tool_result', 'tool_use_id': tid, 'content': resultado}]}
            self.linhas.append(json.dumps(rec, ensure_ascii=False))
        return tid

    def gravar(self):
        escrever(self.caminho, '\n'.join(self.linhas) + '\n')
        os.utime(self.caminho, (self.t, self.t))
        return self

    def viva(self, status, esperando=None):
        """Uma sessão aberta: um `sleep` faz o papel do processo do Claude."""
        p = subprocess.Popen(['sleep', '86400'], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
        pids.append(p.pid)
        reg = {'pid': p.pid, 'sessionId': self.sid, 'cwd': self.cwd, 'startedAt': int((AGORA - 50 * MIN) * 1000), 'version': '2.1.332',
               'kind': 'interactive', 'entrypoint': 'cli', 'status': status, 'updatedAt': int(AGORA * 1000), 'statusUpdatedAt': int((AGORA - 40) * 1000)}
        if esperando:
            reg['waitingFor'] = esperando
        escrever(f'{self.conf}/sessions/{p.pid}.json', json.dumps(reg))
        return self


def montar_conversas():
    # --- Trabalho ---------------------------------------------------------------------------------------------------
    c = Conversa('Trabalho', 'loja-virtual', 'Frete grátis acima de R$ 199 vira configuração', 34)
    c.eu('o valor do frete grátis está fixo no código. tira isso pra uma constante e cria a migração que guarda o valor na tabela de configurações')
    c.texto('Vou achar onde o valor aparece.')
    c.ferramenta('Grep', {'pattern': '199', 'path': 'src'}, 'src/carrinho/frete.ts:6:  if (subtotal(itens) >= 199) return 0')
    c.ferramenta('Edit', {'file_path': f'{c.cwd}/src/carrinho/frete.ts', 'old_string': 'if (subtotal(itens) >= 199) return 0', 'new_string': 'if (subtotal(itens) >= FRETE_GRATIS_A_PARTIR_DE) return 0'}, 'The file src/carrinho/frete.ts has been updated.')
    c.texto('A constante está em `src/carrinho/frete.ts`. Agora a migração.')
    c.ferramenta('Bash', {'command': 'npm run migrate -- --name frete_gratis', 'description': 'Cria a migração da configuração de frete'})
    c.gravar().viva('waiting', 'permission prompt')

    c = Conversa('Trabalho', 'loja-virtual', 'Revisar o PR #42 do carrinho', 95)
    c.eu('revisa o PR #42 (carrinho que soma itens repetidos) e me diz se dá pra aprovar')
    c.ferramenta('Bash', {'command': 'gh pr diff 42', 'description': 'Lê o diff do PR'}, 'diff --git a/src/carrinho/carrinho.ts …')
    c.ferramenta('Read', {'file_path': f'{c.cwd}/src/carrinho/carrinho.ts'}, 'export function adicionar(…)')
    c.ferramenta('Bash', {'command': 'npm test', 'description': 'Roda os testes'}, '✓ tests/frete.test.ts (2)\n\nTest Files  1 passed (1)')
    c.texto('Dá pra aprovar. O `adicionar` agora junta itens com o mesmo SKU e os testes passam. Dois pontos pequenos:\n\n1. falta um teste para quantidade zero;\n2. o nome `existente` poderia ser `mesmoItem`.\n\nNada que segure o merge.', avanca=60)
    c.gravar().viva('idle')

    c = Conversa('Trabalho', 'app-mobile', 'Login com biometria', 22)
    c.eu('adiciona login por biometria (digital ou rosto) depois do primeiro login com senha')
    c.texto('Antes de mexer, vou mapear as telas de autenticação com um subagente.')
    tid = c.ferramenta('Agent', {'subagent_type': 'Explore', 'description': 'Mapear as telas de autenticação', 'prompt': 'Liste as telas e serviços de autenticação do app e como o token é guardado.'})
    c.gravar().viva('busy')
    # o subagente, rodando
    sub_id = 'a' + uuid.uuid5(SEMENTE, 'subagente').hex[:15]
    pasta_sub = f'{c.conf}/projects/{codificar(c.cwd)}/{c.sid}/subagents'
    escrever(f'{pasta_sub}/agent-{sub_id}.meta.json', json.dumps({'agentType': 'Explore', 'description': 'Mapear as telas de autenticação', 'toolUseId': tid}))
    sub = []
    t = AGORA - 50
    for i, (tipo, msg) in enumerate([
        ('user', {'role': 'user', 'content': 'Liste as telas e serviços de autenticação do app e como o token é guardado.'}),
        ('assistant', {'id': 'msg_sub1', 'type': 'message', 'role': 'assistant', 'model': 'claude-haiku-5-5', 'content': [{'type': 'tool_use', 'id': 'toolu_sub1', 'name': 'Glob', 'input': {'pattern': 'src/**/*.tsx'}}], 'stop_reason': 'tool_use', 'usage': {'input_tokens': 10, 'output_tokens': 80}}),
        ('user', {'role': 'user', 'content': [{'type': 'tool_result', 'tool_use_id': 'toolu_sub1', 'content': 'src/telas/Login.tsx\nsrc/telas/Inicio.tsx\nsrc/rotas.tsx'}]}),
        ('assistant', {'id': 'msg_sub2', 'type': 'message', 'role': 'assistant', 'model': 'claude-haiku-5-5', 'content': [{'type': 'tool_use', 'id': 'toolu_sub2', 'name': 'Read', 'input': {'file_path': f'{c.cwd}/src/servicos/auth.ts'}}], 'stop_reason': 'tool_use', 'usage': {'input_tokens': 10, 'output_tokens': 60}}),
    ]):
        t += 10
        sub.append(json.dumps({'parentUuid': None, 'isSidechain': True, 'agentId': sub_id, 'userType': 'external', 'cwd': c.cwd, 'sessionId': c.sid, 'version': '2.1.332', 'type': tipo, 'message': msg, 'uuid': str(uuid.uuid4()), 'timestamp': iso(t)}, ensure_ascii=False))
    escrever(f'{pasta_sub}/agent-{sub_id}.jsonl', '\n'.join(sub) + '\n')

    c = Conversa('Trabalho', 'api-pagamentos', 'Webhook de estorno', 15)
    c.eu('o gateway começou a mandar o evento cobranca.estornada. trata no webhook')
    c.ferramenta('Read', {'file_path': f'{c.cwd}/internal/webhook/handler.go'}, 'func Receber(w http.ResponseWriter, r *http.Request) { … }')
    c.ferramenta('AskUserQuestion', {'questions': [{'question': 'Estorno parcial também cancela o pedido?', 'header': 'Estorno', 'multiSelect': False, 'options': [{'label': 'Não, só registra', 'description': 'O pedido segue; o valor estornado fica no histórico.'}, {'label': 'Sim, cancela', 'description': 'Qualquer estorno cancela o pedido inteiro.'}]}]})
    c.gravar().viva('waiting', 'input needed')

    # --- Pessoal ----------------------------------------------------------------------------------------------------
    c = Conversa('Pessoal', 'portfolio', 'Modo escuro respeitando o sistema', 12)
    c.eu('coloca modo escuro no site seguindo a preferência do sistema, sem botão')
    c.ferramenta('Read', {'file_path': f'{c.cwd}/estilos/tema.css'}, ':root { --fundo: #fdfaf6; … }')
    c.texto('As cores já estão em variáveis, então basta redefinir as três no `prefers-color-scheme: dark`.')
    c.ferramenta('Edit', {'file_path': f'{c.cwd}/estilos/tema.css', 'old_string': 'h1 {', 'new_string': '@media (prefers-color-scheme: dark) { … }\n\nh1 {'})
    c.gravar().viva('busy')

    c = Conversa('Pessoal', 'receitas', 'Importar as receitas do caderno da vó', 140)
    c.eu('o caderno.pdf tem as receitas escaneadas. separa cada uma num .md na pasta receitas/')
    c.ferramenta('Bash', {'command': 'python importar.py', 'description': 'Importa as receitas do PDF'}, '42 receitas gravadas em receitas/')
    c.texto('Pronto: 42 receitas em `receitas/`, uma por arquivo, com o título como nome. Três vieram com o OCR torto (pudim, cuscuz e sequilho): marquei com `<!-- revisar -->` no topo.', avanca=90)
    c.gravar().viva('idle')

    # --- histórico do dia (sessões já fechadas) ---------------------------------------------------------------------
    for conta, proj, titulo, ini, pedido, resposta in [
        ('Pessoal', 'jogo-da-cobrinha', 'Placar com recordes', 300, 'guarda o recorde no localStorage e mostra no canto', 'Feito: o recorde fica no `localStorage` e aparece no canto de cima.'),
        ('Trabalho', 'loja-virtual', 'Cupom com valor mínimo', 260, 'cupom precisa respeitar valor mínimo do pedido', 'Cupons agora têm `minimo`; abaixo dele o desconto não entra.'),
        ('Trabalho', 'api-pagamentos', 'Logs estruturados', 200, 'troca os log.Println por slog com o id da cobrança', 'Trocado por `slog` com `cobranca` e `tipo` em todos os eventos.'),
        ('Trabalho', 'app-mobile', 'Tela inicial com saudação', 180, 'a tela inicial diz bom dia/boa tarde/boa noite conforme a hora', 'A `Inicio` agora cumprimenta pela hora do aparelho.'),
    ]:
        c = Conversa(conta, proj, titulo, ini)
        c.eu(pedido)
        c.ferramenta('Read', {'file_path': f'{c.cwd}/README.md'}, '…')
        c.ferramenta('Edit', {'file_path': f'{c.cwd}/README.md', 'old_string': 'a', 'new_string': 'b'}, 'ok')
        c.texto(resposta, avanca=120)
        c.gravar()


def montar_contas():
    for nome, conf in CONTAS.items():
        os.makedirs(f'{conf}/sessions', exist_ok=True)
        os.makedirs(f'{conf}/projects', exist_ok=True)
    reset5 = int(AGORA + 2 * 3600 + 14 * 60)
    reset7 = int(AGORA + 3 * 86400 + 5 * 3600)
    for conta, (u5, u7) in {'.claude': (68, 52), '.claude-pessoal': (23, 41)}.items():
        escrever(f'{CASA}/.escritorio/usage/{conta}.json', json.dumps({
            'accountId': conta, 'configDir': f'{CASA}/{conta}', 'fetchedAt': int(AGORA * 1000), 'source': 'mod',
            'five_hour': {'utilization': u5, 'resets_at': reset5}, 'seven_day': {'utilization': u7, 'resets_at': reset7}}))


def montar_dia_anterior(dados):
    """Um dia de trabalho inteiro (ontem, das 9 h às 19 h) para o "Meu dia": tempo por status, pedidos, ferramentas,
    tokens e as esperas, no formato de <dados>/stats/AAAA-MM-DD.json."""
    import random
    rnd = random.Random(7)
    ontem = time.localtime(AGORA - 86400)
    dia = time.strftime('%Y-%m-%d', ontem)
    meia_noite = time.mktime((ontem.tm_year, ontem.tm_mon, ontem.tm_mday, 0, 0, 0, 0, 0, -1))
    salas = {'loja-virtual': '.claude', 'app-mobile': '.claude', 'api-pagamentos': '.claude', 'portfolio': '.claude-pessoal', 'receitas': '.claude-pessoal'}
    peso = {'loja-virtual': 5, 'app-mobile': 3, 'api-pagamentos': 2, 'portfolio': 1, 'receitas': 1}
    nomes = {'loja-virtual': ['Cupom com valor mínimo', 'Frete por região', 'Revisar o PR #41'], 'app-mobile': ['Tela inicial com saudação', 'Push de pedido enviado'],
             'api-pagamentos': ['Logs estruturados', 'Retentar webhook com falha'], 'portfolio': ['Galeria com filtro por ano'], 'receitas': ['Índice das receitas']}
    zero = lambda: {'waiting': 0.0, 'working': 0.0, 'idle': 0.0, 'shell': 0.0}
    zc = lambda: {'prompts': 0.0, 'toolCalls': 0.0, 'tasksDone': 0.0, 'tokensIn': 0.0, 'tokensOut': 0.0, 'costUSD': 0.0}
    horas, esperas = [], []
    for h in range(9, 20):
        t = int((meia_noite + h * 3600) * 1000)
        pessoal = h >= 18 or h == 12
        ativas = [s for s in salas if (salas[s] == '.claude-pessoal') == pessoal or rnd.random() < 0.25]
        por_sala, tot, cont = {}, zero(), zc()
        for s in ativas:
            f = peso[s] / 3
            ms = {'working': rnd.uniform(18, 46) * 60000 * f, 'waiting': rnd.uniform(1, 9) * 60000 * f, 'idle': rnd.uniform(4, 16) * 60000, 'shell': rnd.choice([0, 0, rnd.uniform(1, 6) * 60000])}
            c = {'prompts': float(rnd.randint(1, 4)), 'toolCalls': float(rnd.randint(8, 40)), 'tasksDone': float(rnd.randint(0, 2)),
                 'tokensIn': float(rnd.randint(60, 260) * 1000), 'tokensOut': float(rnd.randint(4, 18) * 1000), 'costUSD': 0.0}
            por_sala[s] = (ms, c)
            for k in tot: tot[k] += ms[k]
            for k in cont: cont[k] += c[k]
            if rnd.random() < 0.45:
                ini = t + rnd.randint(0, 50) * 60000
                dur = rnd.randint(20, 9 * 60) * 1000
                esperas.append({'agentId': f'.claude:{rnd.randint(10000, 99999)}', 'agentName': rnd.choice(nomes[s]), 'roomId': f'{CASA}/projetos/{s}',
                                'account': salas[s], 'start': ini, 'end': ini + dur, 'reason': rnd.choice(['aprovar uma permissão', 'responder uma pergunta', 'aprovar o plano']), 'open': False})
        contas = {}
        for s, (ms, c) in por_sala.items():
            a = contas.setdefault(salas[s], (zero(), zc()))
            for k in ms: a[0][k] += ms[k]
            for k in c: a[1][k] += c[k]
        horas.append({'t': t, 'ms': tot, 'waitWallMs': tot['waiting'] * 0.6, 'counts': cont,
                      'rooms': [[f'{CASA}/projetos/{s}', {'ms': ms, 'counts': c}] for s, (ms, c) in por_sala.items()],
                      'accounts': [[a, {'ms': ms, 'counts': c}] for a, (ms, c) in contas.items()],
                      'agents': [[f'm:{uuid.uuid5(SEMENTE, s + str(h))}', f'{CASA}/projetos/{s}', salas[s]] for s in por_sala]})
    arq = {'version': 1, 'day': dia, 'updatedAt': int((meia_noite + 20 * 3600) * 1000), 'hours': horas,
           'rooms': [[f'{CASA}/projetos/{s}', s] for s in salas],
           'accounts': [['.claude', {'name': 'Trabalho', 'short': 'T', 'color': '#f08a3c'}], ['.claude-pessoal', {'name': 'Pessoal', 'short': 'P', 'color': '#8b7cf6'}]],
           'waits': sorted(esperas, key=lambda e: e['start'])}
    escrever(f'{dados}/stats/{dia}.json', json.dumps(arq, ensure_ascii=False))


def main():
    if os.path.isdir(CASA) and os.listdir(CASA):
        sys.exit(f'{CASA} não está vazia')
    if os.path.exists(f'{D}/pids'):
        sys.exit(f'{D}/pids existe: encerre esses processos antes de remontar')
    os.makedirs(CASA, exist_ok=True)
    montar_projetos()
    montar_contas()
    montar_conversas()
    dados = f'{D}/dados/escritorio-rs'
    escrever(f'{dados}/sessoes-de-fora.json', json.dumps({'mostrarTodas': True}))
    escrever(f'{dados}/preferencias.json', json.dumps({'mostrarUso': True}))
    montar_dia_anterior(dados)
    os.makedirs(f'{D}/config', exist_ok=True)
    tema = f'{D}/tema-zed.json'
    if os.path.exists(tema):
        nome = json.load(open(tema))['themes'][0]['name']
        escrever(f'{CASA}/.config/zed/themes/tema.json', open(tema).read())
        escrever(f'{CASA}/.config/zed/settings.json', json.dumps({'theme': nome}))
    os.makedirs(f'{D}/run', mode=0o700, exist_ok=True)
    escrever(f'{D}/pids', ' '.join(map(str, pids)) + '\n')
    contas = [{'id': '.claude', 'name': 'Trabalho', 'short': 'T', 'color': '#f08a3c'},
              {'id': '.claude-pessoal', 'name': 'Pessoal', 'short': 'P', 'color': '#8b7cf6'}]
    print(f"export HOME='{CASA}' XDG_DATA_HOME='{D}/dados' XDG_CONFIG_HOME='{D}/config' XDG_RUNTIME_DIR='{D}/run'")
    print(f"export ESCRITORIO_CLAUDE_DIRS='{CASA}/.claude,{CASA}/.claude-pessoal' ESCRITORIO_RS_PORTA=4790")
    print(f"export ESCRITORIO_ACCOUNTS='{json.dumps(contas)}'")


main()
