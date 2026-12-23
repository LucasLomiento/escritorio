//! As preferências da interface (as Configurações do app original), guardadas em `<dados>/preferencias.json`.

use gpui::{App, Global};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Preferencias {
    /// Cartões com o uso de 5 horas e da semana de cada conta, na barra de cima.
    pub mostrar_uso: bool,
    /// Quebra de linha automática no editor (Alt+Z).
    pub quebra_de_linha: bool,
    /// O texto das abas não salvas fica guardado ao fechar o app (e ~1,5 s depois de editar) e volta ao reabrir a sala,
    /// como o "hot exit" do VS Code (`ide/vista/nao_salvos.rs`). Desligado, fechar a janela pergunta.
    pub guardar_nao_salvos: bool,
    /// Notificação do sistema quando alguém precisa de você ou conclui e a janela está em segundo plano.
    pub notificacoes: bool,
    /// Sino quando alguém precisa de você; estalo quando uma tarefa termina.
    pub sons: bool,
    /// Volume dos sons (0 a 100).
    pub volume: u8,
    /// Idioma da interface: "auto", "pt", "en", "es" ou "fr".
    pub idioma: String,
    /// O editor externo do botão da barra da IDE: vazio (o primeiro instalado), "zed", "vscode", "cursor", "windsurf" ou "outro" (`editor_externo`).
    pub editor: String,
    /// O comando do editor "outro" (a pasta vai no fim).
    pub editor_comando: String,
    /// A preferência de antes do `lugar_conversa` (o terminal encaixado embaixo da IDE ou numa janela flutuante): vale
    /// enquanto o `lugar_conversa` estiver vazio e continua sendo gravada (uma versão antiga lê só ela).
    pub terminal_embaixo: bool,
    /// Onde as sessões do Claude abrem (`lugar_conversa::Lugar`): "editor" (uma aba na área dos editores), "embaixo"
    /// (uma aba do painel embaixo da IDE) ou "janela" (solta por cima da IDE). Vazio: o que diz o `terminal_embaixo`.
    pub lugar_conversa: String,
    /// Sessões abertas com o Remote Control do Claude Code (`--remote-control`): a conversa continua pelo app Claude no
    /// celular ou em claude.ai/code. O padrão do Novo agente, do Continuar conversa e de retomar.
    pub controle_remoto: bool,
    /// Onde as sessões do Claude abrem: "terminal" (o padrão: o Claude Code inteiro, a tela dele) ou "conversa" (a
    /// conversa nativa, desenhada pelo app, como a extensão do VS Code). Vale para as sessões abertas depois.
    pub abrir_sessoes: String,
    /// O modo de permissão das conversas novas (o `initialPermissionMode` da extensão do VS Code): vazio = o padrão do
    /// Claude Code (sem `--permission-mode`), ou "auto", "default", "acceptEdits", "plan". As conversas retomadas voltam
    /// no modo que tinham (`sessoes::memoria`).
    pub modo_inicial: String,
    /// O modelo das conversas novas: vazio = o padrão do Claude Code (sem `--model`), ou um dos [`MODELOS_INICIAIS`]
    /// (os apelidos do Claude Code, que apontam para o modelo mais novo de cada família).
    pub modelo_inicial: String,
    /// O esforço das conversas novas: vazio = o padrão do Claude Code (sem `--effort`), ou um dos [`ESFORCOS_INICIAIS`].
    pub esforco_inicial: String,
    /// O Claude in Chrome nas sessões (o `--chrome` do Claude Code: o agente usa o Chrome da pessoa, com a extensão
    /// dela). Sem a chave: ligado (ver [`Preferencias::chrome`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chrome: Option<bool>,
    /// Só no Windows: a pasta onde procurar instaladores novos (`Escritorio-<versão>-setup.exe`, ver `atualizacao`);
    /// Quando escolhida, substitui as consultas ao GitHub.
    pub pasta_atualizacoes: String,
    /// Consulta automática de releases públicas. O download sempre depende de um clique.
    pub consultar_github: bool,
    /// O tema de cores (`tema::Origem`): vazio = automático (o Zed, se configurado; senão o VS Code, se instalado),
    /// "vscode" (o tema que o VS Code mostra), "vscode:<tema>" (um tema instalado no VS Code), "zed" ou "app".
    pub tema: String,
    /// O rigor da checagem de tipos do Python (o `typeCheckingMode` do pyright): vazio = segue o VS Code (o
    /// `python.analysis.typeCheckingMode` do settings.json dele; sem a chave, "off", o padrão do Pylance), ou "off",
    /// "basic", "standard", "strict".
    pub rigor_python: String,
    /// Mover arrastando na árvore da IDE pergunta antes ("Mover x para pasta?"), como o `explorer.confirmDragAndDrop`
    /// do VS Code; "Não perguntar de novo" desliga.
    pub confirmar_arrastar: bool,
    /// Como os agentes aparecem: "pessoas" (os bonecos do escritório) ou "jogadores" (jogadores de beisebol, o boné na
    /// cor do estado e uma jogada para cada estado). Outro valor (ou vazio) = pessoas.
    pub estilo_agentes: String,
    /// Os ícones dos arquivos e pastas (`ide::icones`): "zed" (o tema de ícones do Zed, ou os de uma cor só na cor do
    /// tema; o padrão, também sem a chave) ou "vscode" (os coloridos do Material Icon Theme).
    pub icones_arquivos: String,
    /// Na caixa da conversa nativa, o Ctrl+Enter envia e o Enter quebra a linha (como o `useCtrlEnterToSend` da extensão
    /// do VS Code). Desligado (o padrão): o Enter envia e o Shift+Enter quebra a linha; o Ctrl+Enter também envia.
    pub enviar_com_ctrl_enter: bool,
    /// Sugestões de próximo pedido na conversa nativa (o `--prompt-suggestions` do Claude Code): depois de cada resposta,
    /// ele prevê o próximo pedido, que aparece apagado na caixa vazia (o Tab o põe na caixa). Gasta um pouco da cota do
    /// plano. Ligado por padrão; vale para as sessões abertas depois (desligado, também não aparece nas abertas).
    pub sugestoes_de_pedido: bool,
    /// Outras IAs no Claude Code (o ChatGPT pelo Codex CLI, o Gemini pelo Antigravity CLI e o Nemotron da NVIDIA pelo
    /// Codex CLI do usuário, pelas ferramentas do servidor MCP do app; ver `outras_ias` e o crate `ponte-ias`).
    /// Desligadas por padrão. Valem para as sessões abertas depois.
    pub outras_ias: OutrasIas,
    /// Salvar sozinho na IDE (o `files.autoSave` do VS Code): vazio = desligado (o padrão), "pausa" (1 s depois da
    /// última tecla), "foco" (ao trocar de aba ou o editor perder o foco) ou "janela" (a janela do app perder o foco).
    pub salvar_sozinho: String,
    /// Formatar o arquivo pelo servidor de linguagem ao salvar com Ctrl+S (o `editor.formatOnSave`; o salvar sozinho
    /// depois de uma pausa não formata, como no VS Code). Desligado por padrão.
    pub formatar_ao_salvar: bool,
    /// O minimapa na direita do editor (o `editor.minimap.enabled`). Ligado por padrão.
    pub minimapa: bool,
    /// As linhas do bloco atual presas no alto do editor ao rolar (o `editor.stickyScroll.enabled`). Ligado por padrão.
    pub linhas_presas: bool,
    /// Uma cópia de cada versão salva (e das mudanças que chegam pelo disco) dos arquivos abertos na IDE (a "Linha do
    /// tempo" do VS Code; `ide::historico_local`). Ligado por padrão.
    pub historico_local: bool,
}

