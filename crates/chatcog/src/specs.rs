//! What the engine knows about each provider's page. A description is data: selectors, limits and the address of a
//! new chat. Every function takes the text of a `specs.json`, either [`SPECS`] or one the app loaded.

use crate::json::{self, Value};
use crate::{Error, Text};

/// The descriptions that ship with the engine.
pub const SPECS: &str = include_str!("../specs.json");

/// Checks a whole `specs.json` before using it: the fields that every page needs, the type of each field that the engine
/// reads, the values it knows for each `kind`, `pick` and `escritura`, and that the addresses are `https:`. The first
/// problem is an `Error::Page` with the message `specs-invalid:<id>:<field>`, as in
/// `specs-invalid:chatgpt:composer.selector`; without an id when it is of the whole file (`specs-invalid::json` or
/// `specs-invalid::specs`). A field that the engine does not know is not a problem. Whether a selector is well written and
/// finds something, only the page can tell.
pub fn check(specs: &str) -> Result<(), Error> {
    let error = |id: &str, campo: &str| Error::Page {
        message: format!("specs-invalid:{id}:{campo}"),
    };
    let v = json::parse(sin_bom(specs)).ok_or_else(|| error("", "json"))?;
    let Some(Value::Object(todas)) = campo(&v, "specs") else {
        return Err(error("", "specs"));
    };
    todas.iter().try_for_each(|(id, spec)| {
        revisar(spec, CAMPOS, "")
            .and_then(|()| revisar_juntos(spec))
            .map_err(|campo| error(&id.to_string_lossy(), &campo))
    })
}

