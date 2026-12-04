//! As alterações não salvas ficam guardadas (o "hot exit" do VS Code): o texto de cada aba com mudança sem salvar vai
//! para `<dados>/nao-salvos/<hash da sala e do caminho>.json` (com a sala, o caminho e a versão do disco em que a
//! edição se baseia) ~1,5 s depois da última tecla, ao trocar de sala e ao fechar o app. Ao reabrir a sala, a aba volta
//! com esse texto e o ● de modificado; se o arquivo mudou no disco desde então, a aba avisa (Comparar · Manter a minha ·
//! Usar a do disco). Salvar, descartar ("Fechar sem salvar", "Usar a do disco") ou desfazer até o texto do disco apaga
//! o guardado. Com a opção desligada (Configurações > Editor), nada é guardado enquanto se edita e fechar a janela
//! pergunta (Salvar tudo · Não salvar · Cancelar); trocar de sala e a atualização (que fecha o app sozinha) guardam
//! mesmo assim, para não perder o texto.

use super::{escrita, Aba, Conteudo, Ide, Vista};
use gpui::{App, AppContext, Context, Window};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// A pasta dos guardados, dentro da pasta de dados do app.
pub const PASTA: &str = "nao-salvos";
/// Quanto tempo depois da última tecla o texto é guardado.
pub const PAUSA: Duration = Duration::from_millis(1_500);
/// A referência das abas "Comparar" (o disco x o texto não salvo); não são lembradas.
pub const COMPARAR: &str = "~comparar";

/// O texto não salvo de um arquivo.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Guardado {
    /// A sala (a chave de `lembrar::chave`).
    pub raiz: String,
    /// O caminho da aba (relativo à sala, com "/", ou absoluto).
    pub caminho: String,
    /// A versão do disco em que a edição se baseia (`escrita::versao_de`); None: o arquivo não existia.
    pub versao: Option<String>,
    /// Quando foi guardado (ms).
    pub em: i64,
    pub texto: String,
}

/// Como está o arquivo no disco em relação à base do texto guardado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disco {
    Igual,
    Mudou,
    Sumiu,
}

/// Compara a versão do disco de agora com a base do guardado.
pub fn conferir(base: Option<&str>, agora: Option<&str>) -> Disco {
    match agora {
        None => Disco::Sumiu,
        Some(v) if Some(v) == base => Disco::Igual,
        Some(_) => Disco::Mudou,
    }
}

/// FNV-1a de 64 bits (estável entre versões do Rust, ao contrário do `DefaultHasher`).
fn fnv(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// O nome do arquivo do guardado de `caminho` na sala `raiz`.
pub fn nome_do_arquivo(raiz: &str, caminho: &str) -> String {
    format!("{:016x}.json", fnv(&format!("{raiz}\n{caminho}")))
}

/// A pasta dos guardados.
pub struct Guarda {
    pasta: PathBuf,
}

impl Guarda {
    pub fn nova() -> Guarda {
        Guarda::em(nucleo::Config::padrao().dados.join(PASTA))
    }

    pub fn em(pasta: PathBuf) -> Guarda {
        Guarda { pasta }
    }

    /// Grava (escrita atômica: temporário + rename). `false` se não deu.
    pub fn gravar(&self, g: &Guardado) -> bool {
        if std::fs::create_dir_all(&self.pasta).is_err() {
            return false;
        }
        let Ok(texto) = serde_json::to_string(g) else { return false };
        let arq = self.pasta.join(nome_do_arquivo(&g.raiz, &g.caminho));
        let tmp = arq.with_extension("json.tmp");
        std::fs::write(&tmp, texto).is_ok() && std::fs::rename(&tmp, &arq).is_ok()
    }

    pub fn apagar(&self, raiz: &str, caminho: &str) {
        let _ = std::fs::remove_file(self.pasta.join(nome_do_arquivo(raiz, caminho)));
    }

    /// Os guardados de uma sala, por caminho (arquivo corrompido é ignorado).
    pub fn da_sala(&self, raiz: &str) -> Vec<Guardado> {
        let Ok(dir) = std::fs::read_dir(&self.pasta) else { return Vec::new() };
        let mut v: Vec<Guardado> = dir
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| std::fs::read_to_string(e.path()).ok())
            .filter_map(|t| serde_json::from_str::<Guardado>(&t).ok())
            .filter(|g| g.raiz == raiz && !g.caminho.is_empty())
            .collect();
        v.sort_by(|a, b| a.caminho.cmp(&b.caminho));
        v
    }
}