impl Preferencias {
    /// O modo do salvar sozinho (`salvar_sozinho`).
    pub fn salvar_sozinho(&self) -> SalvarSozinho {
        match self.salvar_sozinho.as_str() {
            "pausa" => SalvarSozinho::Pausa,
            "foco" => SalvarSozinho::Foco,
            "janela" => SalvarSozinho::Janela,
            _ => SalvarSozinho::Desligado,
        }
    }
}

/// Quando a IDE salva sozinha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SalvarSozinho {
    Desligado,
    Pausa,
    Foco,
    Janela,
}

/// Uma das outras IAs nas Configurações.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PrefIa {
    /// "desligado" (o padrão), "pedir" (só quando a pessoa pede) ou "auto" (`ponte_ias::Modo`).
    pub modo: String,
    /// Chamadas por dia (0 = sem limite).
    pub limite_diario: u32,
}

impl Default for PrefIa {
    fn default() -> Self {
        PrefIa { modo: ponte_ias::Modo::Desligado.chave().into(), limite_diario: ponte_ias::ajustes::LIMITE_PADRAO }
    }
}

/// As outras IAs: cada uma e o guia de quando delegar.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OutrasIas {
    pub chatgpt: PrefIa,
    pub gemini: PrefIa,
    pub nemotron: PrefIa,
    /// O modelo do Nemotron escolhido: um dos `ponte_ias::ajustes::MODELOS_NEMOTRON`, [`MODELO_OUTRO`] (o do campo
    /// [`OutrasIas::modelo_nemotron_outro`]) ou vazio (o padrão, `MODELO_NEMOTRON_PADRAO`).
    pub modelo_nemotron: String,
    /// O modelo digitado em "Outro" (qualquer um que a API da NVIDIA sirva).
    pub modelo_nemotron_outro: String,
    /// O guia que vai ao Claude Code (`--append-system-prompt`); vazio = o padrão (`ponte_ias::guia::GUIA_PADRAO`, que
    /// acompanha as versões do app).
    pub guia: String,
    /// As ferramentas de imagem locais (`pixelizar_imagem` e `comparar_imagens`, sem IA). Sem a chave: desligadas (ver
    /// [`OutrasIas::imagens_locais`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub imagens_locais: Option<bool>,
    /// O controle do computador (`computer_*`: ver a tela, o mouse e o teclado). Sem a chave: ligado (ver
    /// [`OutrasIas::controle_do_computador`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub computador: Option<bool>,
    /// O plano do ChatGPT (a chave de `ponte_ias::roteamento::PlanoChatgpt`); vazio = automático: Gratuito com o Codex
    /// instalado, Nenhum sem ele (ver [`OutrasIas::planos`]).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub plano_chatgpt: String,
    /// O plano do Google (a chave de `ponte_ias::roteamento::PlanoGoogle`); vazio = automático, como o do ChatGPT.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub plano_google: String,
    /// Quem faz o quê: as tarefas em que a pessoa trocou a recomendação (pela chave da tarefa); o resto segue a
    /// recomendada (`ponte_ias::roteamento`).
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub quem_faz_o_que: ponte_ias::roteamento::Escolhas,
    /// O modelo do ChatGPT escolhido: vazio (o padrão do Codex, sem `-m`), um dos `ponte_ias::ajustes::MODELOS_CHATGPT`
    /// ou [`MODELO_OUTRO`] (o de [`OutrasIas::modelo_chatgpt_outro`]).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub modelo_chatgpt: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub modelo_chatgpt_outro: String,
    /// O modelo do Gemini escolhido: vazio (o padrão do Antigravity, sem `--model`), um dos
    /// `ponte_ias::ajustes::MODELOS_GEMINI` ou [`MODELO_OUTRO`] (o de [`OutrasIas::modelo_gemini_outro`]).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub modelo_gemini: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub modelo_gemini_outro: String,
    /// As IAs cadastradas pela pessoa (Suas IAs: um serviço com o Responses API, pelo Codex CLI dela).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub proprias: Vec<PrefPropria>,
}

