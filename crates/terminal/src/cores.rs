//! As cores do terminal (port de `server/tema.ts`, só a parte do foot, e do tema que `client/src/ui/ptypane.ts`
//! monta). As 16 cores vêm do foot.ini do tema atual do Omarchy, ou do `~/.config/foot/foot.ini` (com os `include=`);
//! o texto, o cursor e a seleção o app troca pelos do tema do Zed ([`Cores::com_tema`]). O fundo do terminal é
//! transparente (aparece o da janela): a cor de fundo do foot só serve para o texto em vídeo inverso e o texto sob o
//! cursor.
//!
//! Só lê arquivos: nada é escrito em `~/.config/foot` nem no tema.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gpui::{Hsla, Rgba};

/// Cores de um terminal. `ansi` são as 16 cores (0-7 normais, 8-15 brilhantes); as 256 saem delas mais o cubo e os
/// cinzas do xterm.
#[derive(Clone, Debug, PartialEq)]
pub struct Cores {
    /// Texto padrão.
    pub texto: Hsla,
    /// Fundo do tema do terminal. O terminal não pinta o fundo (é transparente); esta cor vale para o vídeo inverso,
    /// para o texto sob o cursor quando o tema não diz outra e para quem pergunta a cor de fundo (OSC 11).
    pub fundo: Hsla,
    pub cursor: Hsla,
    /// Texto sob o cursor em bloco.
    pub cursor_texto: Hsla,
    /// Fundo da seleção. Opaca, ganha 30% de opacidade ao desenhar (como o xterm.js faz).
    pub selecao: Hsla,
    /// Texto selecionado (sem ela, o texto fica com a cor dele).
    pub selecao_texto: Option<Hsla>,
    pub ansi: [Hsla; 16],
    /// Barra de rolagem (parada e com o mouse em cima).
    pub barra: Hsla,
    pub barra_hover: Hsla,
}

/// A paleta padrão do xterm.js (Tango), a que o app original usa sem tema do terminal.
const ANSI_PADRAO: [u32; 16] = [
    0x2e3436, 0xcc0000, 0x4e9a06, 0xc4a000, 0x3465a4, 0x75507b, 0x06989a, 0xd3d7cf, 0x555753, 0xef2929, 0x8ae234,
    0xfce94f, 0x729fcf, 0xad7fa8, 0x34e2e2, 0xeeeeec,
];

impl Default for Cores {
    /// O `TEMA_PADRAO` do app original (ptypane.ts) com a paleta do xterm.js.
    fn default() -> Self {
        let texto = rgb(0xd5dceb);
        Cores {
            texto,
            fundo: rgb(0x0a0c12),
            cursor: rgb(0xffb547),
            cursor_texto: rgb(0x000000),
            selecao: rgb(0x3a4a6b),
            selecao_texto: None,
            ansi: ANSI_PADRAO.map(rgb),
            barra: com_alfa(texto, 0.2),
            barra_hover: com_alfa(texto, 0.4),
        }
    }
}

impl Cores {
    /// As cores do foot desta máquina: o foot.ini do tema atual do Omarchy (no modo claro ou escuro do tema) ou o
    /// `~/.config/foot/foot.ini`. Sem nenhum dos dois, as cores padrão do app original.
    pub fn do_foot() -> Cores {
        std::env::var_os("HOME").map(PathBuf::from).and_then(|casa| Cores::do_foot_em(&casa)).unwrap_or_default()
    }

    /// [`Cores::do_foot`] com outra pasta pessoal (para os testes). `None` se nenhum arquivo tiver ao menos o texto e o
    /// fundo.
    pub fn do_foot_em(casa: &Path) -> Option<Cores> {
        let omarchy = casa.join(".local/state/omarchy/current/theme");
        let claro = ler(&omarchy.join("colors.toml")).lines().any(|l| {
            let l = l.trim();
            l.strip_prefix("mode").map(|r| r.trim_start()).and_then(|r| r.strip_prefix('=')).is_some_and(|v| v.trim().starts_with("\"light\""))
        });
        if let Some(c) = Cores::do_texto_foot(&ler(&omarchy.join("foot.ini")), claro) {
            return Some(c);
        }
        let pasta = casa.join(".config/foot");
        let texto = com_includes(&ler(&pasta.join("foot.ini")), &pasta, casa);
        Cores::do_texto_foot(&texto, false)
    }

