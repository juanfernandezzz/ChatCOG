//! Runs the page scripts in a headless Chrome, on made-up pages served from this computer:
//! `cargo test -p chatcog --test pages`. Only on Linux. `CHROME` names another browser.
#![cfg(target_os = "linux")]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use chatcog::json;

/// Ningún caso se cuelga: pasado esto, falla.
const TECHO: Duration = Duration::from_secs(60);

/// Lo que cada caso tiene a mano. Los scripts entran como los mete WebView2, como scripts sueltos de la página, y se les
/// habla solo con pedir y consultar. Un módulo, para no chocar con los nombres de la página.
const AYUDAS: &str = r#"
const pausa = (ms) => new Promise((r) => setTimeout(r, ms));
const traer = async (ruta) => (await fetch(ruta)).text();
const SPECS = JSON.parse(await traer("/specs.json")).specs;
const errores = [];
addEventListener("error", (e) => errores.push(e.message));
const cargar = async (nombre) => document.head.append(Object.assign(document.createElement("script"), { textContent: await traer(`/page/${nombre}.js`) }));
let numero = 0;
const pedir = async (objeto, op, spec, datos = {}) => {
    const id = `p${++numero}`;
    const r = window[objeto].pedir(JSON.stringify({ id, op, spec, ...datos }));
    for (let e; r === "ok"; await pausa(20))
        if ((e = JSON.parse(window[objeto].consultar(id))).estado !== "pendiente")
            return e.resultado ?? { error: e.error };
    return { error: r };
};
const leer = (spec) => pedir("__chatcog", "leer", spec);
const escribir = (spec, texto, datos) => pedir("__chatcog", "escribir", spec, { texto, ...datos });
const enviar = (spec, texto, datos) => pedir("__chatcogSend", "enviar", spec, { texto, previos: 0, ...datos });
"#;

struct Chrome(Child, PathBuf);

impl Drop for Chrome {
    fn drop(&mut self) {
        // El grupo entero: google-chrome es un script, y el navegador es hijo suyo.
        let grupo = format!("-{}", self.0.id());
        let _ = Command::new("kill").args(["-9", "--", &grupo]).status();
        let _ = self.0.wait();
        let _ = std::fs::remove_dir_all(&self.1);
    }
}

fn abrir(url: &str) -> Chrome {
    static PERFIL: AtomicU32 = AtomicU32::new(0);
    let perfil = std::env::temp_dir().join(format!(
        "chatcog-pages-{}-{}",
        std::process::id(),
        PERFIL.fetch_add(1, Ordering::Relaxed)
    ));
    let navegador = std::env::var("CHROME").unwrap_or_else(|_| "google-chrome".into());
    let hijo = Command::new(&navegador)
        // Sin el encierro de Chrome, que no arranca como root: las páginas son solo las de este archivo.
        .args(["--headless", "--no-sandbox", "--no-first-run"])
        .args(["--disable-gpu", "--disable-background-networking"])
        .arg(format!("--user-data-dir={}", perfil.display()))
        .arg(url)
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap_or_else(|e| panic!("{navegador} did not start ({e}); set CHROME"));
    Chrome(hijo, perfil)
}

/// Contesta un pedido del navegador; devuelve lo que la página publicó como resultado.
fn atender(mut c: TcpStream, pagina: &str) -> Option<String> {
    c.set_nonblocking(false).ok()?;
    c.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut r = BufReader::new(c.try_clone().ok()?);
    let (mut pedido, mut largo) = (String::new(), 0);
    r.read_line(&mut pedido).ok()?;
    loop {
        let mut linea = String::new();
        r.read_line(&mut linea).ok()?;
        if linea.trim().is_empty() {
            break;
        }
        if let Some(n) = linea.to_ascii_lowercase().strip_prefix("content-length:") {
            largo = n.trim().parse().ok()?;
        }
    }
    let mut cuerpo = vec![0; largo];
    r.read_exact(&mut cuerpo).ok()?;
    let ruta = pedido.split([' ', '?']).nth(1)?.trim_start_matches('/');
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR"));
    let texto = match ruta {
        "" => Some(pagina.to_string()),
        _ if ruta == "specs.json" || ruta.starts_with("page/") => {
            std::fs::read_to_string(raiz.join(ruta)).ok()
        }
        _ => std::fs::read_to_string(raiz.join("tests/pages").join(ruta)).ok(),
    };
    let (estado, texto) = texto.map_or(("404 Not Found", String::new()), |t| ("200 OK", t));
    let tipo = if ruta.ends_with(".js") {
        "text/javascript"
    } else {
        "text/html"
    };
    let _ = write!(
        c,
        "HTTP/1.1 {estado}\r\nContent-Type: {tipo}; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{texto}",
        texto.len()
    );
    pedido
        .starts_with("POST ")
        .then(|| String::from_utf8_lossy(&cuerpo).into_owned())
}

