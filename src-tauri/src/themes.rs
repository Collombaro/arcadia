//! Temas em JSON. Todo tema, do app ou importado, passa por [`parse`], que
//! valida o arquivo e gera as variáveis CSS a partir dos valores interpretados:
//! nenhum texto do arquivo chega à interface sem passar por aqui.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;
use tauri::window::Color;

use crate::error::{Error, Result};

/// Temas do app, na ordem da lista.
const BUILTIN: [(&str, &str); 6] = [
    ("grafite", GRAFITE),
    ("fliperama", include_str!("../themes/fliperama.json")),
    ("vinho", include_str!("../themes/vinho.json")),
    ("gelo", GELO),
    ("aero", include_str!("../themes/aero.json")),
    ("aero-escuro", include_str!("../themes/aero-escuro.json")),
];
const GRAFITE: &str = include_str!("../themes/grafite.json");
const GELO: &str = include_str!("../themes/gelo.json");

const MAX_BYTES: usize = 64 * 1024;
const NOT_A_THEME: &str = "Este arquivo não é um tema da Arcádia. Escolha um arquivo JSON.";

const OPAQUE: &str = "uma cor como #1f2124";
const COLOR: &str = "uma cor como #1f2124 ou #1f212480";
const SURFACE_COLOR: &str = "uma cor como #1f2124 ou #1f212480, ou o nome de uma cor de colors";
const STOP: &str = "uma cor com posição opcional, como #1f2124 49%";
const GROUP: &str = "um grupo de campos entre chaves";
const NAME: &str = "um texto de 1 a 40 caracteres";

/// Campo de `colors`, variável CSS e se aceita transparência.
const COLORS: [(&str, &str, bool); 10] = [
    ("ground", "--ground", false),
    ("panel", "--panel", true),
    ("raised", "--raised", true),
    ("line", "--line", true),
    ("edge", "--edge", false),
    ("ink", "--ink", false),
    ("soft", "--soft", false),
    ("accent", "--accent", false),
    ("onAccent", "--on-accent", false),
    ("danger", "--danger", false),
];

#[derive(Debug, Clone, Serialize)]
pub struct Theme {
    pub id: String,
    pub name: String,
    pub imported: bool,
    /// `dark` ou `light`.
    pub base: &'static str,
    /// `meadow` ou `aurora`.
    pub scene: Option<&'static str>,
    pub vars: BTreeMap<String, String>,
}

impl Theme {
    /// Claro ou escuro da janela e dos controles nativos.
    pub fn window_theme(&self) -> tauri::Theme {
        match self.base {
            "light" => tauri::Theme::Light,
            _ => tauri::Theme::Dark,
        }
    }

    /// Cor de fundo da janela.
    pub fn ground(&self) -> Option<Color> {
        self.vars.get("--ground")?.parse().ok()
    }
}

pub fn exists(id: &str) -> bool {
    BUILTIN.iter().any(|(known, _)| *known == id)
}

pub fn list() -> Result<Vec<Theme>> {
    BUILTIN.iter().map(|(id, text)| own(id, text)).collect()
}

/// Id desconhecido vale o Grafite.
pub fn find(id: &str) -> Result<Theme> {
    let (id, text) = BUILTIN
        .iter()
        .find(|(known, _)| *known == id)
        .unwrap_or(&BUILTIN[0]);
    own(id, text)
}

fn own(id: &str, text: &str) -> Result<Theme> {
    Ok(Theme {
        id: id.into(),
        imported: false,
        ..parse(text)?
    })
}