    /// Cores de um foot.ini já lido (seções `[colors]`, `[colors-dark]`, `[colors-light]`).
    pub fn do_texto_foot(texto: &str, claro: bool) -> Option<Cores> {
        let f = ler_foot(texto, claro);
        let texto_cor = f.get("foreground").and_then(|v| cor(v))?;
        let fundo = f.get("background").and_then(|v| cor(v))?;
        // foot: "cursor=<cor do texto sob o cursor> <cor do cursor>"
        let mut partes = f.get("cursor").map(|v| v.split_whitespace().map(cor).collect::<Vec<_>>()).unwrap_or_default().into_iter();
        let sob = partes.next().flatten();
        let cursor = partes.next().flatten();
        let mut c = Cores::default();
        // o padrão do xterm.js: sem tema, a paleta Tango; com tema, o que o foot disser por cima
        for i in 0..8 {
            if let Some(v) = f.get(&format!("regular{i}")).and_then(|v| cor(v)) {
                c.ansi[i] = v;
            }
            if let Some(v) = f.get(&format!("bright{i}")).and_then(|v| cor(v)) {
                c.ansi[i + 8] = v;
            }
        }
        c.texto = texto_cor;
        c.fundo = fundo;
        c.cursor = cursor.unwrap_or(texto_cor);
        // xterm.js: sem `cursorAccent`, o texto sob o cursor fica preto
        c.cursor_texto = sob.unwrap_or(rgb(0x000000));
        if let Some(s) = f.get("selection-background").and_then(|v| cor(v)) {
            c.selecao = s;
        }
        c.selecao_texto = f.get("selection-foreground").and_then(|v| cor(v));
        c.barra = com_alfa(texto_cor, 0.2);
        c.barra_hover = com_alfa(texto_cor, 0.4);
        Some(c)
    }

    /// Troca o texto, o cursor e a seleção pelos do tema do Zed (como o app original faz com `--z-text`, `--z-cursor` e
    /// `--z-selection`). As barras de rolagem também, quando o tema tiver.
    pub fn com_tema(mut self, texto: Hsla, cursor: Hsla, selecao: Hsla) -> Cores {
        self.texto = texto;
        self.cursor = cursor;
        self.selecao = selecao;
        self
    }

    /// As cores da barra de rolagem (`--z-scroll-thumb` e `--z-scroll-thumb-hover` no app original).
    pub fn com_barra(mut self, barra: Hsla, hover: Hsla) -> Cores {
        self.barra = barra;
        self.barra_hover = hover;
        self
    }

    /// Cor de 0 a 255 da paleta (16 do tema, cubo 6×6×6 e 24 cinzas do xterm).
    pub fn indice(&self, i: u8) -> Hsla {
        match i {
            0..=15 => self.ansi[i as usize],
            16..=231 => {
                let n = i - 16;
                let nivel = |v: u8| if v == 0 { 0 } else { 55 + v as u32 * 40 };
                rgb((nivel(n / 36) << 16) | (nivel((n / 6) % 6) << 8) | nivel(n % 6))
            }
            _ => {
                let v = 8 + (i as u32 - 232) * 10;
                rgb((v << 16) | (v << 8) | v)
            }
        }
    }
}

/// `0xrrggbb` como cor opaca.
pub fn rgb(hex: u32) -> Hsla {
    Rgba { r: ((hex >> 16) & 0xff) as f32 / 255.0, g: ((hex >> 8) & 0xff) as f32 / 255.0, b: (hex & 0xff) as f32 / 255.0, a: 1.0 }.into()
}

/// A mesma cor com outra opacidade.
pub fn com_alfa(c: Hsla, a: f32) -> Hsla {
    Hsla { a, ..c }
}

/// Cor em qualquer das formas dos arquivos de terminal (`#rrggbb`, `rrggbb`, `0xrrggbb`, `"r,g,b"`).
pub fn cor(v: &str) -> Option<Hsla> {
    let s = v.trim().trim_matches(|c| c == '"' || c == '\'');
    let hex = s.strip_prefix('#').or_else(|| s.strip_prefix("0x")).unwrap_or(s);
    if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return u32::from_str_radix(hex, 16).ok().map(rgb);
    }
    let partes: Vec<&str> = s.split(',').map(str::trim).collect();
    if partes.len() == 3 && partes.iter().all(|p| (1..=3).contains(&p.len()) && p.chars().all(|c| c.is_ascii_digit())) {
        let n: Vec<u32> = partes.iter().map(|p| p.parse::<u32>().unwrap_or(0).min(255)).collect();
        return Some(rgb((n[0] << 16) | (n[1] << 8) | n[2]));
    }
    None
}