/// Uma IA cadastrada nas Configurações (ver `ponte_ias::ajustes::IaPropria`; a chave fica numa variável de ambiente da
/// pessoa, e aqui só o nome dela).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PrefPropria {
    pub id: String,
    pub nome: String,
    pub url: String,
    pub variavel: String,
    pub modelo: String,
    pub imagens: bool,
    pub para_que: String,
    /// O modo e o limite do dia.
    #[serde(flatten)]
    pub ia: PrefIa,
}

impl PrefPropria {
    /// O cadastro como o servidor o recebe.
    pub fn cadastro(&self) -> ponte_ias::ajustes::IaPropria {
        ponte_ias::ajustes::IaPropria {
            id: self.id.clone(),
            nome: self.nome.trim().to_string(),
            url: self.url.trim().to_string(),
            variavel: self.variavel.trim().to_string(),
            modelo: self.modelo.trim().to_string(),
            imagens: self.imagens,
            para_que: self.para_que.trim().to_string(),
            ajustes: ponte_ias::AjustesIa { modo: ponte_ias::Modo::da_chave(&self.ia.modo), limite_diario: self.ia.limite_diario, programa: None },
        }
    }
}

/// A escolha "Outro" no modelo do Nemotron, do ChatGPT e do Gemini.
pub const MODELO_OUTRO: &str = "outro";

/// Os ajustes de uma cadastrada que não existe (mais): desligada.
static IA_DESLIGADA: PrefIa = PrefIa { modo: String::new(), limite_diario: 0 };

/// O modelo que vale numa escolha: vazio (o padrão do programa), o digitado em "Outro", ou o escolhido.
fn modelo_escolhido(escolha: &str, outro: &str) -> String {
    match escolha.trim() {
        MODELO_OUTRO => outro.trim().to_string(),
        m => m.to_string(),
    }
}

impl OutrasIas {
    pub fn da(&self, ia: ponte_ias::Ia) -> &PrefIa {
        match ia {
            ponte_ias::Ia::Chatgpt => &self.chatgpt,
            ponte_ias::Ia::Gemini => &self.gemini,
            ponte_ias::Ia::Nemotron => &self.nemotron,
            ponte_ias::Ia::Propria(id) => self.proprias.iter().find(|p| p.id == id.texto()).map(|p| &p.ia).unwrap_or(&IA_DESLIGADA),
        }
    }

    /// Os ajustes de uma IA para mudar (`None`: uma cadastrada que não existe mais).
    pub fn da_mut(&mut self, ia: ponte_ias::Ia) -> Option<&mut PrefIa> {
        match ia {
            ponte_ias::Ia::Chatgpt => Some(&mut self.chatgpt),
            ponte_ias::Ia::Gemini => Some(&mut self.gemini),
            ponte_ias::Ia::Nemotron => Some(&mut self.nemotron),
            ponte_ias::Ia::Propria(id) => self.proprias.iter_mut().find(|p| p.id == id.texto()).map(|p| &mut p.ia),
        }
    }

    /// O cadastro de uma IA cadastrada, pelo id.
    pub fn propria(&self, id: &str) -> Option<&PrefPropria> {
        self.proprias.iter().find(|p| p.id == id)
    }

    /// Os nomes das cadastradas (o id e o nome), para o núcleo (os cartões, a atividade e as permissões).
    pub fn nomes_das_ias(&self) -> Vec<(String, String)> {
        self.proprias.iter().map(|p| (p.id.clone(), p.nome.trim().to_string())).collect()
    }

    /// O modelo do ChatGPT que vai ao servidor (vazio: o padrão do Codex).
    pub fn modelo_chatgpt(&self) -> String {
        modelo_escolhido(&self.modelo_chatgpt, &self.modelo_chatgpt_outro)
    }

    /// O modelo do Gemini que vai ao servidor (vazio: o padrão do Antigravity).
    pub fn modelo_gemini(&self) -> String {
        modelo_escolhido(&self.modelo_gemini, &self.modelo_gemini_outro)
    }

    /// A escolha do modelo do Nemotron nas Configurações (vazio vira o padrão).
    pub fn escolha_do_modelo(&self) -> &str {
        let m = self.modelo_nemotron.trim();
        if m.is_empty() { ponte_ias::ajustes::MODELO_NEMOTRON_PADRAO } else { m }
    }

    /// O modelo do Nemotron que vai ao servidor: o escolhido, ou o digitado em "Outro" (vazio: o padrão).
    pub fn modelo_nemotron(&self) -> String {
        let m = match self.escolha_do_modelo() {
            MODELO_OUTRO => self.modelo_nemotron_outro.trim(),
            m => m,
        };
        if m.is_empty() { ponte_ias::ajustes::MODELO_NEMOTRON_PADRAO.to_string() } else { m.to_string() }
    }