/// Lê o texto de um arquivo de tema, como tema importado.
pub fn parse(text: &str) -> Result<Theme> {
    if text.len() > MAX_BYTES {
        return Err(Error::Action("Esse arquivo é grande demais.".into()));
    }
    // O Bloco de Notas pode gravar a marca de ordem de bytes.
    let file: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| {
        Error::Action(format!(
            "O arquivo do tema tem um erro de escrita na linha {}. Corrija e tente de novo.",
            e.line()
        ))
    })?;
    if !file.is_object() {
        return Err(Error::Action(NOT_A_THEME.into()));
    }

    // Antes de tudo: um tema de versão futura terá campos desconhecidos.
    if let Some(format) = file.get("format") {
        match format.as_u64() {
            Some(1) => {}
            Some(2..) => {
                return Err(Error::Action(
                    "Este tema foi feito para uma versão mais nova da Arcádia. Atualize o app."
                        .into(),
                ));
            }
            _ => return Err(invalid("format", "uma destas opções: 1")),
        }
    }

    // O nome nunca é herdado.
    let Some(name) = file.get("name") else {
        return Err(Error::Action(
            "Falta o nome do tema. Preencha o campo name.".into(),
        ));
    };
    let name = name
        .as_str()
        .map(str::trim)
        .filter(|n| (1..=40).contains(&n.chars().count()) && !n.chars().any(char::is_control))
        .ok_or_else(|| invalid("name", NAME))?;

    let base = match file.get("base") {
        Some(value) => Field::new(value, "base").one_of(&["dark", "light"])?,
        None => "dark",
    };
    let mut merged = defaults(GRAFITE)?;
    if base == "light" {
        merge(&mut merged, &defaults(GELO)?);
    }
    merge(&mut merged, &file);

    let (scene, vars) = read(&Field::new(&merged, ""))?;
    Ok(Theme {
        id: format!("importado:{}", name.to_lowercase()),
        name: name.into(),
        imported: true,
        base,
        scene,
        vars,
    })
}

fn defaults(text: &str) -> Result<Value> {
    serde_json::from_str(text).map_err(|_| Error::Action(NOT_A_THEME.into()))
}

/// Objetos se combinam campo a campo; o resto substitui.
fn merge(under: &mut Value, over: &Value) {
    match (under, over) {
        (Value::Object(under), Value::Object(over)) => {
            for (key, value) in over {
                merge(under.entry(key.as_str()).or_insert(Value::Null), value);
            }
        }
        (under, over) => *under = over.clone(),
    }
}

fn invalid(path: &str, expected: &str) -> Error {
    Error::Action(format!(
        "O valor do campo {path} não é aceito. Use {expected}."
    ))
}

/// Um valor do arquivo e o caminho dele, para o erro.
struct Field<'a> {
    value: &'a Value,
    path: String,
}

impl<'a> Field<'a> {
    fn new(value: &'a Value, path: impl Into<String>) -> Self {
        Self {
            value,
            path: path.into(),
        }
    }

    fn invalid(&self, expected: &str) -> Error {
        invalid(&self.path, expected)
    }

    fn child(&self, key: &str) -> String {
        match self.path.as_str() {
            "" => key.into(),
            path => format!("{path}.{key}"),
        }
    }