fn ler(caminho: &Path) -> String {
    std::fs::read_to_string(caminho).unwrap_or_default()
}

/// foot: comentário também no fim da linha (as cores dele não têm `#`).
fn sem_comentario(linha: &str) -> &str {
    let mut fim = linha.len();
    let b = linha.as_bytes();
    for (i, ch) in linha.char_indices() {
        if ch == '#' && i > 0 && b[i - 1].is_ascii_whitespace() {
            fim = i;
            break;
        }
    }
    linha[..fim].trim()
}

/// foot.ini: seções com chave=valor; vale `[colors]` e, por cima, `[colors-dark]` ou `[colors-light]`.
pub fn ler_foot(texto: &str, claro: bool) -> HashMap<String, String> {
    let mut secoes: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut atual = String::new();
    for bruta in texto.lines() {
        let linha = sem_comentario(bruta);
        if linha.is_empty() || linha.starts_with('#') {
            continue;
        }
        if let Some(nome) = linha.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            atual = nome.to_string();
            secoes.entry(atual.clone()).or_default();
            continue;
        }
        let Some((k, v)) = linha.split_once('=') else { continue };
        let k = k.trim();
        let v = v.trim();
        if atual.is_empty() || k.is_empty() || v.is_empty() || !k.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-') {
            continue;
        }
        secoes.entry(atual.clone()).or_default().insert(k.to_string(), v.to_string());
    }
    let mut out = secoes.remove("colors").unwrap_or_default();
    out.extend(secoes.remove(if claro { "colors-light" } else { "colors-dark" }).unwrap_or_default());
    out
}

/// Junta os `include=` do foot (um nível) ao texto: os incluídos primeiro, o principal vale por cima.
fn com_includes(texto: &str, pasta: &Path, casa: &Path) -> String {
    let mut partes = Vec::new();
    for l in texto.lines() {
        let l = l.trim();
        if l.starts_with('#') {
            continue;
        }
        let Some(resto) = l.strip_prefix("include") else { continue };
        let Some(alvo) = resto.trim_start().strip_prefix('=') else { continue };
        let alvo = alvo.trim().trim_matches(|c| c == '"' || c == '\'');
        let caminho = if let Some(r) = alvo.strip_prefix("~/") {
            casa.join(r)
        } else if Path::new(alvo).is_absolute() {
            PathBuf::from(alvo)
        } else {
            pasta.join(alvo)
        };
        partes.push(ler(&caminho));
    }
    partes.push(texto.to_string());
    partes.join("\n")
}

#[cfg(test)]
mod testes {
    use super::*;

    const TEMA: &str = "[colors-dark]
foreground=FAFCFB
background=0c0b0c
# comentário inteiro
selection-foreground=e2dddc
selection-background=584e51 # comentário no fim
cursor=0c0b0c e2dddc
regular0=0c0b0c
regular1=c38b7b
bright7=e2dddc

[colors-light]
foreground=111111
background=eeeeee
";

    fn hex(c: Hsla) -> String {
        let r: Rgba = c.into();
        format!("{:02x}{:02x}{:02x}", (r.r * 255.0).round() as u8, (r.g * 255.0).round() as u8, (r.b * 255.0).round() as u8)
    }

    #[test]
    fn formas_de_cor() {
        assert_eq!(cor("#AbCdEf").map(hex).as_deref(), Some("abcdef"));
        assert_eq!(cor("abcdef").map(hex).as_deref(), Some("abcdef"));
        assert_eq!(cor("0x102030").map(hex).as_deref(), Some("102030"));
        assert_eq!(cor("\"10, 20, 300\"").map(hex).as_deref(), Some("0a14ff"));
        assert!(cor("azul").is_none());
        assert!(cor("#abc").is_none());
    }