    /// O modo de uma IA (um valor desconhecido: desligado).
    pub fn modo(&self, ia: ponte_ias::Ia) -> ponte_ias::Modo {
        ponte_ias::Modo::da_chave(&self.da(ia).modo)
    }

    /// As ferramentas de imagem locais estão ligadas? (Desligadas por padrão: ligadas, toda sessão ganha o servidor MCP
    /// do app e o guia no prompt.)
    pub fn imagens_locais(&self) -> bool {
        self.imagens_locais.unwrap_or(false)
    }

    /// O controle do computador está ligado? (Ligado por padrão; só vale onde há como, ver `ponte_ias::computador`.)
    pub fn controle_do_computador(&self) -> bool {
        self.computador.unwrap_or(true)
    }

    /// O guia como aparece para editar: o gravado, ou o padrão.
    pub fn texto_do_guia(&self) -> &str {
        if self.guia.trim().is_empty() { ponte_ias::guia::GUIA_PADRAO } else { &self.guia }
    }

    /// Grava o guia editado: igual ao padrão (ou vazio), fica vazio (e segue o padrão das versões novas).
    pub fn mudar_guia(&mut self, texto: &str) {
        self.guia = if texto.trim().is_empty() || texto.trim() == ponte_ias::guia::GUIA_PADRAO.trim() { String::new() } else { texto.to_string() };
    }

    /// Os planos que valem: os escolhidos; sem escolha (ou com uma chave desconhecida), Gratuito se o programa da IA
    /// está instalado (`instalado`) e Nenhum se não está.
    pub fn planos(&self, instalado: impl Fn(ponte_ias::Ia) -> bool) -> ponte_ias::roteamento::Planos {
        use ponte_ias::roteamento::{PlanoChatgpt, PlanoGoogle, Planos};
        let chatgpt = PlanoChatgpt::da_chave(&self.plano_chatgpt).unwrap_or(if instalado(ponte_ias::Ia::Chatgpt) { PlanoChatgpt::Gratuito } else { PlanoChatgpt::Nenhum });
        let google = PlanoGoogle::da_chave(&self.plano_google).unwrap_or(if instalado(ponte_ias::Ia::Gemini) { PlanoGoogle::Gratuito } else { PlanoGoogle::Nenhum });
        Planos { chatgpt, google }
    }

    /// Os ajustes do servidor (a pasta de dados das outras IAs, o idioma das mensagens dele e os planos que valem).
    pub fn ajustes(&self, dados: std::path::PathBuf, idioma: &str, planos: ponte_ias::roteamento::Planos) -> ponte_ias::Ajustes {
        let ia = |i: ponte_ias::Ia| ponte_ias::AjustesIa { modo: self.modo(i), limite_diario: self.da(i).limite_diario, programa: None };
        ponte_ias::Ajustes {
            dados,
            idioma: idioma.to_string(),
            chatgpt: ia(ponte_ias::Ia::Chatgpt),
            gemini: ia(ponte_ias::Ia::Gemini),
            nemotron: ia(ponte_ias::Ia::Nemotron),
            modelo_nemotron: self.modelo_nemotron(),
            tempo_maximo_s: 0,
            ferramentas_de_imagem: self.imagens_locais(),
            controle_do_computador: self.controle_do_computador(),
            pid_do_app: std::process::id(),
            planos,
            escolhas: self.quem_faz_o_que.clone(),
            modelo_chatgpt: self.modelo_chatgpt(),
            modelo_gemini: self.modelo_gemini(),
            proprias: self.proprias.iter().map(PrefPropria::cadastro).collect(),
        }
    }
}

impl Default for Preferencias {
    fn default() -> Self {
        // os avisos ligados de saída: o sino e a notificação de "precisa de você" são o que traz você de volta
        Preferencias { mostrar_uso: false, quebra_de_linha: true, guardar_nao_salvos: true, notificacoes: true, sons: true, volume: 60, idioma: "auto".into(), editor: String::new(), editor_comando: String::new(), terminal_embaixo: true, lugar_conversa: String::new(), controle_remoto: false, abrir_sessoes: "terminal".into(), modo_inicial: String::new(), modelo_inicial: String::new(), esforco_inicial: String::new(), chrome: None, pasta_atualizacoes: String::new(), consultar_github: true, tema: String::new(), rigor_python: String::new(), confirmar_arrastar: true, estilo_agentes: "pessoas".into(), icones_arquivos: "zed".into(), enviar_com_ctrl_enter: false, sugestoes_de_pedido: true, outras_ias: OutrasIas::default(), salvar_sozinho: String::new(), formatar_ao_salvar: false, minimapa: true, linhas_presas: true, historico_local: true }
    }
}

impl Global for Preferencias {}

/// Os modos da preferência "Modo de permissão inicial" (vazio = o padrão do Claude Code; o bypass não entra).
pub const MODOS_INICIAIS: [&str; 5] = ["", "auto", "default", "acceptEdits", "plan"];

/// Os modelos oferecidos para as conversas novas (vazio: o padrão do Claude Code).
pub const MODELOS_INICIAIS: [&str; 7] = ["", "fable", "opus", "opus[1m]", "sonnet", "sonnet[1m]", "haiku"];