/// Lo que puede haber en un campo que el motor usa.
enum Forma {
    /// Un texto que no está en blanco: un selector, un nombre, un código.
    Texto,
    Entero,
    /// Una lista de textos.
    Textos,
    /// Uno de estos textos.
    Uno(&'static [&'static str]),
    /// Una dirección `https:` con su host.
    Https,
    Objeto(&'static [Campo]),
    /// Una lista de objetos.
    Objetos(&'static [Campo]),
}

/// El nombre de un campo, si tiene que estar y lo que lleva.
type Campo = (&'static str, bool, Forma);

const SI: bool = true;
const NO: bool = false;
const SELECTOR: &[Campo] = &[("selector", SI, Forma::Texto)];

/// Los campos que leen el motor y sus scripts de página.
const CAMPOS: &[Campo] = {
    use Forma::*;
    &[
        ("newConversationUrl", SI, Https),
        (
            "composer",
            SI,
            Objeto(&[
                ("selector", SI, Texto),
                ("kind", SI, Uno(&["textarea", "contenteditable"])),
            ]),
        ),
        (
            "escritura",
            NO,
            Uno(&["lineaParrafo", "insertText", "pegado"]),
        ),
        (
            "submit",
            SI,
            Objeto(&[
                ("kind", SI, Uno(&["click", "key"])),
                ("selector", NO, Texto),
                ("key", NO, Texto),
            ]),
        ),
        (
            "assistantMessage",
            SI,
            Objeto(&[
                ("selector", SI, Texto),
                ("pick", NO, Uno(&["last", "first", "todosDesdeUsuario"])),
                ("exclude", NO, Textos),
            ]),
        ),
        (
            "userMessage",
            NO,
            Objeto(&[
                ("selector", SI, Texto),
                ("pick", NO, Uno(&["last", "first"])),
            ]),
        ),
        (
            "completion",
            SI,
            Objeto(&[
                ("kind", SI, Uno(&["element-gone", "quiescence"])),
                ("selector", NO, Texto),
                ("quiescenceMs", NO, Entero),
            ]),
        ),
        (
            "timeouts",
            NO,
            Objeto(&[("composerMs", NO, Entero), ("submitReadyMs", NO, Entero)]),
        ),
        ("sinSesion", NO, Objeto(SELECTOR)),
        ("modelLabel", NO, Objeto(SELECTOR)),
        ("nuevaConversacion", NO, Objeto(&[("boton", SI, Texto)])),
        (
            "antesDeEnviar",
            NO,
            Objeto(&[("selector", SI, Texto), ("esperaMs", NO, Entero)]),
        ),
        (
            "bloquesSvg",
            NO,
            Objeto(&[("selector", SI, Texto), ("atributo", SI, Texto)]),
        ),
        ("fallaDeCarga", NO, Texto),
        (
            "informeEnIframe",
            NO,
            Objeto(&[
                ("turno", SI, Texto),
                ("iframe", SI, Texto),
                ("frameUrl", SI, Texto),
                ("contenido", SI, Texto),
            ]),
        ),
        (
            "canvas",
            NO,
            Objeto(&[
                ("mensaje", SI, Texto),
                ("abrir", SI, Texto),
                ("contenido", SI, Texto),
                ("cerrar", SI, Texto),
            ]),
        ),
        (
            "archivos",
            NO,
            Objeto(&[
                ("tarjeta", SI, Texto),
                ("titulo", SI, Texto),
                ("iframe", SI, Texto),
                ("contenido", SI, Texto),
            ]),
        ),
        (
            "fuentes",
            NO,
            Objeto(&[
                ("abrir", SI, Texto),
                ("enlaces", SI, Texto),
                ("cerrar", NO, Texto),
            ]),
        ),
        (
            "binarios",
            NO,
            Objeto(&[
                ("turno", NO, Texto),
                ("imagenes", NO, Texto),
                (
                    "descargas",
                    NO,
                    Objetos(&[
                        ("boton", SI, Texto),
                        ("texto", NO, Texto),
                        ("abrirAntes", NO, Texto),
                        ("pasos", NO, Textos),
                        ("cerrarDespues", NO, Texto),
                    ]),
                ),
            ]),
        ),
        (
            "adjuntos",
            NO,
            Objeto(&[
                ("maximo", NO, Entero),
                ("rechaza", NO, Textos),
                ("rechazaConBusqueda", NO, Textos),
                ("acepta", NO, Textos),
                ("motivo", NO, Texto),
            ]),
        ),
        ("limiteMensaje", NO, Entero),
        ("limiteArchivoBytes", NO, Entero),
    ]
};

/// Revisa un objeto; el error es la ruta del primer campo que no está bien, con `antes` delante.
fn revisar(v: &Value, campos: &[Campo], antes: &str) -> Result<(), String> {
    if !matches!(v, Value::Object(_)) {
        return Err(antes.trim_end_matches('.').into());
    }
    for (nombre, obligatorio, forma) in campos {
        let ruta = format!("{antes}{nombre}");
        // Un null vale lo mismo que no estar, como lo leen los scripts de página.
        let Some(v) = campo(v, nombre).filter(|v| **v != Value::Null) else {
            if *obligatorio {
                return Err(ruta);
            }
            continue;
        };
        let con_texto = |v: &Value| texto(v).is_some_and(|t| !t.trim().is_empty());
        let bien = match forma {
            Forma::Texto => con_texto(v),
            Forma::Entero => entero(v).is_some(),
            Forma::Textos => matches!(v, Value::List(l) if l.iter().all(con_texto)),
            Forma::Uno(valores) => texto(v).is_some_and(|t| valores.contains(&t.as_str())),
            Forma::Https => texto(v).is_some_and(|t| es_https(&t)),
            Forma::Objeto(campos) => {
                revisar(v, campos, &format!("{ruta}."))?;
                true
            }
            Forma::Objetos(campos) => match v {
                Value::List(l) => {
                    for (i, v) in l.iter().enumerate() {
                        revisar(v, campos, &format!("{ruta}[{i}]."))?;
                    }
                    true
                }
                _ => false,
            },
        };
        if !bien {
            return Err(ruta);
        }
    }
    Ok(())
}

/// Lo que falta según el valor de otro campo.
fn revisar_juntos(spec: &Value) -> Result<(), String> {
    for (cuando, valor, falta) in [
        ("submit.kind", "click", "submit.selector"),
        ("completion.kind", "element-gone", "completion.selector"),
        ("completion.kind", "quiescence", "completion.quiescenceMs"),
        (
            "assistantMessage.pick",
            "todosDesdeUsuario",
            "userMessage.selector",
        ),
    ] {
        let en = |ruta: &str| {
            let v = ruta.split('.').try_fold(spec, campo)?;
            (*v != Value::Null).then_some(v)
        };
        if en(cuando).and_then(texto).as_deref() == Some(valor) && en(falta).is_none() {
            return Err(falta.into());
        }
    }
    Ok(())
}

fn es_https(url: &str) -> bool {
    url.split_once("://").is_some_and(|(esquema, resto)| {
        let host = resto.split(['/', '?', '#']).next().unwrap_or_default();
        esquema.eq_ignore_ascii_case("https")
            && !host.is_empty()
            && !url.contains(char::is_whitespace)
    })
}

/// The `specs.json` of a folder, or None if it is missing, unreadable or not right for [`check`].
pub fn from_folder(folder: &std::path::Path) -> Option<String> {
    let texto = std::fs::read_to_string(folder.join("specs.json")).ok()?;
    check(&texto).is_ok().then(|| sin_bom(&texto).into())
}

/// Un archivo guardado en Windows puede traer la marca de orden de bytes.
fn sin_bom(texto: &str) -> &str {
    texto.strip_prefix('\u{feff}').unwrap_or(texto)
}

/// Every description with its id, in the order of the file.
pub fn all(specs: &str) -> Vec<(Text, Value)> {
    match json::parse(sin_bom(specs))
        .as_ref()
        .and_then(|v| campo(v, "specs"))
    {
        Some(Value::Object(s)) => s.clone(),
        _ => Vec::new(),
    }
}

/// One description as compact JSON.
pub fn page(specs: &str, id: &str) -> Option<String> {
    let mut b = Vec::new();
    json::write(&spec(specs, id)?, &mut b);
    String::from_utf8(b).ok()
}

/// The address that opens a new chat.
pub fn url(specs: &str, id: &str) -> Option<String> {
    texto(campo(&spec(specs, id)?, "newConversationUrl")?)
}

/// How many files a message takes (None: no known limit) and the extensions the page rejects.
/// `with_search` adds the ones it rejects while its web search is on. A page that takes only some types says so in
/// [`accepted_attachments`].
pub fn attachments(specs: &str, id: &str, with_search: bool) -> (Option<usize>, Vec<String>) {
    let s = spec(specs, id);
    let Some(a) = s.as_ref().and_then(|s| campo(s, "adjuntos")) else {
        return (None, Vec::new());
    };
    let mut rechaza = lista(a, "rechaza");
    if with_search {
        rechaza.extend(lista(a, "rechazaConBusqueda"));
    }
    (campo(a, "maximo").and_then(entero), rechaza)
}

/// Why the page takes no files, as the code its description gives (`weekly-upload-limit`).
pub fn attachments_reason(specs: &str, id: &str) -> Option<String> {
    texto(campo(campo(&spec(specs, id)?, "adjuntos")?, "motivo")?)
}

/// The only extensions the page takes as attachments; empty when its description lists none.
pub fn accepted_attachments(specs: &str, id: &str) -> Vec<String> {
    spec(specs, id)
        .and_then(|s| Some(lista(campo(&s, "adjuntos")?, "acepta")))
        .unwrap_or_default()
}

/// How many characters one message takes, if the page has a limit.
pub fn max_message_chars(specs: &str, id: &str) -> Option<usize> {
    entero(campo(&spec(specs, id)?, "limiteMensaje")?)
}

/// How many bytes of an attached file the provider reads, if it was measured.
pub fn max_file_bytes(specs: &str, id: &str) -> Option<usize> {
    entero(campo(&spec(specs, id)?, "limiteArchivoBytes")?)
}

/// A provider's name as people know it; an unknown id gets a capital first letter.
pub fn provider_name(id: &str) -> String {
    let conocido = match id {
        "chatgpt" => "ChatGPT",
        "gemini" => "Gemini",
        "claude" => "Claude",
        "grok" => "Grok",
        "mistral" => "Mistral",
        "glm" => "GLM",
        "kimi" => "Kimi",
        "qwen" => "Qwen",
        "deepseek" => "DeepSeek",
        "muse" => "Muse",
        _ => {
            let mut c = id.chars();
            return c
                .next()
                .map(|p| p.to_uppercase().chain(c).collect())
                .unwrap_or_default();
        }
    };
    conocido.to_string()
}

fn spec(specs: &str, id: &str) -> Option<Value> {
    all(specs)
        .into_iter()
        .find(|(k, _)| k.as_str() == Some(id))
        .map(|(_, v)| v)
}

fn campo<'v>(v: &'v Value, clave: &str) -> Option<&'v Value> {
    match v {
        Value::Object(o) => o
            .iter()
            .find(|(k, _)| k.as_str() == Some(clave))
            .map(|(_, v)| v),
        _ => None,
    }
}