    #[test]
    fn le_o_foot_escuro_e_claro() {
        let c = Cores::do_texto_foot(TEMA, false).unwrap();
        assert_eq!(hex(c.texto), "fafcfb");
        assert_eq!(hex(c.fundo), "0c0b0c");
        assert_eq!(hex(c.cursor), "e2dddc");
        assert_eq!(hex(c.cursor_texto), "0c0b0c");
        assert_eq!(hex(c.selecao), "584e51");
        assert_eq!(c.selecao_texto.map(hex).as_deref(), Some("e2dddc"));
        assert_eq!(hex(c.ansi[1]), "c38b7b");
        assert_eq!(hex(c.ansi[15]), "e2dddc");
        // o que o tema não diz fica com a paleta do xterm.js
        assert_eq!(hex(c.ansi[2]), "4e9a06");
        let claro = Cores::do_texto_foot(TEMA, true).unwrap();
        assert_eq!(hex(claro.texto), "111111");
        assert_eq!(hex(claro.fundo), "eeeeee");
        // sem `cursor=`: o cursor tem a cor do texto
        assert_eq!(hex(claro.cursor), "111111");
        assert!(Cores::do_texto_foot("[colors]\nforeground=ffffff\n", false).is_none());
    }

    #[test]
    fn tema_do_omarchy_vem_primeiro() {
        let casa = tempfile::tempdir().unwrap();
        let tema = casa.path().join(".local/state/omarchy/current/theme");
        std::fs::create_dir_all(&tema).unwrap();
        std::fs::write(tema.join("foot.ini"), TEMA).unwrap();
        std::fs::write(tema.join("colors.toml"), "accent = \"#fff\"\nmode = \"light\"\n").unwrap();
        let foot = casa.path().join(".config/foot");
        std::fs::create_dir_all(&foot).unwrap();
        std::fs::write(foot.join("foot.ini"), "[colors]\nforeground=222222\nbackground=333333\n").unwrap();
        let c = Cores::do_foot_em(casa.path()).unwrap();
        // modo claro do tema
        assert_eq!(hex(c.texto), "111111");
    }

    #[test]
    fn foot_ini_com_include() {
        let casa = tempfile::tempdir().unwrap();
        let foot = casa.path().join(".config/foot");
        std::fs::create_dir_all(foot.join("temas")).unwrap();
        std::fs::write(foot.join("temas/escuro.ini"), TEMA).unwrap();
        std::fs::write(
            foot.join("foot.ini"),
            "[main]\ninclude=~/.config/foot/temas/escuro.ini\nfont=X:size=9\n\n[colors-dark]\nregular2=010203 # o principal vale por cima\n",
        )
        .unwrap();
        let c = Cores::do_foot_em(casa.path()).unwrap();
        assert_eq!(hex(c.texto), "fafcfb");
        assert_eq!(hex(c.ansi[2]), "010203");
        assert_eq!(hex(c.ansi[1]), "c38b7b");
        // include relativo à pasta do foot
        std::fs::write(foot.join("foot.ini"), "[main]\ninclude=temas/escuro.ini\n").unwrap();
        assert_eq!(hex(Cores::do_foot_em(casa.path()).unwrap().fundo), "0c0b0c");
    }

    #[test]
    fn sem_foot_nenhum() {
        let casa = tempfile::tempdir().unwrap();
        assert!(Cores::do_foot_em(casa.path()).is_none());
    }

    #[test]
    fn paleta_de_256() {
        let c = Cores::default();
        assert_eq!(hex(c.indice(16)), "000000");
        assert_eq!(hex(c.indice(21)), "0000ff");
        assert_eq!(hex(c.indice(196)), "ff0000");
        assert_eq!(hex(c.indice(231)), "ffffff");
        assert_eq!(hex(c.indice(232)), "080808");
        assert_eq!(hex(c.indice(255)), "eeeeee");
        assert_eq!(hex(c.indice(9)), "ef2929");
    }

    #[test]
    fn tema_do_zed_por_cima() {
        let c = Cores::do_texto_foot(TEMA, false).unwrap().com_tema(rgb(0x010101), rgb(0x020202), rgb(0x030303));
        assert_eq!(hex(c.texto), "010101");
        assert_eq!(hex(c.cursor), "020202");
        assert_eq!(hex(c.selecao), "030303");
        // o resto continua do foot
        assert_eq!(hex(c.ansi[1]), "c38b7b");
    }
}