/// Os esforços oferecidos para as conversas novas (vazio: o padrão do Claude Code).
pub const ESFORCOS_INICIAIS: [&str; 6] = ["", "low", "medium", "high", "xhigh", "max"];

fn arquivo() -> std::path::PathBuf {
    nucleo::Config::padrao().dados.join("preferencias.json")
}

impl Preferencias {
    pub fn pasta_de_atualizacao(&self) -> &str {
        if cfg!(windows) { self.pasta_atualizacoes.trim() } else { "" }
    }

    pub fn carregar() -> Preferencias {
        std::fs::read_to_string(arquivo()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn gravar(&self) {
        let arq = arquivo();
        if let Some(d) = arq.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let tmp = arq.with_extension("json.tmp");
        if std::fs::write(&tmp, serde_json::to_vec_pretty(self).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, &arq);
        }
    }

    /// As sessões novas abrem na conversa nativa (e não no terminal)?
    pub fn sessoes_na_conversa(&self) -> bool {
        self.abrir_sessoes == "conversa"
    }

    /// O modo de permissão das conversas novas, se é um dos oferecidos (senão, o padrão do Claude Code: vazio).
    pub fn modo_inicial(&self) -> &str {
        if MODOS_INICIAIS.contains(&self.modo_inicial.as_str()) { &self.modo_inicial } else { "" }
    }

    /// O modelo das conversas novas, se é um dos oferecidos (senão, o padrão do Claude Code: vazio).
    pub fn modelo_inicial(&self) -> &str {
        if MODELOS_INICIAIS.contains(&self.modelo_inicial.as_str()) { &self.modelo_inicial } else { "" }
    }

    /// O Claude in Chrome vai às sessões? (Ligado por padrão.)
    pub fn chrome(&self) -> bool {
        self.chrome.unwrap_or(true)
    }

    /// O esforço das conversas novas, se é um dos oferecidos (senão, o padrão do Claude Code: vazio).
    pub fn esforco_inicial(&self) -> &str {
        if ESFORCOS_INICIAIS.contains(&self.esforco_inicial.as_str()) { &self.esforco_inicial } else { "" }
    }

    /// Onde a conversa fica (com as preferências de antes, o que dizia o `terminal_embaixo`).
    pub fn lugar(&self) -> crate::lugar_conversa::Lugar {
        crate::lugar_conversa::do_guardado(&self.lugar_conversa, self.terminal_embaixo)
    }

    /// Muda onde as sessões abrem (e a preferência de antes junto, para uma versão antiga abrir no lugar mais parecido).
    pub fn mudar_lugar(&mut self, l: crate::lugar_conversa::Lugar) {
        self.lugar_conversa = l.chave().to_string();
        self.terminal_embaixo = crate::lugar_conversa::terminal_embaixo(l);
    }

    /// Os agentes aparecem como jogadores de beisebol (e não como as pessoas do escritório, o padrão)?
    pub fn jogadores(&self) -> bool {
        self.estilo_agentes == "jogadores"
    }

    /// Os ícones dos arquivos são os coloridos do VS Code (e não os do Zed, o padrão)?
    pub fn icones_do_vscode(&self) -> bool {
        self.icones_arquivos == "vscode"
    }

    pub fn global(cx: &App) -> &Preferencias {
        cx.global::<Preferencias>()
    }

    /// Muda e grava. Mudar o idioma troca o texto de todas as janelas na hora.
    pub fn mudar(cx: &mut App, f: impl FnOnce(&mut Preferencias)) {
        let mut p = cx.global::<Preferencias>().clone();
        let (idioma, jogadores, icones) = (p.idioma.clone(), p.jogadores(), p.icones_do_vscode());
        f(&mut p);
        p.gravar();
        let mudou_idioma = p.idioma != idioma;
        let mudou_estilo = p.jogadores() != jogadores || p.icones_do_vscode() != icones;
        nucleo::conversa::definir_nomes_das_ias(p.outras_ias.nomes_das_ias());
        cx.set_global(p);
        if mudou_idioma {
            aplicar_idioma(cx);
        }
        // o idioma troca o texto, o estilo dos agentes troca os bonecos e o dos ícones, os ícones, em todas as janelas
        if mudou_idioma || mudou_estilo {
            cx.refresh_windows();
        }
    }
}

/// Põe a interface no idioma da preferência ("auto" segue o do sistema): os textos do app (`traducao`) e os dos
/// componentes do gpui-kit (a busca no editor, as linhas recolhidas do diff).
pub fn aplicar_idioma(cx: &App) {
    let i = traducao::da_preferencia(&Preferencias::global(cx).idioma);
    traducao::definir(i);
    gpui_kit::component::set_locale(i.etiqueta());
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::lugar_conversa::Lugar;

    #[test]
    fn lugar_da_conversa_migra_do_terminal_embaixo() {
        // as preferências de uma versão anterior: só o terminalEmbaixo
        let antigas: Preferencias = serde_json::from_str(r#"{"terminalEmbaixo": false, "volume": 30}"#).unwrap();
        assert_eq!(antigas.lugar(), Lugar::Janela);
        assert_eq!(antigas.volume, 30);
        let antigas: Preferencias = serde_json::from_str(r#"{"terminalEmbaixo": true}"#).unwrap();
        assert_eq!(antigas.lugar(), Lugar::Embaixo);
        // sem nada: o painel embaixo (o padrão de sempre)
        assert_eq!(Preferencias::default().lugar(), Lugar::Embaixo);
        // mudar grava as duas chaves
        let mut p = antigas;
        p.mudar_lugar(Lugar::Editor);
        let j = serde_json::to_value(&p).unwrap();
        assert_eq!(j["lugarConversa"], "editor");
        assert_eq!(j["terminalEmbaixo"], true);
        let lida: Preferencias = serde_json::from_value(j).unwrap();
        assert_eq!(lida.lugar(), Lugar::Editor);
        p.mudar_lugar(Lugar::Janela);
        assert_eq!((p.lugar(), p.terminal_embaixo), (Lugar::Janela, false));
        // uma chave que esta versão não conhece não estraga as outras preferências
        let futura: Preferencias = serde_json::from_str(r#"{"lugarConversa": "lateral", "terminalEmbaixo": true, "volume": 10}"#).unwrap();
        assert_eq!((futura.lugar(), futura.volume), (Lugar::Embaixo, 10));
    }

    #[test]
    fn modelo_e_esforco_iniciais_padrao_do_claude_code_e_so_os_oferecidos() {
        let p = Preferencias::default();
        assert_eq!((p.modelo_inicial(), p.esforco_inicial()), ("", ""));
        let antigas: Preferencias = serde_json::from_str(r#"{"modo_inicial": "auto"}"#).unwrap();
        assert_eq!((antigas.modelo_inicial(), antigas.esforco_inicial()), ("", ""));
        let p = Preferencias { modelo_inicial: "sonnet[1m]".into(), esforco_inicial: "xhigh".into(), ..Preferencias::default() };
        assert_eq!((p.modelo_inicial(), p.esforco_inicial()), ("sonnet[1m]", "xhigh"));
        let ruim = Preferencias { modelo_inicial: "x --y".into(), esforco_inicial: "ultra".into(), ..Preferencias::default() };
        assert_eq!((ruim.modelo_inicial(), ruim.esforco_inicial()), ("", ""));
    }

    #[test]
    fn modo_inicial_padrao_do_claude_code_e_so_os_oferecidos() {
        assert_eq!(Preferencias::default().modo_inicial(), "");
        // as de uma versão anterior não têm a chave
        let antigas: Preferencias = serde_json::from_str(r#"{"shell": "pwsh"}"#).unwrap();
        assert_eq!(antigas.modo_inicial(), "");
        let auto: Preferencias = serde_json::from_str(r#"{"modoInicial": "auto"}"#).unwrap();
        assert_eq!(auto.modo_inicial(), "auto");
        assert_eq!(serde_json::to_value(&auto).unwrap()["modoInicial"], "auto");
        let bypass: Preferencias = serde_json::from_str(r#"{"modoInicial": "bypassPermissions"}"#).unwrap();
        assert_eq!(bypass.modo_inicial(), "");
    }

    #[test]
    fn estilo_dos_agentes_pessoas_por_padrao() {
        assert!(!Preferencias::default().jogadores());
        // as preferências de antes não têm a chave: as pessoas do escritório
        let antigas: Preferencias = serde_json::from_str(r#"{"volume": 30}"#).unwrap();
        assert!(!antigas.jogadores());
        let jogadores: Preferencias = serde_json::from_str(r#"{"estiloAgentes": "jogadores"}"#).unwrap();
        assert!(jogadores.jogadores());
        assert_eq!(serde_json::to_value(&jogadores).unwrap()["estiloAgentes"], "jogadores");
    }

    #[test]
    fn icones_do_zed_por_padrao() {
        assert!(!Preferencias::default().icones_do_vscode());
        // as preferências de antes não têm a chave: os do Zed
        let antigas: Preferencias = serde_json::from_str(r#"{"volume": 30}"#).unwrap();
        assert!(!antigas.icones_do_vscode());
        let vscode: Preferencias = serde_json::from_str(r#"{"iconesArquivos": "vscode"}"#).unwrap();
        assert!(vscode.icones_do_vscode());
        assert_eq!(serde_json::to_value(&vscode).unwrap()["iconesArquivos"], "vscode");
        let outro: Preferencias = serde_json::from_str(r#"{"iconesArquivos": "bobagem"}"#).unwrap();
        assert!(!outro.icones_do_vscode());
    }

    #[test]
    fn enviar_com_enter_por_padrao_e_ctrl_enter_quando_escolhido() {
        assert!(!Preferencias::default().enviar_com_ctrl_enter);
        // as de uma versão anterior não têm a chave: o Enter envia
        let antigas: Preferencias = serde_json::from_str(r#"{"shell": "pwsh"}"#).unwrap();
        assert!(!antigas.enviar_com_ctrl_enter);
        let ctrl: Preferencias = serde_json::from_str(r#"{"enviarComCtrlEnter": true}"#).unwrap();
        assert!(ctrl.enviar_com_ctrl_enter);
        assert_eq!(serde_json::to_value(&ctrl).unwrap()["enviarComCtrlEnter"], true);
    }

    #[test]
    fn outras_ias_desligadas_por_padrao_e_nas_preferencias_antigas() {
        use ponte_ias::{Ia, Modo};
        let p = Preferencias::default();
        for ia in Ia::TODAS {
            assert_eq!(p.outras_ias.modo(ia), Modo::Desligado);
            assert_eq!(p.outras_ias.da(ia).limite_diario, 20);
        }
        assert_eq!(p.outras_ias.texto_do_guia(), ponte_ias::guia::GUIA_PADRAO);
        // as de uma versão anterior não têm a chave
        let antigas: Preferencias = serde_json::from_str(r#"{"shell": "pwsh"}"#).unwrap();
        assert_eq!(antigas.outras_ias, OutrasIas::default());
        // só uma parte gravada: o resto no padrão; um modo desconhecido vale como desligado
        let parte: Preferencias = serde_json::from_str(r#"{"outrasIas": {"gemini": {"modo": "pedir"}, "chatgpt": {"modo": "sempre", "limiteDiario": 3}}}"#).unwrap();
        assert_eq!(parte.outras_ias.modo(Ia::Gemini), Modo::Pedir);
        assert_eq!(parte.outras_ias.gemini.limite_diario, 20);
        assert_eq!(parte.outras_ias.modo(Ia::Chatgpt), Modo::Desligado);
        assert_eq!(parte.outras_ias.chatgpt.limite_diario, 3);
        // de ida e volta
        let j = serde_json::to_value(&parte).unwrap();
        assert_eq!(j["outrasIas"]["gemini"]["modo"], "pedir");
        assert_eq!(serde_json::from_value::<Preferencias>(j.clone()).unwrap().outras_ias, parte.outras_ias);
        // os ajustes do servidor
        let a = parte.outras_ias.ajustes(std::path::PathBuf::from("/d/outras-ias"), "en", Default::default());
        assert_eq!((a.gemini.modo, a.chatgpt.modo, a.chatgpt.limite_diario, a.idioma.as_str()), (Modo::Pedir, Modo::Desligado, 3, "en"));
        // as ferramentas de imagem locais: desligadas sem a chave; ligadas, vão ligadas ao servidor
        assert!(!p.outras_ias.imagens_locais() && !a.ferramentas_de_imagem);
        assert!(!j["outrasIas"].as_object().unwrap().contains_key("imagensLocais"));
        let com: Preferencias = serde_json::from_str(r#"{"outrasIas": {"imagensLocais": true}}"#).unwrap();
        assert!(com.outras_ias.imagens_locais());
        assert!(com.outras_ias.ajustes(std::path::PathBuf::from("/d"), "pt", Default::default()).ferramentas_de_imagem);
        // o controle do computador e o Claude in Chrome: ligados sem a chave; desligados, vão desligados
        assert!(p.outras_ias.controle_do_computador() && a.controle_do_computador && p.chrome());
        // o servidor sabe o PID deste app (que sai da frente das ações no controle do computador)
        assert_eq!(a.pid_do_app, std::process::id());
        assert!(!j["outrasIas"].as_object().unwrap().contains_key("computador"));
        let sem: Preferencias = serde_json::from_str(r#"{"chrome": false, "outrasIas": {"computador": false}}"#).unwrap();
        assert!(!sem.chrome() && !sem.outras_ias.controle_do_computador());
        assert!(!sem.outras_ias.ajustes(std::path::PathBuf::from("/d"), "pt", Default::default()).controle_do_computador);
        assert_eq!((a.nemotron.modo, a.nemotron.limite_diario), (Modo::Desligado, 20));
        assert_eq!(a.modelo_nemotron, ponte_ias::ajustes::MODELO_NEMOTRON_PADRAO);
    }

    #[test]
    fn o_modelo_do_nemotron_escolhido_ou_digitado() {
        use ponte_ias::ajustes::MODELO_NEMOTRON_PADRAO;
        let mut o = OutrasIas::default();
        assert_eq!((o.escolha_do_modelo(), o.modelo_nemotron().as_str()), (MODELO_NEMOTRON_PADRAO, MODELO_NEMOTRON_PADRAO));
        o.modelo_nemotron = "nvidia/nemotron-3-ultra-550b-a55b".into();
        assert_eq!(o.modelo_nemotron(), "nvidia/nemotron-3-ultra-550b-a55b");
        // "Outro": o digitado; vazio, o padrão
        o.modelo_nemotron = MODELO_OUTRO.into();
        assert_eq!(o.modelo_nemotron(), MODELO_NEMOTRON_PADRAO);
        o.modelo_nemotron_outro = " moonshotai/kimi-k3.1-pro ".into();
        assert_eq!(o.modelo_nemotron(), "moonshotai/kimi-k3.1-pro");
        assert_eq!(o.ajustes(std::path::PathBuf::from("/d"), "pt", Default::default()).modelo_nemotron, "moonshotai/kimi-k3.1-pro");
        // gravado e lido de volta
        let j = serde_json::to_value(&o).unwrap();
        assert_eq!(j["modeloNemotron"], "outro");
        assert_eq!(serde_json::from_value::<OutrasIas>(j).unwrap(), o);
    }

    #[test]
    fn planos_e_quem_faz_o_que_de_ida_e_volta() {
        use ponte_ias::Ia;
        use ponte_ias::roteamento::{Escolha, PlanoChatgpt, PlanoGoogle, Planos};
        let mut o = OutrasIas::default();
        // sem escolha: Gratuito com o programa instalado, Nenhum sem ele
        assert_eq!(o.planos(|ia| ia == Ia::Chatgpt), Planos { chatgpt: PlanoChatgpt::Gratuito, google: PlanoGoogle::Nenhum });
        assert_eq!(o.planos(|_| false), Planos { chatgpt: PlanoChatgpt::Nenhum, google: PlanoGoogle::Nenhum });
        let j = serde_json::to_value(&o).unwrap();
        assert!(!j.as_object().unwrap().contains_key("planoChatgpt") && !j.as_object().unwrap().contains_key("quemFazOQue"));
        // o caso Go + Gratuito, com uma tarefa trocada
        o.plano_chatgpt = "go".into();
        o.plano_google = "gratuito".into();
        o.quem_faz_o_que.insert("volume".into(), Escolha { principal: Some(Ia::Gemini), alternativa: None });
        let planos = o.planos(|_| false);
        assert_eq!(planos, Planos { chatgpt: PlanoChatgpt::Go, google: PlanoGoogle::Gratuito });
        let j = serde_json::to_value(&o).unwrap();
        assert_eq!((j["planoChatgpt"].as_str(), j["planoGoogle"].as_str()), (Some("go"), Some("gratuito")));
        assert_eq!(j["quemFazOQue"]["volume"], serde_json::json!({"principal": "gemini", "alternativa": null}));
        let lido: OutrasIas = serde_json::from_value(j).unwrap();
        assert_eq!(lido, o);
        let a = lido.ajustes(std::path::PathBuf::from("/d"), "pt", planos);
        assert_eq!((a.planos, a.escolhas["volume"].principal), (planos, Some(Ia::Gemini)));
        // uma chave desconhecida (de outra versão) vale como automático
        o.plano_google = "ultra-mega".into();
        assert_eq!(o.planos(|_| true).google, PlanoGoogle::Gratuito);
    }

    #[test]
    fn o_guia_igual_ao_padrao_fica_vazio() {
        let mut o = OutrasIas::default();
        o.mudar_guia("Use o Gemini para PDFs.");
        assert_eq!(o.texto_do_guia(), "Use o Gemini para PDFs.");
        o.mudar_guia(&format!("{}\n", ponte_ias::guia::GUIA_PADRAO));
        assert!(o.guia.is_empty());
        o.mudar_guia("   ");
        assert_eq!(o.texto_do_guia(), ponte_ias::guia::GUIA_PADRAO);
    }

    #[test]
    fn mover_arrastando_pergunta_por_padrao() {
        assert!(Preferencias::default().confirmar_arrastar);
        let antigas: Preferencias = serde_json::from_str(r#"{"shell": "pwsh"}"#).unwrap();
        assert!(antigas.confirmar_arrastar);
        let desligado: Preferencias = serde_json::from_str(r#"{"confirmarArrastar": false}"#).unwrap();
        assert!(!desligado.confirmar_arrastar);
    }

    #[test]
    fn os_modelos_do_chatgpt_e_do_gemini_e_as_ias_cadastradas() {
        use ponte_ias::{Ia, Modo};
        let mut o = OutrasIas::default();
        let a = o.ajustes(std::path::PathBuf::from("/d"), "pt", Default::default());
        assert_eq!((a.modelo_chatgpt(), a.modelo_gemini()), (None, None));
        o.modelo_chatgpt = "gpt-6.2-sol".into();
        o.modelo_gemini = MODELO_OUTRO.into();
        o.modelo_gemini_outro = " gemini-4-carbon-high ".into();
        let a = o.ajustes(std::path::PathBuf::from("/d"), "pt", Default::default());
        assert_eq!((a.modelo_chatgpt(), a.modelo_gemini()), (Some("gpt-6.2-sol"), Some("gemini-4-carbon-high")));
        // o "Outro" vazio: o padrão
        o.modelo_gemini_outro.clear();
        assert_eq!(o.ajustes(std::path::PathBuf::from("/d"), "pt", Default::default()).modelo_gemini(), None);
        // uma cadastrada: o modo em texto (um valor desconhecido não estraga nada), de ida e volta
        o.proprias.push(PrefPropria {
            id: "exemplo_pref".into(),
            nome: " Exemplo IA ".into(),
            url: "https://api.exemplo.com/v1".into(),
            variavel: "EXEMPLO_API_KEY".into(),
            modelo: "exemplo-chat-v2".into(),
            imagens: true,
            para_que: "resumos".into(),
            ia: PrefIa { modo: "pedir".into(), limite_diario: 5 },
        });
        let ia = Ia::da_chave("exemplo_pref").unwrap();
        assert_eq!((o.modo(ia), o.da(ia).limite_diario), (Modo::Pedir, 5));
        o.da_mut(ia).unwrap().modo = "auto".into();
        let j = serde_json::to_value(&o).unwrap();
        assert_eq!(j["proprias"][0]["modo"], "auto");
        assert_eq!(j["proprias"][0]["limiteDiario"], 5);
        assert_eq!(serde_json::from_value::<OutrasIas>(j).unwrap(), o);
        let estranha: OutrasIas = serde_json::from_str(r#"{"proprias": [{"id": "x_y", "modo": "sempre"}]}"#).unwrap();
        assert_eq!(estranha.modo(Ia::da_chave("x_y").unwrap()), Modo::Desligado);
        // nos ajustes do servidor: o cadastro aparado, o modo e o limite
        let a = o.ajustes(std::path::PathBuf::from("/d"), "pt", Default::default());
        let p = a.propria(ia).unwrap();
        assert_eq!((p.nome.as_str(), p.imagens, p.ajustes.modo, p.ajustes.limite_diario), ("Exemplo IA", true, Modo::Auto, 5));
        assert_eq!(a.todas().last(), Some(&ia));
        assert_eq!(o.nomes_das_ias(), [("exemplo_pref".to_string(), "Exemplo IA".to_string())]);
        // removida: desligada
        o.proprias.clear();
        assert_eq!(o.modo(ia), Modo::Desligado);
        assert!(o.da_mut(ia).is_none());
    }
}