/// As abas de arquivo com texto a guardar agora: `(índice, sujo)` da primeira aba de cada caminho com edição parada
/// há `PAUSA` (ou qualquer edição, com `tudo`); com `tudo`, também as sujas ainda não guardadas.
pub fn a_guardar(abas: &[(String, Option<Instant>, bool, bool)], agora: Instant, tudo: bool) -> Vec<(usize, bool)> {
    let mut vistos = HashSet::new();
    let mut v = Vec::new();
    for (i, (caminho, editado, sujo, guardado)) in abas.iter().enumerate() {
        let vez = match editado {
            Some(t) => tudo || agora.saturating_duration_since(*t) >= PAUSA,
            None => tudo && *sujo && !*guardado,
        };
        if vez && vistos.insert(caminho.clone()) {
            v.push((i, *sujo));
        }
    }
    v
}

impl Ide {
    /// Guarda (ou apaga) o texto não salvo das abas editadas. `tudo`: já, todas (ao trocar de sala e ao sair); senão,
    /// só as paradas há `PAUSA`, e só com a opção ligada.
    pub fn guardar_nao_salvos(&mut self, tudo: bool, cx: &App) {
        if self.nao_guardar || (!tudo && !crate::preferencias::Preferencias::global(cx).guardar_nao_salvos) {
            return;
        }
        let lista: Vec<(String, Option<Instant>, bool, bool)> = self
            .abas
            .iter()
            .map(|a| {
                let editor = a.diff.is_none() && matches!(a.vista, Vista::Editor(_));
                // as que não são editores de arquivo não entram (caminho vazio não se repete por acaso: tudo None)
                if editor { (a.caminho.clone(), a.editado, a.sujo, a.guardado) } else { (String::new(), None, false, true) }
            })
            .collect();
        let raiz = self.lembrar.chave().to_string();
        for (i, sujo) in a_guardar(&lista, Instant::now(), tudo) {
            let a = &self.abas[i];
            let Vista::Editor(ed) = &a.vista else { continue };
            let caminho = a.caminho.clone();
            let ok = if sujo {
                let g = Guardado { raiz: raiz.clone(), caminho: caminho.clone(), versao: a.versao.clone(), em: crate::escritorio::agora_ms(), texto: ed.read(cx).value().to_string() };
                self.guarda.gravar(&g)
            } else {
                self.guarda.apagar(&raiz, &caminho);
                true
            };
            for b in self.abas.iter_mut().filter(|b| b.diff.is_none() && b.caminho == caminho) {
                if ok {
                    b.editado = None;
                }
                b.guardado = sujo && ok;
            }
        }
    }

    /// O texto não salvo de `caminho` não vale mais (salvou ou descartou): apaga o guardado.
    pub(super) fn esquecer_nao_salvo(&mut self, caminho: &str) {
        let raiz = self.lembrar.chave().to_string();
        self.guarda.apagar(&raiz, caminho);
        for b in self.abas.iter_mut().filter(|b| b.diff.is_none() && b.caminho == caminho) {
            b.guardado = false;
            b.editado = None;
        }
    }

    /// O arquivo foi renomeado ou movido: o guardado vai para o caminho novo (na próxima volta do relógio).
    pub(super) fn mover_nao_salvo(&mut self, de: &str, para: &str) {
        let raiz = self.lembrar.chave().to_string();
        let mut tinha = false;
        for b in self.abas.iter_mut().filter(|b| b.diff.is_none() && b.caminho == para && (b.sujo || b.guardado)) {
            b.editado = Some(Instant::now() - PAUSA);
            b.guardado = false;
            tinha = true;
        }
        if tinha {
            self.guarda.apagar(&raiz, de);
        }
    }

    /// Ao reabrir a sala: os guardados dela (as abas deles abrem mesmo que não estivessem lembradas).
    pub(super) fn guardados_da_sala(&self) -> Vec<Guardado> {
        self.guarda.da_sala(self.lembrar.chave())
    }

    /// Põe o texto guardado na aba recém-aberta (o editor já tem o texto do disco). Arquivo que sumiu abre um editor
    /// vazio com o texto guardado (salvar cria o arquivo de novo); arquivo que mudou no disco fica com o aviso.
    pub(super) fn recuperar_nao_salvo(&mut self, aba: &mut Aba, g: &Guardado, window: &mut Window, cx: &mut Context<Self>) {
        let agora = escrita::versao_no_disco(&self.raiz, &aba.caminho);
        let disco = conferir(g.versao.as_deref(), agora.as_deref());
        if disco == Disco::Sumiu && !matches!(aba.vista, Vista::Editor(_)) {
            self.criar_editor(aba, String::new(), true, window, cx);
            aba.versao = None;
            self.nota(trf!("{nome} não existe mais no disco: o texto não salvo voltou (salvar cria o arquivo de novo).", nome = super::nome_de(&aba.caminho)));
        }
        let Vista::Editor(ed) = &aba.vista else { return };
        let texto = g.texto.clone();
        ed.update(cx, |e, cx| e.set_value(texto, window, cx));
        aba.sujo = g.texto != aba.texto_salvo;
        aba.provisoria &= !aba.sujo;
        aba.guardado = true;
        if disco == Disco::Mudou && aba.sujo {
            // a base da edição é a antiga: salvar sem decidir não passa por cima do disco
            aba.versao = g.versao.clone();
            aba.conflito = true;
            aba.recuperado = true;
        }
        if !aba.sujo {
            // o guardado é igual ao disco: não serve mais
            aba.editado = Some(Instant::now() - PAUSA);
        }
    }