fn texto(v: &Value) -> Option<String> {
    match v {
        Value::Text(t) => t.as_str().map(str::to_string),
        _ => None,
    }
}

fn entero(v: &Value) -> Option<usize> {
    match v {
        Value::Integer(n) => usize::try_from(*n).ok(),
        _ => None,
    }
}

fn lista(v: &Value, clave: &str) -> Vec<String> {
    match campo(v, clave) {
        Some(Value::List(l)) => l.iter().filter_map(texto).collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_limite_de_archivo_solo_lo_tiene_deepseek() {
        assert_eq!(max_file_bytes(SPECS, "deepseek"), Some(90000));
        assert_eq!(max_file_bytes(SPECS, "kimi"), None);
        assert_eq!(max_file_bytes(SPECS, "no-existe"), None);
    }

    #[test]
    fn la_spec_y_la_url_de_un_proveedor_salen_de_las_specs() {
        let s = r#"{"specs":{"x":{"newConversationUrl":"https://x.test/","a":1}}}"#;
        assert_eq!(
            page(s, "x").as_deref(),
            Some(r#"{"newConversationUrl":"https://x.test/","a":1}"#)
        );
        assert_eq!(url(s, "x").as_deref(), Some("https://x.test/"));
        assert_eq!(page(s, "y"), None);
    }

    #[test]
    fn un_specs_json_valido_en_la_carpeta_reemplaza_al_compilado() {
        let d = std::env::temp_dir().join(format!("cc-specs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(from_folder(&d), None);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("specs.json"), "{no es json").unwrap();
        assert_eq!(from_folder(&d), None);
        std::fs::write(d.join("specs.json"), "[1]").unwrap();
        assert_eq!(from_folder(&d), None);
        std::fs::write(d.join("specs.json"), r#"{"specs":{}}"#).unwrap();
        assert_eq!(from_folder(&d).as_deref(), Some(r#"{"specs":{}}"#));
        std::fs::write(d.join("specs.json"), r#"{"specs":{"x":{}}}"#).unwrap();
        assert_eq!(from_folder(&d), None, "una descripción sin sus campos");
        std::fs::write(d.join("specs.json"), SPECS).unwrap();
        assert!(from_folder(&d).is_some());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn una_descripcion_mal_hecha_dice_donde() {
        // La marca de orden de bytes de un archivo guardado en Windows no es un problema.
        assert_eq!(check(&format!("\u{feff}{SPECS}")), Ok(()));
        assert_eq!(check(SPECS), Ok(()));
        let problema = |specs: &str| match check(specs) {
            Err(Error::Page { message }) => message,
            otro => format!("{otro:?}"),
        };
        for (specs, dice) in [
            ("{no es json", "specs-invalid::json"),
            ("[1]", "specs-invalid::specs"),
            (r#"{"specs":[]}"#, "specs-invalid::specs"),
            (r#"{"specs":{"x":1}}"#, "specs-invalid:x:"),
            (
                r#"{"specs":{"x":{}}}"#,
                "specs-invalid:x:newConversationUrl",
            ),
        ] {
            assert_eq!(problema(specs), dice, "{specs}");
        }
        // Una que está bien, y la misma con un solo cambio.
        let buena = r##"{"specs":{"x":{"newConversationUrl":"https://x.test/","composer":{"selector":"#c","kind":"textarea"},"submit":{"kind":"click","selector":"#b"},"assistantMessage":{"selector":".a","pick":"last"},"completion":{"kind":"quiescence","quiescenceMs":1500},"binarios":{"descargas":[{"boton":"b"}]},"canvas":null,"campoNuevo":{"a":[1]}}}}"##;
        assert_eq!(check(buena), Ok(()));
        for (de, a, campo) in [
            ("https://x.test/", "http://x.test/", "newConversationUrl"),
            ("https://x.test/", "https:///a", "newConversationUrl"),
            ("\"#c\"", "3", "composer.selector"),
            ("\"#c\"", "\" \"", "composer.selector"),
            ("textarea", "input", "composer.kind"),
            ("\"kind\":\"click\",", "", "submit.kind"),
            (",\"selector\":\"#b\"", "", "submit.selector"),
            ("\"last\"", "\"ultimo\"", "assistantMessage.pick"),
            ("\"last\"", "\"todosDesdeUsuario\"", "userMessage.selector"),
            ("quiescence\"", "element-gone\"", "completion.selector"),
            (",\"quiescenceMs\":1500", "", "completion.quiescenceMs"),
            ("1500", "\"1500\"", "completion.quiescenceMs"),
            ("1500", "-1", "completion.quiescenceMs"),
            ("[{\"boton\":\"b\"}]", "{}", "binarios.descargas"),
            ("\"boton\":\"b\"", "", "binarios.descargas[0].boton"),
            ("null", "{}", "canvas.mensaje"),
            ("\"canvas\":null", "\"escritura\":\"tecla\"", "escritura"),
            (
                "\"canvas\":null",
                "\"sinSesion\":{\"selector\":[]}",
                "sinSesion.selector",
            ),
            (
                "\"canvas\":null",
                "\"adjuntos\":{\"rechaza\":[1]}",
                "adjuntos.rechaza",
            ),
        ] {
            assert!(buena.contains(de), "{de}");
            assert_eq!(
                problema(&buena.replacen(de, a, 1)),
                format!("specs-invalid:x:{campo}"),
                "{de} → {a}"
            );
        }
    }

    #[test]
    fn muse_trae_los_selectores_medidos_en_el_perfil_de_prueba() {
        // Medidos por CDP el 2026-11-26. Todos por atributos que no dependen del idioma salvo el
        // composer (aria-label=Mensaje, localizado); tiene una alternativa por clases, sin medir en vivo.
        let muse = crate::json::parse(&page(SPECS, "muse").expect("muse está en las specs"))
            .expect("la spec de muse es JSON");
        let texto = |ruta: &[&str]| {
            let mut v = &muse;
            for k in ruta {
                let Value::Object(o) = v else { return None };
                v = &o.iter().find(|(n, _)| n.as_str() == Some(*k))?.1;
            }
            match v {
                Value::Text(t) => t.as_str().map(str::to_string),
                _ => None,
            }
        };
        for (ruta, esperado) in [
            (
                ["composer", "selector"],
                "textarea[aria-label=Mensaje], textarea.text-text-primary.resize-none",
            ),
            (["composer", "kind"], "textarea"),
            (
                ["submit", "selector"],
                "button[data-pel-click=chat_send_message]",
            ),
            (
                ["responseRoot", "selector"],
                "[data-hatch-vt-pane=chat-feed]",
            ),
            (
                ["assistantMessage", "selector"],
                "[data-message-role=assistant]",
            ),
            (["assistantMessage", "pick"], "todosDesdeUsuario"),
            (["userMessage", "selector"], "[data-message-role=user]"),
            (["completion", "kind"], "quiescence"),
        ] {
            assert_eq!(
                texto(&ruta).as_deref(),
                Some(esperado),
                "muse.{}",
                ruta.join(".")
            );
        }
    }

    #[test]
    fn el_codigo_de_un_svg_se_busca_solo_donde_la_pagina_lo_guarda() {
        // Medido en HTML guardado del 2026-12-27. Gemini muestra sus SVG en un iframe que no trae el código.
        let bloques: Vec<_> = all(SPECS)
            .iter()
            .filter_map(|(id, v)| {
                let b = campo(v, "bloquesSvg")?;
                let de = |k| campo(b, k).and_then(texto);
                Some([id.as_str()?.to_string(), de("selector")?, de("atributo")?])
            })
            .collect();
        let chatgpt = r#"[data-code-block][data-language="svg"][data-markdown-copy-text]"#;
        let mistral = r#"div.markdown-fenced-code-root img[src^="data:image/svg+xml"]"#;
        assert_eq!(
            bloques,
            [
                ["chatgpt", chatgpt, "data-markdown-copy-text"],
                ["mistral", mistral, "src"],
            ]
        );
    }

    // Grok cambió a clases con hash y el selector por clases dio 0 coincidencias.
    // El selector vigente va por atributos estables, medidos el 2026-12-01 en la página real.
    #[test]
    fn grok_lee_la_respuesta_por_atributos_estables() {
        let grok = crate::json::parse(&page(SPECS, "grok").expect("grok está en las specs"))
            .expect("la spec de grok es JSON");
        let objeto = |v: &Value, k: &str| -> Option<Value> {
            let Value::Object(o) = v else { return None };
            o.iter()
                .find(|(n, _)| n.as_str() == Some(k))
                .map(|(_, x)| x.clone())
        };
        let mensaje = objeto(&grok, "assistantMessage").expect("assistantMessage");
        let selector = match objeto(&mensaje, "selector") {
            Some(Value::Text(t)) => t.as_str().unwrap().to_string(),
            _ => panic!("assistantMessage.selector no es texto"),
        };
        assert_eq!(
            selector,
            "[data-testid=\"assistant-message\"] [data-response-markdown]"
        );
        assert!(!selector.contains("response-content-markdown"));
        let Some(Value::List(exclude)) = objeto(&mensaje, "exclude") else {
            panic!("assistantMessage.exclude no es lista")
        };
        let exclude: Vec<_> = exclude
            .iter()
            .filter_map(|v| match v {
                Value::Text(t) => t.as_str().map(str::to_string),
                _ => None,
            })
            .collect();
        assert_eq!(exclude, ["[data-code-card] > div:not(:has(pre))"]);
    }

    #[test]
    fn glm_lee_solo_la_respuesta_final_sin_los_mensajes_de_avance() {
        let glm = crate::json::parse(&page(SPECS, "glm").expect("glm está en las specs"))
            .expect("la spec de glm es JSON");
        let Value::Object(o) = &glm else {
            panic!("glm no es objeto")
        };
        let mensaje = o
            .iter()
            .find(|(n, _)| n.as_str() == Some("assistantMessage"))
            .map(|(_, x)| x.clone())
            .expect("assistantMessage");
        let Value::Object(m) = &mensaje else {
            panic!("assistantMessage no es objeto")
        };
        let selector = m
            .iter()
            .find(|(n, _)| n.as_str() == Some("selector"))
            .and_then(|(_, x)| match x {
                Value::Text(t) => t.as_str().map(str::to_string),
                _ => None,
            })
            .expect("assistantMessage.selector es texto");
        // Cada mensaje de avance y la respuesta final son un hijo .chat-markdown: se toma el último, no todo .markdown-prose.
        // La segunda parte cubre un mensaje sin hijos .chat-markdown: sin ella se leería la respuesta anterior.
        assert_eq!(
            selector,
            ".chat-assistant .markdown-prose > .chat-markdown, .chat-assistant .markdown-prose:not(:has(> .chat-markdown))"
        );
    }

    // El tope y los rechazos de cada página salen de su spec.
    #[test]
    fn los_adjuntos_de_cada_pagina_salen_de_su_spec() {
        assert_eq!(
            attachments(SPECS, "kimi", false),
            (Some(10), vec!["webp".to_string()])
        );
        assert_eq!(attachments(SPECS, "chatgpt", true), (Some(20), Vec::new()));
        assert_eq!(attachments(SPECS, "no-existe", true), (None, Vec::new()));
        assert_eq!(
            attachments(SPECS, "perplexity", false),
            (Some(0), Vec::new())
        );
        // Qwen descarta las imágenes solo con su búsqueda web activa.
        assert_eq!(attachments(SPECS, "qwen", false), (Some(5), Vec::new()));
        assert_eq!(
            attachments(SPECS, "qwen", true).1,
            ["png", "jpg", "gif", "webp"]
        );
        assert_eq!(
            attachments_reason(SPECS, "perplexity").as_deref(),
            Some("weekly-upload-limit")
        );
        assert_eq!(attachments_reason(SPECS, "kimi"), None);
    }

    #[test]
    fn lo_que_acepta_cada_pagina_sale_de_su_spec() {
        assert_eq!(accepted_attachments(SPECS, "consensus"), ["pdf"]);
        for id in ["kimi", "no-existe"] {
            assert!(accepted_attachments(SPECS, id).is_empty(), "{id}");
        }
    }

    // Medidos el 2026-12-28 en la página real. El mensaje de la persona empieza con :is() porque sonda.js agrupa por el
    // primer tramo del selector: con «main» de primero, todos los mensajes de un chat contarían como uno.
    #[test]
    fn consensus_trae_los_selectores_medidos_en_su_pagina() {
        let consensus = page(SPECS, "consensus").expect("consensus está en las specs");
        let mut faltan = vec![
            r#""composer":{"selector":"textarea[data-testid=\"new-thread-input\"], textarea[data-testid=\"ask-followup-expanded-input\"]","kind":"textarea"}"#,
            r#""assistantMessage":{"selector":"main article .prose","pick":"last"}"#,
            r#""userMessage":{"selector":":is(main article .justify-end) h2","pick":"first"}"#,
            r#""completion":{"kind":"element-gone","selector":"main [data-testid=\"streaming\"], main [data-testid^=\"meter-bar-\"][data-testid$=\"-loading\"], main .text-shimmer-base, main article svg.animate-spin","quiescenceMs":3000}"#,
        ];
        faltan.retain(|campo| !consensus.contains(campo));
        assert!(faltan.is_empty(), "{faltan:#?}");
    }

    #[test]
    fn el_largo_de_un_mensaje_sale_de_la_spec_solo_si_la_pagina_lo_limita() {
        assert_eq!(max_message_chars(SPECS, "consensus"), Some(10000));
        for id in ["claude", "no-existe"] {
            assert_eq!(max_message_chars(SPECS, id), None, "{id}");
        }
    }

    #[test]
    fn el_nombre_de_un_proveedor_sin_grafia_propia_lleva_mayuscula_inicial() {
        assert_eq!(provider_name("consensus"), "Consensus");
    }
}