/// Abre `html` en un navegador nuevo, con los scripts cargados, y devuelve como JSON lo que devuelve `caso`.
fn en_pagina(html: &str, scripts: &[&str], caso: &str) -> String {
    let cargas: String = scripts
        .iter()
        .map(|s| format!("await cargar(\"{s}\");"))
        .collect();
    let pagina = format!(
        "{html}\n<script type=\"module\">{AYUDAS}\nlet r; try {{ {cargas} r = await (async () => {{ {caso} }})(); }} catch (e) {{ r = {{ excepcion: String(e), errores }}; }}\nawait fetch(\"/resultado\", {{ method: \"POST\", body: JSON.stringify(r) ?? \"null\" }});</script>"
    );
    let servidor = TcpListener::bind("127.0.0.1:0").expect("a local port");
    servidor.set_nonblocking(true).expect("nonblocking");
    let _chrome = abrir(&format!(
        "http://{}/",
        servidor.local_addr().expect("the port")
    ));
    let limite = Instant::now() + TECHO;
    while Instant::now() < limite {
        match servidor.accept() {
            Ok((c, _)) => {
                if let Some(r) = atender(c, &pagina) {
                    return r;
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    panic!("the page gave no result in {TECHO:?}");
}

/// Una página de prueba de tests/pages.
fn pagina(nombre: &str) -> String {
    let ruta = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/pages")
        .join(nombre);
    std::fs::read_to_string(ruta).expect(nombre)
}

const PAGINA: &[&str] = &["markdown", "pagina"];
const CON_ENVIO: &[&str] = &["markdown", "pagina", "enviar"];

#[test]
fn every_selector_of_the_descriptions_is_valid() {
    let r = en_pagina(
        "<main></main>",
        PAGINA,
        r#"
        const campos = ["selector", "turno", "boton", "abrirAntes", "imagenes", "exclude", "iframe", "contenido", "cerrar", "abrir", "mensaje", "tarjeta", "titulo", "cerrarDespues", "pasos", "fallaDeCarga", "enlaces"];
        const malos = [];
        let vistos = 0;
        const mirar = (id, clave, valor) => {
            if (Array.isArray(valor))
                valor.forEach((v) => mirar(id, clave, v));
            else if (valor && typeof valor === "object")
                Object.entries(valor).forEach(([k, v]) => mirar(id, k, v));
            else if (typeof valor === "string" && campos.includes(clave)) {
                vistos++;
                try { document.querySelector(valor); } catch { malos.push([id, clave, valor]); }
            }
        };
        for (const [id, s] of Object.entries(SPECS)) mirar(id, "", s);
        return [vistos > 60, malos];"#,
    );
    assert_eq!(r, "[true,[]]");
}

#[test]
fn a_quiet_answer_finishes_only_after_its_quiet_time() {
    let r = en_pagina(
        r#"<div data-testid="assistant-message"><div data-response-markdown>Listo</div></div>"#,
        PAGINA,
        r#"
        const spec = { ...SPECS.grok, completion: { ...SPECS.grok.completion, quiescenceMs: 400 } };
        const estado = () => pedir("__chatcog", "estado", spec);
        const antes = (await estado()).fin;
        await pausa(600);
        return [antes, (await estado()).fin];"#,
    );
    assert_eq!(r, r#"[null,"deducido"]"#);
}

#[test]
fn the_state_brings_the_end_of_the_last_answer_when_asked() {
    // La marca está también en la pregunta y en la respuesta de antes; el final que llega es el de la última.
    let r = en_pagina(
        r#"<div data-testid="user-message">Termina con [[FIN]]</div>
<div data-testid="assistant-message"><div data-response-markdown><p>Antes</p><p>[[FIN]]</p></div></div>
<div data-testid="user-message">Otra. Termina con [[FIN]]</div>
<div data-testid="assistant-message"><div data-response-markdown id="ultima"><p>Una respuesta larga</p></div></div>"#,
        PAGINA,
        r#"
        const estado = async (cola) => (await pedir("__chatcog", "estado", SPECS.grok, { cola })).cola;
        const r = [await estado(0), await estado(5)];
        document.getElementById("ultima").insertAdjacentHTML("beforeend", "<p><strong>[[FIN]]</strong></p>\n ");
        return [...r, await estado(8), await estado(500)];"#,
    );
    assert_eq!(
        r,
        r#"["","larga","\n[[FIN]]","Una respuesta larga\n[[FIN]]"]"#
    );
}

const CON_FORMATO: &str = r##"## Un *título*

Texto con **negrita** y *cursiva*,
**dos tramos**, ``let a = `b`;`` y [un enlace](ORIGEN/camino?a=1#b).

Son 10<sup>-3</sup> m, H<sub>2</sub>O, 42<sup>[1](<https://fuente.test/a_(b)>)</sup> y
$x^2$
o y<sup>z<sup>3</sup></sup>.

3. Tres

   Otro párrafo
4. Cuatro
   - uno
   - dos

     ```sh
     ls
     cd
     ```

> Una cita
>
> de dos párrafos

| País | a \| b |
| --- | --- |
| Chile | **1**<br>dos |
|  | 3 |

|  |  |
| --- | --- |
| sin | encabezado |

````python
if a:
    print("```")
````

---

1\. no es lista  
\# no es título

2 * 3 * 4, \*literal\*, snake_case, \<b>, [no\](enlace) y \\\*

sin dirección, [correo](mailto:a@b.test), ftp"##;

#[test]
fn an_answer_is_read_as_markdown_too() {
    // El mismo texto que sin el Markdown: la copia es una sola, y el Markdown se saca antes.
    let r = en_pagina(
        &pagina("markdown.html"),
        PAGINA,
        r##"
        const spec = { composer: { selector: "#no", kind: "textarea" }, assistantMessage: { selector: ".respuesta", exclude: [".excluido"] }, userMessage: { selector: ".usuario" }, completion: { kind: "quiescence", quiescenceMs: 1500 } };
        const r = await leer(spec);
        const nada = await leer({ ...spec, assistantMessage: { selector: ".otra" } });
        return [r.markdown, nada.markdown, nada.text].map((t) => t?.replaceAll(location.origin, "ORIGEN"));"##,
    );
    let Some(json::Value::List(r)) = json::parse(&r) else {
        panic!("{r}");
    };
    let texto = |i: usize| match &r[i] {
        json::Value::Text(t) => Some(t.to_string_lossy()),
        _ => None,
    };
    assert_eq!(texto(0).as_deref(), Some(CON_FORMATO));
    assert_eq!((texto(1), texto(2).as_deref()), (None, Some("")));
}

#[test]
fn the_markdown_keeps_what_an_odd_page_gives() {
    let r = en_pagina(
        "<main></main>",
        PAGINA,
        r##"
        const md = (html) => { const d = document.createElement("div"); d.innerHTML = html; return __chatcogMarkdown(d); };
        return [
            "<p>a <math><msup></msup></math> b</p>",
            "<p>son <math><mfrac><mn>1</mn><mn>2</mn></mfrac></math> o <math><mfrac><mrow><mi>a</mi><mo>+</mo><mn>1</mn></mrow><mi>b</mi></mfrac></math></p>",
            '<a href="https://a.test/">ver [1</a> <a href="https://a.test/">[2]</a>',
            '<div><code class="language-py">def f():\n    return 1</code></div>',
            "<p>usa <code>a = 1<br>b = 2</code></p>",
            "<p>usa <code>npm\ninstall</code> ya, <b><code>a\nb</code></b></p>",
            '<a href="https://a.test/">ver [1 <code>x[</code> a\\[b]</a>',
            "<p><math><mn>1</mn><mfrac><mn>1</mn><mn>2</mn></mfrac></math></p>",
            '<pre><div class="cm-content"><code>x = 1</code></div></pre>',
            "<p>Total<br>=</p>",
            '<div><span>python</span><code class="language-python">if a:\n    b()</code></div>',
            "<div><span>sh</span><code>cd a\nls</code></div>",
            '<p>Corre: <code style="white-space:pre">a = 1\nb = 2</code></p>',
        ].map(md).concat((() => { const c = document.createElement("code"); c.textContent = "x\ny"; return __chatcogMarkdown(c); })());"##,
    );
    let Some(json::Value::List(r)) = json::parse(&r) else {
        panic!("{r}");
    };
    let r: Vec<_> = r
        .iter()
        .map(|v| match v {
            json::Value::Text(t) => t.to_string_lossy().into_owned(),
            _ => "null".into(),
        })
        .collect();
    assert_eq!(
        r,
        [
            "a b",
            "son 1/2 o (a+1)/b",
            r"[ver \[1](https://a.test/) [[2]](https://a.test/)",
            "```py\ndef f():\n    return 1\n```",
            "usa\n\n```\na = 1\nb = 2\n```",
            "usa `npm install` ya, **`a b`**",
            r"[ver \[1 `x[` a\\\[b\]](https://a.test/)",
            "1 1/2",
            "```\nx = 1\n```",
            "Total  \n\\=",
            "python\n\n```python\nif a:\n    b()\n```",
            "sh\n\n```\ncd a\nls\n```",
            "Corre:\n\n```\na = 1\nb = 2\n```",
            "```\nx\ny\n```",
        ]
    );
}

#[test]
fn an_answer_without_markdown_still_gives_its_text() {
    // Un elemento que la conversión no puede leer; con el canvas, el Markdown a medias tampoco va.
    let r = en_pagina(
        r#"<div class="respuesta"><mark>hola</mark></div><button class="abrir">Ver</button><div id="lienzo">Informe</div>"#,
        &["markdown", "pagina", "leer-todos"],
        r##"
        const leerAtributo = Element.prototype.getAttribute;
        Element.prototype.getAttribute = function (n) { if (this.tagName === "MARK") throw new Error("no"); return leerAtributo.call(this, n); };
        const spec = { composer: { selector: "#no", kind: "textarea" }, assistantMessage: { selector: ".respuesta" }, completion: { kind: "quiescence", quiescenceMs: 1500 } };
        const sola = await pedir("__chatcog", "leer", spec);
        const canvas = { mensaje: "body", abrir: ".abrir", contenido: "#lienzo", cerrar: ".cerrar" };
        const con = await pedir("__chatcog", "leer", { ...spec, canvas });
        document.body.insertAdjacentHTML("afterbegin", '<div class="usuario">a</div><div class="respuesta">uno</div>');
        const todas = await pedir("__chatcogAll", "leer", { ...spec, userMessage: { selector: ".usuario" } });
        return [sola.text, sola.markdown, con.text, con.markdown, todas.text, todas.markdown];"##,
    );
    assert_eq!(
        r,
        r#"["hola",null,"hola\n\nInforme",null,"uno\n\nhola",null]"#
    );
}

#[test]
fn the_markdown_joins_the_same_parts_as_the_text() {
    let r = en_pagina(
        r#"<div class="usuario">a</div>
<div class="turno"><div class="respuesta"><p>Uno</p><div class="svg" data-codigo="<svg/>">dibujo</div></div></div>
<div class="turno"><div class="respuesta"><b>Dos</b><button class="abrir">Ver</button></div></div>
<div class="respuesta" id="vacia"> </div>
<div id="lienzo"><h1>Informe</h1></div>"#,
        &["markdown", "pagina", "leer-todos"],
        r##"
        const spec = { composer: { selector: "#no", kind: "textarea" }, assistantMessage: { selector: ".respuesta", exclude: ["button"] }, userMessage: { selector: ".usuario" }, completion: { kind: "quiescence", quiescenceMs: 1500 }, bloquesSvg: { selector: ".svg", atributo: "data-codigo" } };
        const todas = await pedir("__chatcogAll", "leer", spec);
        document.getElementById("vacia").remove();
        const canvas = { mensaje: ".turno", abrir: ".abrir", contenido: "#lienzo", cerrar: ".cerrar" };
        const una = await leer({ ...spec, canvas });
        const mensaje = [una.text, una.markdown].map((t, i) => t.slice(0, una.finDelMensaje[i]));
        return [todas.text, todas.markdown, una.text, una.markdown, ...mensaje, `${todas.finDelMensaje}`];"##,
    );
    let esperado = [
        "Uno\n<svg/>\n\nDos",
        "Uno\n\n```svg\n<svg/>\n```\n\n**Dos**",
        "Dos\n\nInforme",
        "**Dos**\n\n# Informe",
        // Hasta donde se busca la marca del final.
        "Dos",
        "**Dos**",
        "null",
    ];
    let mut b = Vec::new();
    json::write(
        &json::Value::List(esperado.map(|t| json::Value::Text(t.into())).into()),
        &mut b,
    );
    assert_eq!(r, String::from_utf8(b).unwrap());
}

#[test]
fn a_missing_composer_says_why() {
    let r = en_pagina(
        r#"<a id="entrar" href="/login">Log in</a>"#,
        PAGINA,
        r##"
        const { sinSesion, ...sin } = SPECS.grok;
        const con = (selector) => ({ ...sin, sinSesion: { selector } });
        const causa = async (spec) => (await pedir("__chatcog", "diagnostico", spec)).sinCompositor;
        const r = [await causa(con("#entrar")), await causa(con("#otra")), await causa(con("a[")), await causa(sin)];
        document.body.insertAdjacentHTML("beforeend", '<div id="cuadro" contenteditable="true"></div>');
        const composer = { ...sin.composer, selector: "#cuadro" };
        return [...r, await causa({ ...con("#entrar"), composer }), (await escribir({ ...con("#entrar"), timeouts: { composerMs: 100 } }, "a")).error];"##,
    );
    assert_eq!(
        r,
        r#"["signed-out","page-changed","page-changed","composer-missing",null,"no-composer"]"#
    );
}

#[test]
fn a_message_leaves_only_with_its_text_and_an_enabled_button() {
    let r = en_pagina(
        &pagina("turnos.html"),
        CON_ENVIO,
        r##"
        const spec = { composer: { selector: "#compositor", kind: "textarea" }, escritura: "insertText", submit: { kind: "click", selector: "#enviar" }, assistantMessage: { selector: ".respuesta" }, userMessage: { selector: ".usuario" }, completion: { kind: "quiescence", quiescenceMs: 1500 }, timeouts: { submitReadyMs: 200 } };
        const boton = document.getElementById("enviar");
        const r = [(await enviar(spec, "hola")).estado];
        r.push((await escribir(spec, "hola")).ok, (await enviar(spec, "otro")).estado);
        boton.disabled = true;
        r.push((await enviar(spec, "hola")).estado);
        boton.disabled = false;
        r.push((await enviar({ ...spec, submit: { kind: "click", selector: "#no-esta" } }, "hola")).estado, mensajes());
        r.push(await enviar(spec, "hola"), mensajes());
        return r;"##,
    );
    assert_eq!(
        r,
        r#"["compositor-vacio",true,"compositor-distinto","boton-desactivado","sin-boton","",{"estado":"enviado-pulsado","comprobado":true},"hola"]"#
    );
}

/// Las partes de dos lecturas seguidas de la misma página, y si la segunda tardó menos de 5 s.
const DOS_LECTURAS: &str = r#"
const partes = async () => (await leer(SPECS.kimi)).archivos.partes.map((p) => `${p.titulo}: ${p.texto}`);
const primera = await partes();
const reloj = performance.now();
return [primera, await partes(), performance.now() - reloj < 5000];"#;

#[test]
fn reading_the_files_of_kimi_twice_gives_the_same() {
    let uno = "uno.md: CONTENIDO DEL ARCHIVO 1: texto del archivo número 1.";
    let dos = "dos.md: CONTENIDO DEL ARCHIVO 2: texto del archivo número 2.";
    let kimi = pagina("kimi.html");
    assert_eq!(
        en_pagina(&kimi, PAGINA, DOS_LECTURAS),
        format!(r#"[["{uno}","{dos}"],["{uno}","{dos}"],true]"#)
    );
    // Con un solo archivo, el visor ya muestra el que se pide.
    let solo =
        r#"<div class="preview-card card-hover-animate"><span class="title">dos.md</span></div>"#;
    assert_eq!(
        en_pagina(&kimi.replace(solo, ""), PAGINA, DOS_LECTURAS),
        format!(r#"[["{uno}"],["{uno}"],true]"#)
    );
}

/// Un visor que cambia el texto en el mismo documento, 200 ms después del clic, y no hace nada si ya lo muestra.
fn visor_fijo(tarjetas: &str) -> String {
    format!(
        r#"<div class="chat-content-item chat-content-item-assistant">{tarjetas}</div>
<iframe srcdoc='<div class="kme-editor-content"></div>'></iframe>
<script>
document.querySelectorAll(".preview-card").forEach((t) => t.addEventListener("click", () => setTimeout(() => {{
    document.querySelector("iframe").contentDocument.querySelector(".kme-editor-content").textContent = "texto de " + t.textContent;
}}, 200)));
</script>"#
    )
}

fn tarjeta(n: &str) -> String {
    format!(r#"<div class="preview-card card-hover-animate"><span class="title">{n}</span></div>"#)
}

#[test]
fn a_viewer_that_keeps_its_document_is_read_twice_too() {
    let caso = format!(r#"SPECS.kimi.archivos.iframe = "iframe"; {DOS_LECTURAS}"#);
    assert_eq!(
        en_pagina(&visor_fijo(&(tarjeta("a") + &tarjeta("b"))), PAGINA, &caso),
        r#"[["a: texto de a","b: texto de b"],["a: texto de a","b: texto de b"],true]"#
    );
    assert_eq!(
        en_pagina(&visor_fijo(&tarjeta("a")), PAGINA, &caso),
        r#"[["a: texto de a"],["a: texto de a"],true]"#
    );
}

#[test]
fn a_file_that_was_already_open_is_read() {
    // Lo que la persona ya tenía abierto, y una tarjeta que la página dibujó de nuevo: el clic no cambia nada.
    let abierta = format!(
        r#"SPECS.kimi.archivos.iframe = "iframe"; document.querySelector(".preview-card").click(); await pausa(300);
        {partes} const r = [await partes()];
        const t = document.querySelector(".preview-card"); t.replaceWith(t.cloneNode(true));
        r.push(await partes()); return r;"#,
        partes = DOS_LECTURAS.lines().nth(1).unwrap()
    );
    assert_eq!(
        en_pagina(&visor_fijo(&tarjeta("a")), PAGINA, &abierta),
        r#"[["a: texto de a"],["a: texto de a"]]"#
    );
}

#[test]
fn a_card_that_opens_nothing_does_not_give_the_file_of_another() {
    // Una tarjeta que no abre nada no trae lo de la otra.
    let muda = tarjeta("b").replace("preview-card ", "preview-card muda ");
    let sin_abrir = visor_fijo(&(tarjeta("a") + &muda)).replace(
        r#"querySelectorAll(".preview-card")"#,
        r#"querySelectorAll(".preview-card:not(.muda)")"#,
    );
    let una = format!(
        r#"SPECS.kimi.archivos.iframe = "iframe"; {} return await partes();"#,
        DOS_LECTURAS.lines().nth(1).unwrap()
    );
    assert_eq!(
        en_pagina(&sin_abrir, PAGINA, &una),
        r#"["a: texto de a","b: null"]"#
    );
}

#[test]
fn a_paste_says_when_the_page_changed_its_line_breaks() {
    let caso = |kind: &str, escritura: &str| {
        format!(
            r##"const spec = {{ ...SPECS.glm, composer: {{ selector: "#c", kind: "{kind}" }}, escritura: "{escritura}" }};
            const r = await escribir(spec, "paso uno\r\npaso dos\n\n  codigo");
            return [r.ok, r.saltosCambiados, r.caracteresPresentes];"##
        )
    };
    // Un cuadro de una sola línea junta todo; el envío sigue permitido.
    assert_eq!(
        en_pagina(r#"<input id="c">"#, PAGINA, &caso("textarea", "insertText")),
        "[true,true,27]"
    );
    assert_eq!(
        en_pagina(
            r#"<textarea id="c"></textarea>"#,
            PAGINA,
            &caso("textarea", "insertText")
        ),
        "[true,false,27]"
    );
    let parrafos = r#"<div id="c" contenteditable style="white-space: pre-wrap"><p><br></p></div>"#;
    assert_eq!(
        en_pagina(parrafos, PAGINA, &caso("contenteditable", "lineaParrafo")),
        "[true,false,27]"
    );
}

#[test]
fn a_space_next_to_a_line_break_is_not_a_changed_line_break() {
    let r = en_pagina(
        &pagina("turnos.html"),
        PAGINA,
        r##"
        compositor.addEventListener("input", () => compositor.value = compositor.value.replace("(", "( "));
        const spec = { ...SPECS.glm, composer: { selector: "#compositor", kind: "textarea" } };
        const r = await escribir(spec, "uno (dos) \ntres");
        return [r.error, r.saltosCambiados];"##,
    );
    assert_eq!(r, r#"["text-changed",false]"#);
}

#[test]
fn nothing_is_pasted_after_the_engine_gave_up() {
    // El cuadro de texto aparece cuando la espera del motor ya venció.
    let r = en_pagina(
        "<main></main>",
        PAGINA,
        r##"
        const spec = { ...SPECS.glm, composer: { selector: "#c", kind: "textarea" }, timeouts: { composerMs: 3000 } };
        setTimeout(() => document.body.append(Object.assign(document.createElement("textarea"), { id: "c" })), 800);
        const tarde = escribir(spec, "texto", { vence: Date.now() + 400 });
        await pausa(1500);
        const quedo = document.getElementById("c").value;
        const reintento = await escribir(spec, "texto", { vence: Date.now() + 5000 });
        return [quedo, (await tarde).error, reintento.ok, reintento.textoFinal];"##,
    );
    assert_eq!(r, r#"["","expired",true,"texto"]"#);
}

#[test]
fn a_request_that_arrives_late_does_nothing() {
    // Una página trabada corre al final lo que se le pidió antes de rendirse.
    let r = en_pagina(
        &pagina("turnos.html"),
        &["markdown", "pagina", "enviar", "leer-todos", "binarios"],
        r##"
        const spec = { ...SPECS.glm, composer: { selector: "#compositor", kind: "textarea" }, submit: { kind: "click", selector: "#enviar" }, userMessage: { selector: ".usuario" } };
        const vence = Date.now() - 1;
        const r = [(await escribir(spec, "hola", { vence })).error, compositor.value];
        compositor.value = "hola";
        r.push((await enviar(spec, "hola", { vence })).error, mensajes());
        for (const [objeto, op] of [["__chatcogAll", "leer"], ["__chatcogFiles", "listar"]])
            r.push((await pedir(objeto, op, spec, { vence })).error);
        return r;"##,
    );
    assert_eq!(
        r,
        r#"["error:expired:","","error:expired:","","error:expired:","error:expired:"]"#
    );
}

#[test]
fn a_message_does_not_leave_after_the_engine_gave_up() {
    // El botón se habilita cuando el motor ya dejó de esperar.
    let r = en_pagina(
        &pagina("turnos.html"),
        CON_ENVIO,
        r##"
        const spec = { ...SPECS.glm, composer: { selector: "#compositor", kind: "textarea" }, submit: { kind: "click", selector: "#enviar" }, userMessage: { selector: ".usuario" }, timeouts: { submitReadyMs: 3000 } };
        compositor.value = "hola";
        const boton = document.getElementById("enviar");
        boton.disabled = true;
        setTimeout(() => boton.disabled = false, 800);
        const r = await enviar(spec, "hola", { vence: Date.now() + 400 });
        await pausa(800);
        return [r.error, mensajes()];"##,
    );
    assert_eq!(r, r#"["expired",""]"#);
}

#[test]
fn the_question_read_is_the_one_of_the_answer() {
    let persona = |t: &str| {
        format!(
            r#"<div data-message-author-role="user"><div data-user-message-bubble="true">{t}</div></div>"#
        )
    };
    let ia = |t: &str| format!(r#"<div data-message-author-role="assistant">{t}</div>"#);
    let caso = |id: &str| {
        format!("const l = await leer(SPECS.{id}); return [l.text, l.userText, l.ultimoUserText];")
    };
    let chatgpt = |html: String| en_pagina(&html, PAGINA, &caso("chatgpt"));
    // Un chat nuevo, como siempre.
    assert_eq!(chatgpt(persona("P1") + &ia("R1")), r#"["R1","P1","P1"]"#);
    assert_eq!(
        chatgpt(persona("P1") + &ia("R1") + &persona("P2") + &ia("R2")),
        r#"["R2","P2","P2"]"#
    );
    // La primera se detuvo sin respuesta, y la tercera todavía no la tiene.
    assert_eq!(
        chatgpt(persona("P1") + &persona("P2") + &ia("R2") + &persona("P3")),
        r#"["R2","P2","P3"]"#
    );
    assert_eq!(chatgpt(persona("P1")), r#"["","P1","P1"]"#);
    // Un mensaje con varios nodos: pick dice cuál de ellos.
    let grok = r#"<div data-testid="user-message"><span id="a">P1</span><span id="b">sigue</span></div>
<div data-testid="assistant-message"><div data-response-markdown>R1</div></div>
<div data-testid="user-message"><span id="c">P2</span><span id="d">sigue 2</span></div>
<div data-testid="assistant-message"><div data-response-markdown>R2</div></div>"#;
    assert_eq!(
        en_pagina(grok, PAGINA, &caso("grok")),
        r#"["R2","P2","sigue 2"]"#
    );
    let consensus = r#"<main><article><div class="justify-end"><h2>P1</h2></div><div class="prose">R1</div></article>
<article><div class="justify-end"><h2>P2</h2></div><div class="prose">R2</div></article></main>"#;
    assert_eq!(
        en_pagina(consensus, PAGINA, &caso("consensus")),
        r#"["R2","P2","P2"]"#
    );
}

#[test]
fn a_chat_inside_one_container_still_gives_the_question_of_the_answer() {
    // El primer tramo del selector envuelve el chat entero: no sirve para saber dónde termina un mensaje.
    let html = r#"<main><p class="p">P1</p><p class="r">R1</p><p class="p">P2</p><p class="r">R2</p></main>"#;
    let caso = r##"
        const spec = { ...SPECS.glm, assistantMessage: { selector: "main .r" }, userMessage: { selector: "main .p", pick: "first" } };
        const una = (await leer(spec)).userText;
        document.querySelector("main").insertAdjacentHTML("beforeend", "<p class=p>P3</p>");
        const todas = await pedir("__chatcogAll", "leer", spec);
        return [una, (await leer(spec)).userText, todas.error, todas.userText];"##;
    let r = en_pagina(html, &["markdown", "pagina", "leer-todos"], caso);
    assert_eq!(r, r#"["P2","P2","answer-not-found","P3"]"#);
}

#[test]
fn the_names_of_the_engine_and_of_the_page_do_not_clash() {
    let html = r##"<script>let normal = 1; const buscar = 2; function leer() { return "de la pagina"; } var cuentas = 3;</script>
<main><div data-message-role="user">hola</div><div data-message-role="assistant">uno</div><div data-message-role="assistant">dos<i data-svg="<svg/>"></i></div></main>
<textarea id="c"></textarea><button id="b" onclick="c.value = ''"></button>"##;
    let r = en_pagina(
        html,
        &["markdown", "pagina", "enviar", "leer-todos", "binarios"],
        r##"
        const spec = { ...SPECS.muse, composer: { selector: "#c", kind: "textarea" }, submit: { kind: "click", selector: "#b" }, antesDeEnviar: null, bloquesSvg: { selector: "[data-svg]", atributo: "data-svg" } };
        const r = [errores, typeof window.__chatcog, window.leer(), window.cuentas];
        r.push((await pedir("__chatcogAll", "leer", spec)).text);
        r.push((await pedir("__chatcogFiles", "listar", spec)).map((a) => a.nombre));
        r.push((await escribir(spec, "sigue")).ok, (await enviar(spec, "sigue", { previos: 3 })).estado);
        return r;"##,
    );
    assert_eq!(
        r,
        r#"[[],"object","de la pagina",3,"uno\n\ndos<svg/>",["image-1.svg"],true,"enviado-pulsado"]"#
    );
}

#[test]
fn a_page_that_lost_its_script_refuses_before_the_button() {
    // panel.rs toma este código por «no se envió».
    let r = en_pagina(
        &pagina("turnos.html"),
        &["enviar"],
        r##"
        compositor.value = "hola";
        const r = await enviar({ ...SPECS.glm, composer: { selector: "#compositor", kind: "textarea" }, submit: { kind: "click", selector: "#enviar" } }, "hola");
        return [r.error, mensajes(), __chatcogSend.pedir("{")];"##,
    );
    assert!(
        r.starts_with(r#"["send-without-page-script","","error:not-json:"#),
        "{r}"
    );
}