    /// "Manter a minha": fica com o texto daqui e aceita a versão do disco de agora como base (o próximo Ctrl+S grava
    /// por cima, sem perguntar de novo).
    pub(super) fn manter_a_minha(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(c) = self.abas.get(i).map(|a| a.caminho.clone()) else { return };
        let v = escrita::versao_no_disco(&self.raiz, &c);
        for b in self.abas.iter_mut().filter(|b| b.diff.is_none() && b.caminho == c) {
            b.versao = v.clone();
            b.conflito = false;
            b.recuperado = false;
            b.editado = Some(Instant::now() - PAUSA);
        }
        cx.notify();
    }

    /// "Comparar": uma aba com o diff entre o disco e o texto daqui.
    pub(super) fn comparar_com_disco(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(a) = self.abas.get(i) else { return };
        let Vista::Editor(ed) = &a.vista else { return };
        let (caminho, meu) = (a.caminho.clone(), ed.read(cx).value().to_string());
        let disco = match super::ler(&self.raiz, &caminho) {
            Some(Conteudo::Texto(t)) => t,
            _ => String::new(),
        };
        let file = gpui_kit::component::diff::DiffFile::parse(&super::patch(&caminho, &disco, &meu)).ok().and_then(|mut v| (!v.is_empty()).then(|| v.remove(0)));
        let vista = match file {
            Some(f) => {
                let f = f.with_language(super::linguagem(&caminho));
                let modo = self.modo_diff;
                let st = cx.new(|cx| gpui_kit::component::diff::DiffState::new([f], cx).with_mode(modo).with_context_lines(Some(3)).with_min_collapsed_lines(8));
                Vista::Diff(st, tr!("No disco").into(), tr!("Não salvo (aqui)").into())
            }
            None => Vista::Aviso(tr!("O texto daqui é igual ao do disco.").into()),
        };
        let id = format!("comparar:{caminho}");
        if let Some(j) = self.abas.iter().position(|a| a.id == id) {
            self.abas[j].vista = vista;
            self.ativar_indice(j);
        } else {
            let mut aba = Aba::vazia(id, caminho);
            aba.diff = Some((Some(COMPARAR.into()), None));
            aba.vista = vista;
            self.empurrar_aba(aba);
        }
        cx.notify();
    }

    /// As abas com mudança sem salvar (uma por arquivo).
    pub fn nomes_nao_salvos(&self) -> Vec<String> {
        let mut vistos = HashSet::new();
        self.abas.iter().filter(|a| a.sujo && a.diff.is_none() && vistos.insert(a.caminho.clone())).map(|a| super::nome_de(&a.caminho)).collect()
    }

    /// Salva todas as abas com mudança sem salvar; `true` se nenhuma ficou (conflito com o disco ou erro deixam).
    pub fn salvar_todas(&mut self, cx: &mut Context<Self>) -> bool {
        let mut vistos = HashSet::new();
        let sujas: Vec<String> = self.abas.iter().filter(|a| a.sujo && a.diff.is_none() && vistos.insert(a.caminho.clone())).map(|a| a.caminho.clone()).collect();
        for c in sujas {
            if let Some(i) = self.abas.iter().position(|a| a.sujo && a.diff.is_none() && a.caminho == c) {
                self.salvar_aba(i, false, cx);
            }
        }
        !self.abas.iter().any(|a| a.sujo && a.diff.is_none())
    }

    /// Fechar a janela (o "×", Alt+F4, o WM_CLOSE): com a opção ligada, guarda o texto não salvo e pode fechar (None);
    /// desligada e com abas não salvas, os nomes delas (a janela pergunta: Salvar tudo · Não salvar · Cancelar).
    pub fn ao_fechar_janela(&mut self, cx: &mut Context<Self>) -> Option<Vec<String>> {
        if crate::preferencias::Preferencias::global(cx).guardar_nao_salvos {
            self.guardar_nao_salvos(true, cx);
            return None;
        }
        let nomes = self.nomes_nao_salvos();
        (!nomes.is_empty()).then_some(nomes)
    }