    /// Campo ausente vale `null`.
    fn get(&self, key: &str) -> Field<'a> {
        Field::new(self.value.get(key).unwrap_or(&Value::Null), self.child(key))
    }

    /// Confere que é um grupo e que só tem os campos de `keys`.
    fn group(self, keys: &[&str]) -> Result<Self> {
        let object = self.value.as_object().ok_or_else(|| self.invalid(GROUP))?;
        if let Some(unknown) = object.keys().find(|k| !keys.contains(&k.as_str())) {
            return Err(Error::Action(format!(
                "O campo {} não existe nos temas da Arcádia. Confira o nome dele.",
                self.child(unknown)
            )));
        }
        Ok(self)
    }

    fn optional(self) -> Option<Self> {
        (!self.value.is_null()).then_some(self)
    }

    fn list(&self, min: usize, max: usize, expected: &str) -> Result<Vec<Field<'a>>> {
        let items = self
            .value
            .as_array()
            .filter(|items| (min..=max).contains(&items.len()))
            .ok_or_else(|| self.invalid(expected))?;
        Ok(items
            .iter()
            .enumerate()
            .map(|(i, item)| Field::new(item, format!("{}[{i}]", self.path)))
            .collect())
    }

    fn int(&self, min: i64, max: i64) -> Result<i64> {
        self.value
            .as_i64()
            .filter(|n| (min..=max).contains(n))
            .ok_or_else(|| self.invalid(&format!("um número inteiro de {min} a {max}")))
    }

    fn int_or_zero(self, min: i64, max: i64) -> Result<i64> {
        self.optional().map_or(Ok(0), |f| f.int(min, max))
    }

    fn one_of(&self, options: &[&'static str]) -> Result<&'static str> {
        options
            .iter()
            .copied()
            .find(|o| self.value.as_str() == Some(*o))
            .ok_or_else(|| self.invalid(&format!("uma destas opções: {}", options.join(", "))))
    }
}

fn hex(text: &str, alpha: bool) -> Option<String> {
    let digits = text.strip_prefix('#')?;
    let length = digits.len() == 6 || (alpha && digits.len() == 8);
    (length && digits.bytes().all(|b| b.is_ascii_hexdigit())).then(|| text.to_ascii_lowercase())
}

/// Cores já validadas de `colors`, pelo nome.
struct Palette(BTreeMap<&'static str, String>);

impl Palette {
    /// Cor ou nome de uma cor de `colors`.
    fn resolve(&self, text: &str) -> Option<String> {
        self.0.get(text).cloned().or_else(|| hex(text, true))
    }

    fn color(&self, field: &Field) -> Result<String> {
        field
            .value
            .as_str()
            .and_then(|t| self.resolve(t))
            .ok_or_else(|| field.invalid(SURFACE_COLOR))
    }

    /// Uma cor é lisa; mais de uma vira degradê.
    fn fill(&self, field: &Field) -> Result<String> {
        let mut stops = Vec::new();
        for item in field.list(1, 5, "uma lista de 1 a 5 cores")? {
            let stop = item.value.as_str().and_then(|text| {
                let (color, position) = match text.split_once(' ') {
                    Some((color, position)) => (color, Some(position)),
                    None => (text, None),
                };
                let color = self.resolve(color)?;
                let position = match position {
                    Some(p) => Some(position_of(p)?),
                    None => None,
                };
                Some((color, position))
            });
            stops.push(stop.ok_or_else(|| item.invalid(STOP))?);
        }
        if let [(color, _)] = stops.as_slice() {
            return Ok(color.clone());
        }
        let stops: Vec<String> = stops
            .into_iter()
            .map(|(color, position)| match position {
                Some(position) => format!("{color} {position}"),
                None => color,
            })
            .collect();
        Ok(format!("linear-gradient({})", stops.join(", ")))
    }

    fn border(&self, field: Field) -> Result<String> {
        Ok(match field.optional() {
            Some(line) => format!("1px solid {}", self.color(&line)?),
            None => "0 solid #00000000".into(),
        })
    }

    /// As sombras, na ordem da lista.
    fn shadows(&self, field: &Field) -> Result<Vec<String>> {
        let mut shadows = Vec::new();
        for item in field.list(0, 3, "uma lista de até 3 sombras")? {
            let item = item.group(&["y", "blur", "spread", "color", "inset"])?;
            let y = item.get("y").int_or_zero(-60, 60)?;
            let blur = item.get("blur").int_or_zero(0, 60)?;
            let spread = item.get("spread").int_or_zero(0, 20)?;
            let color = self.color(&item.get("color"))?;
            let inset = match item.get("inset").optional() {
                Some(f) => f
                    .value
                    .as_bool()
                    .ok_or_else(|| f.invalid("true ou false"))?,
                None => false,
            };
            let prefix = if inset { "inset " } else { "" };
            shadows.push(format!("{prefix}0 {y}px {blur}px {spread}px {color}"));
        }
        Ok(shadows)
    }

    fn text_shadow(&self, field: Field) -> Result<String> {
        let Some(field) = field.optional() else {
            return Ok("none".into());
        };
        let field = field.group(&["y", "blur", "color"])?;
        let y = field.get("y").int_or_zero(-10, 10)?;
        let blur = field.get("blur").int_or_zero(0, 40)?;
        let color = self.color(&field.get("color"))?;
        Ok(format!("0 {y}px {blur}px {color}"))
    }
}

/// `56px` (0 a 400) ou `49%` (0 a 100).
fn position_of(text: &str) -> Option<String> {
    let (number, unit, max) = match text.strip_suffix('%') {
        Some(number) => (number, "%", 100),
        None => (text.strip_suffix("px")?, "px", 400),
    };
    if !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let number: u32 = number.parse().ok().filter(|n| *n <= max)?;
    Some(format!("{number}{unit}"))
}

fn joined(shadows: Vec<String>) -> String {
    if shadows.is_empty() {
        "none".into()
    } else {
        shadows.join(", ")
    }
}

type Look = (Option<&'static str>, BTreeMap<String, String>);

/// Confere o tema já combinado com os padrões e gera as variáveis.
fn read(root: &Field) -> Result<Look> {
    let root = Field::new(root.value, "").group(&[
        "format", "name", "base", "colors", "font", "scene", "inset", "title", "surfaces",
    ])?;
    let mut vars = BTreeMap::new();
    let mut set = |name: &str, value: String| vars.insert(name.to_string(), value);

    let colors = root.get("colors").group(&COLORS.map(|c| c.0))?;
    let mut palette = Palette(BTreeMap::new());
    for (key, var, alpha) in COLORS {
        let field = colors.get(key);
        let color = field
            .value
            .as_str()
            .and_then(|t| hex(t, alpha))
            .ok_or_else(|| field.invalid(if alpha { COLOR } else { OPAQUE }))?;
        set(var, color.clone());
        palette.0.insert(key, color);
    }

    let font = match root.get("font").one_of(&["archivo", "segoe"])? {
        "segoe" => r#""Segoe UI", "Archivo Variable", sans-serif"#,
        _ => r#""Archivo Variable", "Segoe UI", sans-serif"#,
    };
    set("--font", font.into());
    let scene = match root.get("scene").optional() {
        Some(scene) => Some(scene.one_of(&["meadow", "aurora"])?),
        None => None,
    };
    set("--inset", format!("{}px", root.get("inset").int(0, 24)?));

    let title = root.get("title").group(&["weight", "stretch", "glow"])?;
    set(
        "--title-weight",
        title.get("weight").int(100, 900)?.to_string(),
    );
    set(
        "--title-stretch",
        format!("{}%", title.get("stretch").int(62, 125)?),
    );
    set("--title-glow", palette.text_shadow(title.get("glow"))?);

    let surfaces = root.get("surfaces").group(&[
        "bar", "panel", "sheet", "popover", "control", "selected", "button", "field", "tab",
        "cover",
    ])?;

    let bar = surfaces.get("bar").group(&["fill", "line"])?;
    set("--bar-fill", palette.fill(&bar.get("fill"))?);
    set("--bar-border", palette.border(bar.get("line"))?);

    for name in [
        "panel", "sheet", "popover", "control", "button", "field", "tab",
    ] {
        let extra: &[&str] = match name {
            "popover" => &["blur"],
            "button" => &["ink", "textShadow"],
            "tab" => &["mark"],
            _ => &[],
        };
        let keys = [&["fill", "line", "radius", "shadow"], extra].concat();
        let surface = surfaces.get(name).group(&keys)?;
        let fill = surface.get("fill");
        let fill = if name == "field" && fill.value.is_null() {
            "initial".into()
        } else {
            palette.fill(&fill)?
        };
        set(&format!("--{name}-fill"), fill);
        set(
            &format!("--{name}-border"),
            palette.border(surface.get("line"))?,
        );
        let radius = surface.get("radius").int(0, 32)?;
        set(&format!("--{name}-radius"), format!("{radius}px"));
        set(
            &format!("--{name}-shadow"),
            joined(palette.shadows(&surface.get("shadow"))?),
        );
    }

    let popover = surfaces.get("popover");
    let blur = match popover.get("blur").int(0, 30)? {
        0 => "none".into(),
        blur => format!("blur({blur}px) saturate(1.4)"),
    };
    set("--popover-blur", blur);

    let selected = surfaces.get("selected").group(&["fill", "ink"])?;
    set("--selected-fill", palette.fill(&selected.get("fill"))?);
    set("--selected-ink", palette.color(&selected.get("ink"))?);

    let button = surfaces.get("button");
    set("--button-ink", palette.color(&button.get("ink"))?);
    set(
        "--button-text-shadow",
        palette.text_shadow(button.get("textShadow"))?,
    );

    let mark = match surfaces.get("tab").get("mark").optional() {
        Some(mark) => palette.color(&mark)?,
        None => "#00000000".into(),
    };
    set("--tab-mark", mark);

    let cover = surfaces.get("cover").group(&["radius", "shadow"])?;
    set(
        "--cover-radius",
        format!("{}px", cover.get("radius").int(0, 32)?),
    );
    // Na capa, as `inset` vão por cima da imagem.
    let (inner, outer): (Vec<_>, Vec<_>) = palette
        .shadows(&cover.get("shadow"))?
        .into_iter()
        .partition(|s| s.starts_with("inset "));
    set("--cover-shadow", joined(outer));
    set("--cover-edge", joined(inner));

    derive(&mut vars, &surfaces);
    Ok((scene, vars))
}

/// Variáveis calculadas, sem campo no JSON.
fn derive(vars: &mut BTreeMap<String, String>, surfaces: &Field) {
    let var = |name: &str| vars.get(name).cloned().unwrap_or_default();
    let line = var("--line");
    let control = var("--control-fill");

    let inside = if control == var("--popover-fill") {
        var("--raised")
    } else {
        control.clone()
    };
    let single = surfaces.get("control").get("fill").value.as_array();
    let hover = if single.is_some_and(|fill| fill.len() == 1) {
        var("--raised")
    } else {
        control
    };
    let divider = if surfaces.get("sheet").get("line").value.is_null() {
        format!("1px solid {line}")
    } else {
        "0 solid #00000000".into()
    };
    let translucent = line.len() == 9 && !line.ends_with("ff");
    let underline = if translucent { var("--edge") } else { line };

    // Cortar muda a reamostragem da imagem: só com canto arredondado.
    let clip = if var("--cover-radius") == "0px" {
        "visible"
    } else {
        "hidden"
    };

    for (name, value) in [
        ("--cover-clip", clip.into()),
        ("--control-inside", inside),
        ("--control-hover", hover),
        ("--sheet-divider", divider),
        ("--underline", underline),
    ] {
        vars.insert(name.into(), value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme(text: &str) -> Theme {
        parse(text).unwrap()
    }

    /// Um tema com o nome e mais os campos de `rest`.
    fn with(rest: &str) -> String {
        format!(r#"{{"name":"X",{rest}}}"#)
    }

    fn surface(name: &str, field: &str, value: &str) -> String {
        with(&format!(r#""surfaces":{{"{name}":{{"{field}":{value}}}}}"#))
    }

    fn refused(text: &str) -> String {
        parse(text).unwrap_err().to_string()
    }

    fn assert_vars(theme: &Theme, expected: &[(&str, &str)]) {
        for (name, value) in expected {
            assert_eq!(theme.vars[*name], *value, "{name}");
        }
    }

    #[test]
    fn reads_the_app_themes_in_order() {
        let themes = list().unwrap();
        let ids: Vec<&str> = themes.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "grafite",
                "fliperama",
                "vinho",
                "gelo",
                "aero",
                "aero-escuro"
            ]
        );
        let names: Vec<&str> = themes.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Grafite",
                "Fliperama",
                "Vinho",
                "Gelo",
                "Frutiger Aero",
                "Frutiger Aero escuro"
            ]
        );
        for t in &themes {
            assert!(!t.imported);
            let light = t.id == "gelo" || t.id == "aero";
            assert_eq!(t.base, if light { "light" } else { "dark" }, "{}", t.id);
            assert!(t.ground().is_some());
            for (name, value) in &t.vars {
                for bad in ["url(", ";", "{", "}"] {
                    assert!(!value.contains(bad), "{} {name}: {value}", t.id);
                }
            }
        }
        assert_eq!(find("nao-existe").unwrap().id, "grafite");
    }

    /// O CSS vale antes de o tema chegar: se divergir, o Grafite mudou.
    #[test]
    fn css_root_is_grafite() {
        let css = include_str!("../../src/index.css");
        let block = css.split_once("\n:root {").unwrap().1;
        let mut block = block.split_once("\n}").unwrap().0.to_string();
        while let Some(start) = block.find("/*") {
            let end = start + block[start..].find("*/").unwrap() + 2;
            block.replace_range(start..end, "");
        }
        let root: BTreeMap<String, String> = block
            .split(';')
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.trim().into(), value.trim().into()))
            .collect();
        assert_eq!(root, find("grafite").unwrap().vars);
    }

    #[test]
    fn grafite_variables() {
        assert_vars(
            &find("grafite").unwrap(),
            &[
                ("--panel-fill", "#1f2124"),
                ("--popover-border", "1px solid #3b3f45"),
                ("--bar-border", "0 solid #00000000"),
                ("--panel-shadow", "none"),
                ("--field-fill", "initial"),
                ("--control-inside", "#2b2e32"),
                ("--control-hover", "#2b2e32"),
                ("--sheet-divider", "1px solid #3b3f45"),
                ("--underline", "#3b3f45"),
                ("--cover-clip", "visible"),
                ("--popover-blur", "none"),
            ],
        );
    }

    #[test]
    fn aero_variables() {
        let aero = find("aero").unwrap();
        assert_vars(
            &aero,
            &[
                (
                    "--panel-fill",
                    "linear-gradient(#ffffffe6, #ffffffc7 56px, #e2f5fdb8 57px, #f4fcffd1)",
                ),
                (
                    "--panel-shadow",
                    "0 10px 28px 0px #06436642, inset 0 1px 0px 0px #ffffff",
                ),
                ("--title-glow", "0 0px 14px #ffffffd9"),
                ("--popover-blur", "blur(18px) saturate(1.4)"),
                ("--underline", "#3f7694"),
                ("--cover-clip", "hidden"),
                ("--sheet-divider", "0 solid #00000000"),
                ("--cover-shadow", "0 4px 12px 0px #052f4866"),
                (
                    "--cover-edge",
                    "inset 0 0px 0px 1px #ffffff73, inset 0 1px 0px 0px #ffffffb0",
                ),
            ],
        );
        assert_eq!(aero.vars["--control-inside"], aero.vars["--control-fill"]);
    }

    #[test]
    fn missing_fields_come_from_the_base() {
        let colors = theme(r##"{"name":" Só cores ","colors":{"panel":"#102030"}}"##);
        assert_eq!(colors.name, "Só cores");
        assert_eq!(colors.id, "importado:só cores");
        assert!(colors.imported);
        assert_vars(
            &colors,
            &[
                ("--panel-fill", "#102030"),
                ("--popover-fill", "#102030"),
                ("--ground", "#151618"),
                ("--ink", "#f1f2f3"),
            ],
        );
        let light = theme(r#"{"name":"Claro","base":"light"}"#);
        assert_eq!(light.vars["--ground"], "#eef2f8");
        assert_eq!(light.base, "light");

        let radius = theme(&surface("panel", "radius", "12"));
        assert_vars(
            &radius,
            &[("--panel-radius", "12px"), ("--panel-fill", "#1f2124")],
        );
        let shadow = theme(&surface("panel", "shadow", r##"[{"color":"#ABCDEF"}]"##));
        assert_eq!(shadow.vars["--panel-shadow"], "0 0px 0px 0px #abcdef");
    }

    #[test]
    fn refuses_unknown_fields() {
        for (text, path) in [
            (with(r##""colors":{"acent":"#ffffff"}"##), "colors.acent"),
            (surface("panel", "gloss", "1"), "surfaces.panel.gloss"),
            (
                surface("button", "shadow", r##"[{"color":"#ffffff","x":1}]"##),
                "surfaces.button.shadow[0].x",
            ),
            (
                with(r##""title":{"glow":{"color":"#ffffff","size":1}}"##),
                "title.glow.size",
            ),
        ] {
            assert_eq!(
                refused(&text),
                format!("O campo {path} não existe nos temas da Arcádia. Confira o nome dele.")
            );
        }
    }

    #[test]
    fn refuses_invalid_values() {
        let check = |text: String, path: &str, expected: &str| {
            assert_eq!(
                refused(&text),
                format!("O valor do campo {path} não é aceito. Use {expected}."),
                "{text}"
            );
        };
        let color = |key: &str, value: &str| with(&format!(r#""colors":{{"{key}":"{value}"}}"#));
        check(color("ground", "#1f212480"), "colors.ground", OPAQUE);
        check(color("ink", "red"), "colors.ink", OPAQUE);
        check(color("ink", "#fff"), "colors.ink", OPAQUE);

        let six = r##"["#ffffff","#ffffff","#ffffff","#ffffff","#ffffff","#ffffff"]"##;
        for value in ["[]", six] {
            check(
                surface("panel", "fill", value),
                "surfaces.panel.fill",
                "uma lista de 1 a 5 cores",
            );
        }
        for item in [
            "url(https://x)",
            "#ffffff; color: red",
            "#ffffff 101%",
            "#ffffff 5em",
        ] {
            check(
                surface("panel", "fill", &format!(r#"["{item}"]"#)),
                "surfaces.panel.fill[0]",
                STOP,
            );
        }
        for value in ["33", "-1", "12.5", r#""12""#, "null"] {
            check(
                surface("panel", "radius", value),
                "surfaces.panel.radius",
                "um número inteiro de 0 a 32",
            );
        }
        check(with(r#""surfaces":{"panel":5}"#), "surfaces.panel", GROUP);
        check(with(r#""colors":[]"#), "colors", GROUP);
        check(
            with(r#""scene":"bubbles""#),
            "scene",
            "uma destas opções: meadow, aurora",
        );
        check(
            with(r#""font":"Comic Sans""#),
            "font",
            "uma destas opções: archivo, segoe",
        );
        for name in ["   ", &"a".repeat(41), r"a\nb"] {
            check(format!(r#"{{"name":"{name}"}}"#), "name", NAME);
        }
    }

    #[test]
    fn refuses_what_is_not_a_theme() {
        assert_eq!(refused("[]"), NOT_A_THEME);
        assert_eq!(refused(r#""texto""#), NOT_A_THEME);
        assert!(refused("{\n\"name\": \"X\",\n oops\n}").contains("na linha 3."));
        assert!(refused(r#"{"format":2,"novo":1}"#).contains("versão mais nova"));
        assert_eq!(
            refused("{}"),
            "Falta o nome do tema. Preencha o campo name."
        );
        assert_eq!(
            refused(&" ".repeat(MAX_BYTES + 1)),
            "Esse arquivo é grande demais."
        );
    }
}