    /// Um aviso de erro no canto da IDE (para quem está fora dela).
    pub fn avisar(&mut self, texto: String) {
        self.aviso(texto);
    }

    /// "Não salvar" ao fechar a janela: nada é guardado ao sair e o que já estava guardado destas abas sai.
    pub fn descartar_ao_fechar(&mut self) {
        let caminhos: Vec<String> = self.abas.iter().filter(|a| a.diff.is_none() && (a.sujo || a.guardado)).map(|a| a.caminho.clone()).collect();
        for c in caminhos {
            self.esquecer_nao_salvo(&c);
        }
        self.nao_guardar = true;
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pasta(nome: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("escritorio-rs-nao-salvos-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn g(raiz: &str, caminho: &str, texto: &str) -> Guardado {
        Guardado { raiz: raiz.into(), caminho: caminho.into(), versao: Some("v1".into()), em: 7, texto: texto.into() }
    }

    #[test]
    fn grava_le_e_apaga() {
        let d = pasta("ida");
        let guarda = Guarda::em(d.clone());
        assert!(guarda.da_sala("/sala").is_empty());
        assert!(guarda.gravar(&g("/sala", "src/b.rs", "fn b() {}\n")));
        assert!(guarda.gravar(&g("/sala", "a.rs", "olá, ção\r\n\"aspas\"")));
        assert!(guarda.gravar(&g("/outra", "a.rs", "da outra sala")));
        let v = guarda.da_sala("/sala");
        assert_eq!(v.iter().map(|x| x.caminho.as_str()).collect::<Vec<_>>(), vec!["a.rs", "src/b.rs"]);
        assert_eq!(v[0], g("/sala", "a.rs", "olá, ção\r\n\"aspas\""));
        // gravar de novo troca o texto (o mesmo arquivo); nada de temporário sobrando
        assert!(guarda.gravar(&g("/sala", "a.rs", "novo")));
        assert_eq!(guarda.da_sala("/sala")[0].texto, "novo");
        assert!(std::fs::read_dir(&d).unwrap().flatten().all(|e| !e.path().to_string_lossy().ends_with(".tmp")));
        guarda.apagar("/sala", "a.rs");
        assert_eq!(guarda.da_sala("/sala").len(), 1);
        assert_eq!(guarda.da_sala("/outra").len(), 1);
        // arquivo corrompido na pasta é ignorado
        std::fs::write(d.join("lixo.json"), "{ não é json").unwrap();
        assert_eq!(guarda.da_sala("/sala").len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn nome_estavel_e_distinto() {
        assert_eq!(nome_do_arquivo("/s", "a.rs"), nome_do_arquivo("/s", "a.rs"));
        assert_ne!(nome_do_arquivo("/s", "a.rs"), nome_do_arquivo("/s", "b.rs"));
        assert_ne!(nome_do_arquivo("/s", "a.rs"), nome_do_arquivo("/t", "a.rs"));
        // o separador não deixa "/s" + "x/a" colidir com "/s/x" + "a"
        assert_ne!(nome_do_arquivo("/s", "x/a"), nome_do_arquivo("/s/x", "a"));
        // FNV-1a conhecido (a string vazia dá a base)
        assert_eq!(fnv(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv("a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn conflito_com_o_disco() {
        assert_eq!(conferir(Some("v1"), Some("v1")), Disco::Igual);
        assert_eq!(conferir(Some("v1"), Some("v2")), Disco::Mudou);
        assert_eq!(conferir(Some("v1"), None), Disco::Sumiu);
        // o arquivo não existia quando a edição começou e agora existe
        assert_eq!(conferir(None, Some("v2")), Disco::Mudou);
    }

    #[test]
    fn quando_guardar() {
        let t0 = Instant::now();
        let agora = t0 + Duration::from_secs(10);
        let recente = agora - Duration::from_millis(200);
        let parado = agora - PAUSA;
        let abas = vec![
            ("a.rs".to_string(), Some(parado), true, false),
            ("b.rs".to_string(), Some(recente), true, false),
            // a gêmea de a.rs (o mesmo arquivo no outro grupo): uma vez só
            ("a.rs".to_string(), Some(parado), true, false),
            // desfeita até o texto do disco: apaga o guardado
            ("c.rs".to_string(), Some(parado), false, true),
            // suja, já guardada e sem edição nova
            ("d.rs".to_string(), None, true, true),
            // suja e nunca guardada (a opção estava desligada)
            ("e.rs".to_string(), None, true, false),
        ];
        assert_eq!(a_guardar(&abas, agora, false), vec![(0, true), (3, false)]);
        // ao sair: todas as editadas e as sujas não guardadas
        assert_eq!(a_guardar(&abas, agora, true), vec![(0, true), (1, true), (3, false), (5, true)]);
    }
}
